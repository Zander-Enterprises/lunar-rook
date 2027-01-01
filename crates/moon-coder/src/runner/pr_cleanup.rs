//! Sends a chat's work folder to the system's trash once its pull request holds
//! all that is in it ([ADR 0200](../../../../specs/decisions/0200-pull-request-clean-up.md)).
//! Nothing here deletes for good; any doubt keeps the folder.

use std::sync::atomic::Ordering;
use std::sync::Weak;
use std::time::Duration;

use moon_core::worktree::{
	checkout_state, current_branch, pushed_commit, save_from_prune, unsaved_work, CheckoutState, Unsaved,
};
use moon_protocol::workspace::FolderOrigin;

use super::added_worktrees;
use super::agent_folders::{self, Swept};
use super::forge_ask::{Asked, NoAnswer};
use super::review::{self, Complete};
use super::*;
use crate::jobs::JobStatus;
use crate::sessions::PullRequestWork;

/// How often the agent is sent back to finish before the user is told.
const MAX_SENT_BACK: u8 = 3;

/// How often a folder that something still uses is looked at again.
const CHECK: Duration = match cfg!(test) {
	true => Duration::from_millis(50),
	false => Duration::from_secs(30),
};

/// Makes a trashed work folder again, at the same path and branch, before the chat
/// works on. After an error nothing may run: it would land in the main checkout.
pub(super) async fn reopen(state: &CoderState, rt: &SessionRuntime, sink: &FolderEventSink) -> Result<(), CoderError> {
	let _gate = state.worktree_gate.lock().await;
	let header = rt.session.lock().await.header.clone();
	let review_head = header.review.as_ref().map(|review| review.head.as_str());
	let trashed = match header.trashed_worktree.clone() {
		Some(trashed) => trashed,
		// A detached checkout is not found on disk again by itself.
		None => match unbound_review_folder(state, &header).await {
			Some(folder) => folder,
			None => return Ok(()),
		},
	};
	// The chat has been moved to another folder since.
	if header.worktree_root.as_ref().is_some_and(|root| *root != trashed.path) {
		edit_header(rt, |header| header.trashed_worktree = None).await;
		return Ok(());
	}
	restore(state, &trashed, review_head).await.map_err(|why| {
		CoderError::Internal(format!(
			"The work folder `{}` went to the trash after the pull request, and it can't be made again: {why}. Nothing \
			 was run. Bring back branch `{}` and send a message again, or start a new chat.",
			trashed.path, trashed.branch
		))
	})?;
	edit_header(rt, |header| {
		header.worktree_root = Some(trashed.path.clone());
		header.worktree_branch = Some(trashed.branch.clone());
		header.trashed_worktree = None;
	})
	.await;
	sink.send(CoderEvent::SessionWorktreeChanged {
		id: sink.session_id().to_owned(),
		worktree_root: Some(trashed.path),
		worktree_branch: Some(trashed.branch),
	});
	sink.send(CoderEvent::WorkspaceFoldersChanged);
	Ok(())
}

/// A reviewer's checkout that is not in the folder bar, as after a restart.
async fn unbound_review_folder(state: &CoderState, header: &SessionHeader) -> Option<TrashedWorktree> {
	header.review.as_ref()?;
	let path = header.worktree_root.clone()?;
	if state.workspaces.folder_for_path(&path).await.is_some() {
		return None;
	}
	let branch = header.worktree_branch.clone()?;
	Some(TrashedWorktree { path, branch })
}

/// The folder of `trashed`, on its branch and in the folder bar. A reviewer's
/// stands on the commit under review instead.
async fn restore(state: &CoderState, trashed: &TrashedWorktree, review_head: Option<&str>) -> Result<(), String> {
	let is_right = |path: &Utf8Path| match review_head {
		Some(head) => on_commit(path, head),
		None => on_branch(path, &trashed.branch),
	};
	let path = Utf8Path::new(&trashed.path);
	let project = match path.parent().and_then(Utf8Path::parent) {
		Some(project) => state.workspaces.folder_for_path(project.as_str()).await,
		None => None,
	};
	let Some(project) = project else {
		return Err("its project is not open".to_owned());
	};
	let bound = state.workspaces.folder_for_path(path.as_str()).await.is_some();
	// Another chat of the same branch may have made it already.
	if checkout_state(path) == CheckoutState::Live {
		is_right(path)?;
		if !bound {
			let parent = project.folder.path.clone();
			let added = state
				.workspaces
				.add_worktree_folder(path.to_owned(), parent, trashed.branch.clone());
			added.await.map_err(|err| err.to_string())?;
		}
		return Ok(());
	}
	// What the folder bar or git still remember of it would refuse the new checkout.
	if bound {
		state
			.workspaces
			.remove_folder(path.as_str())
			.await
			.map_err(|err| err.to_string())?;
	}
	if let Err(err) = project.host.git_worktree_forget(path).await {
		tracing::warn!(error = %err, "could not forget the worktree before a work folder is made again");
	}
	let branch = match review_head {
		Some(head) => moon_core::host::WorktreeBranch::Detached {
			commit: head.to_owned(),
			label: trashed.branch.clone(),
		},
		None => moon_core::host::WorktreeBranch::Existing(trashed.branch.clone()),
	};
	add_project_worktree_at(state, &project, path, branch)
		.await
		.map_err(|err| err.to_string())?;
	is_right(path)
}

fn on_commit(path: &Utf8Path, commit: &str) -> Result<(), String> {
	match moon_core::worktree::unsaved_work(path, "", Some(commit)) {
		Ok(found) if found.head == commit => Ok(()),
		_ => Err(format!("the checkout at that path is not on commit `{commit}`")),
	}
}

fn on_branch(path: &Utf8Path, branch: &str) -> Result<(), String> {
	match current_branch(path).as_deref() == Some(branch) {
		true => Ok(()),
		false => Err(format!("the checkout at that path is not on `{branch}`")),
	}
}

/// Records on the chat that a tool call of its opened a pull request, and of
/// which branch. Asked at once, while the checkout is still on it.
pub(super) async fn note_opened(rt: &SessionRuntime, call_id: &str, tool: &str, content: &str) {
	let called = arguments_of(&rt.session.lock().await.messages, call_id);
	let Some(arguments) = called else {
		return;
	};
	added_worktrees::note_added(rt, tool, &arguments).await;
	let (folder, known, added) = {
		let session = rt.session.lock().await;
		let header = &session.header;
		if header.review.is_some() {
			return;
		}
		let folder = header.worktree_root.clone().unwrap_or_else(|| header.cwd.clone());
		(
			folder,
			header.pull_request.clone(),
			added_worktrees::only_branch(header),
		)
	};
	let Some(opened) = crate::progress::opened_pull_request(tool, &arguments, content) else {
		return;
	};
	let own = current_branch(Utf8Path::new(&folder));
	// A guess until the forge is asked.
	let branch = opened.head.or(added).or_else(|| own.clone()).unwrap_or_default();
	// A pull request for another branch leaves the one of the chat's own folder.
	let keeps_own = known
		.as_ref()
		.is_some_and(|work| Some(&work.branch) == own.as_ref() && Some(&branch) != own.as_ref());
	if keeps_own {
		return;
	}
	let pushed_head = known
		.filter(|work| work.branch == branch)
		.and_then(|work| work.pushed_head);
	keep_work(
		rt,
		PullRequestWork {
			url: opened.url,
			branch,
			sent_back: 0,
			pushed_head,
		},
	)
	.await;
}

fn arguments_of(messages: &[ChatMessage], call_id: &str) -> Option<String> {
	let calls = messages.iter().rev().filter_map(|message| match message {
		ChatMessage::Assistant { tool_calls, .. } => Some(tool_calls),
		_ => None,
	});
	let mut calls = calls.flatten();
	calls
		.find(|call| call.id == call_id)
		.map(|call| call.function.arguments.clone())
}

async fn keep_work(rt: &SessionRuntime, work: PullRequestWork) {
	edit_header(rt, |header| header.pull_request = Some(work)).await;
}

/// Changes the header of a loaded chat and saves it.
pub(super) async fn edit_header(rt: &SessionRuntime, change: impl FnOnce(&mut SessionHeader)) {
	let (dir, header) = {
		let mut session = rt.session.lock().await;
		change(&mut session.header);
		(session.session_dir.clone(), session.header.clone())
	};
	save_header(dir.as_deref(), &header).await;
}

async fn save_header(dir: Option<&Utf8Path>, header: &SessionHeader) {
	let Some(dir) = dir else {
		return;
	};
	if let Err(err) = sessions::append_header(dir, header).await {
		tracing::warn!(error = %err, "could not record a chat's work folder");
	}
}

#[derive(PartialEq)]
pub(super) enum Attempt {
	Done,
	/// Something still uses the folder.
	Wait,
	/// The forge did not answer; ask again after this long.
	Retry(Duration),
}

/// Cleans up after a turn, beside it: a slow forge holds nothing else up.
pub(super) fn after_turn(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink) {
	let watch = rt.cleanup_watch.fetch_add(1, Ordering::Relaxed) + 1;
	// Weak: a chat that is closed is not kept for this.
	tokio::spawn(watch_over(state.clone(), Arc::downgrade(rt), sink.clone(), watch));
}

async fn watch_over(state: Arc<CoderState>, rt: Weak<SessionRuntime>, sink: FolderEventSink, watch: u64) {
	let mut asked = Asked::default();
	// The commit a review was already tried for, started or not.
	let mut tried = None;
	loop {
		let Some(rt) = rt.upgrade() else {
			return;
		};
		// The end of a later turn decides for itself. A deleted chat is gone from its folder.
		let mounted = state.runtime_for_session(sink.session_id()).await;
		let is_gone = !mounted.is_some_and(|(mounted, _)| Arc::ptr_eq(&mounted, &rt));
		if is_gone || rt.cleanup_watch.load(Ordering::Relaxed) != watch {
			return;
		}
		let delay = match look(&state, &rt, &sink, &mut asked, &mut tried).await {
			Attempt::Done => return,
			Attempt::Wait => CHECK,
			Attempt::Retry(delay) => delay,
		};
		drop(rt);
		tokio::time::sleep(delay).await;
	}
}

/// One look at what the end of a turn leaves to do.
async fn look(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	asked: &mut Asked,
	tried: &mut Option<String>,
) -> Attempt {
	let is_reviewer = rt.session.lock().await.header.review.is_some();
	if is_reviewer {
		return review::end(state, rt, sink).await;
	}
	let mut complete = None;
	let cleaned = attempt(state, rt, sink, asked, &mut complete).await;
	let Some(complete) = complete else {
		return cleaned;
	};
	if tried.as_ref() == Some(&complete.head) {
		return cleaned;
	}
	// Nothing to ask while its reviewer is still on an earlier commit.
	if review::has_busy_reviewer(state, &sink.folder, &complete.url, &complete.head).await {
		return Attempt::Wait;
	}
	// A review starts on what the forge says now, not on what it said a while ago.
	asked.forget();
	match asked.about(state, &sink.folder, &complete.url, &complete.branch).await {
		Ok(pull) if pull.is_open && !pull.is_default_branch && pull.head == complete.head => {}
		Ok(_) => return cleaned,
		Err(NoAnswer::Retry(delay)) => return Attempt::Retry(delay),
		Err(NoAnswer::GaveUp(why) | NoAnswer::NotTheProjects(why)) => {
			*tried = Some(complete.head);
			let line = format!("No review of {} was started: {why}.", complete.url);
			say(state, rt, sink, &line).await;
			return cleaned;
		}
	}
	let head = complete.head.clone();
	match review::start(state, rt, sink, complete).await {
		Attempt::Done => {
			*tried = Some(head);
			cleaned
		}
		later => later,
	}
}

/// The chat's pull request, once nothing of its own is still at work.
async fn ready(state: &CoderState, rt: &SessionRuntime) -> Result<(SessionHeader, PullRequestWork), Attempt> {
	let header = rt.session.lock().await.header.clone();
	let Some(work) = header.pull_request.clone() else {
		return Err(Attempt::Done);
	};
	if goals::is_at_work(rt).await || jobs::is_closing(rt) {
		return Err(Attempt::Done);
	}
	if is_busy(state, rt).await {
		return Err(Attempt::Wait);
	}
	Ok((header, work))
}

/// Cleans up, and notes in `complete` a pull request that holds all the work.
async fn attempt(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	asked: &mut Asked,
	complete: &mut Option<Complete>,
) -> Attempt {
	// The forge is asked only when there is something to do, and without the gate,
	// which every chat's turn starts behind.
	let (_, recorded) = match ready(state, rt).await {
		Ok(ready) => ready,
		Err(attempt) => return attempt,
	};
	let answer = asked.about(state, &sink.folder, &recorded.url, &recorded.branch).await;
	let pull = match answer {
		Ok(pull) => pull,
		Err(why) => return unanswered(state, rt, sink, &recorded.url, why).await,
	};
	// Held to the end: a turn that starts meanwhile waits, then finds what is left.
	let _gate = state.worktree_gate.lock().await;
	let (header, mut work) = match ready(state, rt).await {
		Ok(ready) => ready,
		Err(attempt) => return attempt,
	};
	// Another one was opened while the forge was asked; its turn's end sees to it.
	if work.url != recorded.url || pull.is_default_branch {
		return Attempt::Done;
	}
	// The forge knows the branch; the record only guessed it from the command.
	if work.branch != pull.branch {
		work.branch.clone_from(&pull.branch);
		work.pushed_head = None;
		keep_work(rt, work.clone()).await;
	}
	let mut own = own_folder(state, &header, &work.branch).await;
	let mut is_added = false;
	if own.is_none() {
		own = added_worktrees::on_branch(state, &header, &work.branch).await;
		is_added = own.is_some();
	}
	if let Some(root) = &own {
		let unsaved = match read_unsaved(root, &work).await {
			Ok(unsaved) => unsaved,
			Err(err) => {
				let line = format!("Kept the work folder `{root}`: git could not tell what is in it ({err}).");
				say(state, rt, sink, &line).await;
				return Attempt::Done;
			}
		};
		if !unsaved.is_clean() {
			match pull.is_open {
				true => send_back(state, rt, sink, work, root, &unsaved).await,
				false => {
					forget_pull_request(rt, &work.url).await;
					let line = format!(
						"Kept the work folder `{root}`: it has work that {} lacks, and that one is no longer open.",
						work.url
					);
					say(state, rt, sink, &line).await;
				}
			}
			return Attempt::Done;
		}
		work.sent_back = 0;
		work.pushed_head = Some(unsaved.head.clone());
		keep_work(rt, work.clone()).await;
		if unsaved.head != pull.head {
			let line = format!(
				"Kept the work folder `{root}`: it is not at the commit {} is at.",
				work.url
			);
			say(state, rt, sink, &line).await;
			return Attempt::Done;
		}
	}
	// Without a folder, the branch must at least be pushed as the forge has it.
	let is_complete = own.is_some() || pushed_head(&sink.folder, &work.branch).await.as_ref() == Some(&pull.head);
	*complete = (pull.is_open && is_complete).then(|| Complete {
		url: work.url.clone(),
		branch: pull.branch.clone(),
		head: pull.head.clone(),
	});
	let mut swept = agent_folders::sweep(state, rt, &work).await;
	let waits = match &own {
		Some(root) => trash_own(state, root, &work.branch, sink.session_id(), &mut swept).await,
		None => false,
	};
	// The chat's tools never moved there, so it is told with its next message.
	if let Some(root) = own.filter(|root| is_added && swept.trashed.contains(root)) {
		added_worktrees::note_trashed(rt, &root, &work.branch).await;
	}
	tell(state, rt, sink, swept).await;
	if !pull.is_open && !waits {
		forget_pull_request(rt, &work.url).await;
	}
	match waits {
		true => Attempt::Wait,
		false => Attempt::Done,
	}
}

/// What a forge that gave no answer leaves: everything stays.
async fn unanswered(
	state: &CoderState,
	rt: &SessionRuntime,
	sink: &FolderEventSink,
	url: &str,
	why: NoAnswer,
) -> Attempt {
	let line = match why {
		NoAnswer::Retry(delay) => return Attempt::Retry(delay),
		NoAnswer::GaveUp(why) => format!("Kept the work folder: {url} could not be asked about for a day ({why})."),
		NoAnswer::NotTheProjects(why) => {
			forget_pull_request(rt, url).await;
			format!("Nothing is cleaned up for {url}: {why}.")
		}
	};
	say(state, rt, sink, &line).await;
	Attempt::Done
}

/// Takes a finished pull request off the chat's record, so later work is not
/// sent to it. Another one noted since stays.
pub(super) async fn forget_pull_request(rt: &SessionRuntime, url: &str) {
	edit_header(rt, |header| {
		header.pull_request = header.pull_request.take().filter(|work| work.url != url);
	})
	.await;
}

/// Trashes the chat's own folder. True while another chat still uses it.
async fn trash_own(state: &Arc<CoderState>, root: &str, branch: &str, asking: &str, swept: &mut Swept) -> bool {
	let claimants = match free_claimants(state, root, asking).await {
		Ok(Some(claimants)) => claimants,
		Ok(None) => return true,
		Err(err) => {
			swept.failed.push(format!("Kept the work folder `{root}`: {err}"));
			return false;
		}
	};
	match trash_folder(state, root, branch, &claimants).await {
		Ok(()) => swept.trashed.push(root.to_owned()),
		Err(err) => swept.failed.push(format!("Kept the work folder `{root}`: {err}")),
	}
	false
}

/// One line for what went, and one for each folder that could not.
async fn tell(state: &CoderState, rt: &SessionRuntime, sink: &FolderEventSink, swept: Swept) {
	if !swept.trashed.is_empty() {
		let folders: Vec<String> = swept.trashed.iter().map(|root| format!("`{root}`")).collect();
		let line = format!(
			"The pull request holds the work, so these work folders are now in the system's trash: {}. Their branches stay.",
			folders.join(", ")
		);
		say(state, rt, sink, &line).await;
	}
	for line in swept.failed {
		say(state, rt, sink, &line).await;
	}
}

/// The chat's work folder, if Rook made it for this chat, it is one of a
/// project's `.worktrees/` and it is on the pull request's branch.
async fn own_folder(state: &CoderState, header: &SessionHeader, branch: &str) -> Option<String> {
	let root = header.worktree_root.clone()?;
	header.made_worktree.as_ref().filter(|made| **made == root)?;
	project_of_worktree(state, &root).await?;
	(current_branch(Utf8Path::new(&root)).as_deref() == Some(branch)).then_some(root)
}

/// The project that `root` is a bound work folder of. `None` for a main checkout
/// and for a folder anywhere but in the project's `.worktrees/`.
pub(super) async fn project_of_worktree(state: &CoderState, root: &str) -> Option<Arc<WorkspaceFolderEntry>> {
	let entry = state.workspaces.folder_for_path(root).await?;
	let FolderOrigin::Worktree { parent_path, .. } = &entry.folder.origin else {
		return None;
	};
	let home = Utf8Path::new(parent_path).join(moon_core::WORKTREES_DIR_NAME);
	if Utf8Path::new(&entry.folder.path).parent() != Some(home.as_path()) {
		return None;
	}
	state.workspaces.folder_for_path(parent_path).await
}

/// What a remote has of the branch, for a chat without a work folder of its own.
async fn pushed_head(project: &str, branch: &str) -> Option<String> {
	let (project, branch) = (Utf8PathBuf::from(project), branch.to_owned());
	let read = tokio::task::spawn_blocking(move || pushed_commit(&project, &branch)).await;
	match read {
		Ok(Ok(head)) => head,
		failed => {
			tracing::warn!(?failed, "could not tell what the remote has of a pull request's branch");
			None
		}
	}
}

pub(super) async fn read_unsaved(root: &str, work: &PullRequestWork) -> Result<Unsaved, String> {
	let (root, branch) = (Utf8PathBuf::from(root), work.branch.clone());
	let pushed_head = work.pushed_head.clone();
	let read = move || unsaved_work(&root, &branch, pushed_head.as_deref());
	match tokio::task::spawn_blocking(read).await {
		Ok(unsaved) => unsaved.map_err(|err| err.to_string()),
		Err(err) => Err(err.to_string()),
	}
}

/// Whether the chat has anything going that may yet write to its folder.
pub(super) async fn is_busy(state: &CoderState, rt: &SessionRuntime) -> bool {
	let (id, has_news) = {
		let session = rt.session.lock().await;
		let has_news = session.pending_steers.iter().any(|steer| steer.wakes);
		(session.header.id.clone(), has_news)
	};
	has_news
		|| goals::is_active(rt)
		|| !rt.jobs.matching(|job| job.status == JobStatus::Running).is_empty()
		|| rt.background.has_running()
		|| rt.claude.goes_on()
		|| has_running_sub_agent(state, &id).await
}

async fn has_running_sub_agent(state: &CoderState, session_id: &str) -> bool {
	let entries = state.detached_tasks.read().await.entries_of(session_id);
	for entry in entries {
		if entry.finish.lock().await.is_none() {
			return true;
		}
	}
	false
}

/// A chat whose tools run in a folder.
pub(super) struct Claimant {
	id: String,
	/// The project it is filed under.
	project: Utf8PathBuf,
	rt: Option<Arc<SessionRuntime>>,
}

impl Claimant {
	pub(super) fn id(&self) -> &str {
		&self.id
	}

	pub(super) fn project(&self) -> &Utf8Path {
		&self.project
	}

	pub(super) fn is_loaded(&self) -> bool {
		self.rt.is_some()
	}
}

/// Every chat that works in `root`, loaded or only on disk.
async fn claimants_of(state: &CoderState, root: &str) -> Result<Vec<Claimant>, String> {
	let mut found = Vec::new();
	let mut loaded = HashSet::new();
	let folders: Vec<(Utf8PathBuf, Arc<FolderSession>)> = state
		.sessions_by_folder
		.read()
		.await
		.iter()
		.map(|(path, folder)| (path.clone(), folder.clone()))
		.collect();
	for (project, folder) in folders {
		let runtimes: Vec<Arc<SessionRuntime>> = folder.runtimes.read().await.values().cloned().collect();
		for rt in runtimes {
			let session = rt.session.lock().await;
			let header = &session.header;
			loaded.insert(header.id.clone());
			let works_there = header.worktree_root.as_deref() == Some(root) || header.cwd == root;
			if works_there {
				found.push(Claimant {
					id: header.id.clone(),
					project: project.clone(),
					rt: Some(rt.clone()),
				});
			}
		}
	}
	let Some(project) = project_of_worktree(state, root).await else {
		return Err(format!("{root} is not a work folder of an open project"));
	};
	let project = Utf8PathBuf::from(&project.folder.path);
	let dir = sessions_dir(&state.coder_sessions_dir, &project);
	let saved = sessions::list_sessions(&dir)
		.await
		.map_err(|err| format!("the other chats could not be read ({err})"))?;
	for summary in saved {
		if summary.worktree_root.as_deref() == Some(root) && !loaded.contains(&summary.id) {
			found.push(Claimant {
				id: summary.id,
				project: project.clone(),
				rt: None,
			});
		}
	}
	Ok(found)
}

/// The chats that work in `root`, or `None` while one of them but `asking`, or
/// anybody's sub-agent, is at work there, or the editor has unsaved text in it.
pub(super) async fn free_claimants(
	state: &CoderState,
	root: &str,
	asking: &str,
) -> Result<Option<Vec<Claimant>>, String> {
	if has_unsaved_text(state, root) {
		return Ok(None);
	}
	// Sub-agents first: a chat that appears as one ends is then still listed.
	if has_sub_agent_in(state, root).await {
		return Ok(None);
	}
	let claimants = claimants_of(state, root).await?;
	for claimant in claimants.iter().filter(|claimant| claimant.id != asking) {
		let Some(rt) = &claimant.rt else {
			continue;
		};
		if goals::is_at_work(rt).await || is_busy(state, rt).await {
			return Ok(None);
		}
	}
	Ok(Some(claimants))
}

fn has_unsaved_text(state: &CoderState, root: &str) -> bool {
	let unsaved = state.unsaved_editor.read().unwrap_or_else(|err| err.into_inner());
	unsaved.contains(root)
}

async fn has_sub_agent_in(state: &CoderState, root: &str) -> bool {
	let runs_there: Vec<Arc<DetachedEntry>> = {
		let registry = state.detached_tasks.read().await;
		let entries = registry.entries.values();
		entries.filter(|entry| entry.folder == root).cloned().collect()
	};
	for entry in runs_there {
		if entry.finish.lock().await.is_none() {
			return true;
		}
	}
	false
}

/// Moves a work folder to the system's trash and takes it from git and the
/// folder bar. The chats in it remember it, to make it again.
pub(super) async fn trash_folder(
	state: &Arc<CoderState>,
	root: &str,
	branch: &str,
	claimants: &[Claimant],
) -> Result<(), String> {
	let Some(project) = project_of_worktree(state, root).await else {
		return Err(format!("{root} is not a work folder of an open project"));
	};
	save_from_prune_of(root, branch).await?;
	// Asked again here: the owner may have typed since the folder was looked at.
	if has_unsaved_text(state, root) {
		return Err("the editor has unsaved files in it".to_owned());
	}
	let trashed = TrashedWorktree {
		path: root.to_owned(),
		branch: branch.to_owned(),
	};
	// Noted first: should Rook die in between, the next turn still finds its way.
	for claimant in claimants {
		let note = trashed.clone();
		edit_claimant(state, claimant, |header| header.trashed_worktree = Some(note)).await;
		if let Some(rt) = &claimant.rt {
			rt.claude.shut_down().await;
		}
	}
	let path = Utf8Path::new(root);
	if let Err(err) = move_to_trash(state, &project, path).await {
		for claimant in claimants {
			edit_claimant(state, claimant, |header| header.trashed_worktree = None).await;
		}
		return Err(format!("it could not be moved to the trash ({err})"));
	}
	if let Err(err) = project.host.git_worktree_forget(path).await {
		tracing::warn!(error = %err, "could not forget the worktree for a trashed work folder");
	}
	for claimant in claimants {
		edit_claimant(state, claimant, |header| {
			header.worktree_root = None;
			header.worktree_branch = None;
		})
		.await;
		show_folder_of(state, claimant, None, None);
	}
	if let Err(err) = state.workspaces.remove_folder(root).await {
		tracing::warn!(error = %err, "could not unbind a trashed work folder");
	}
	Ok(())
}

/// Nothing is lost when git forgets the folder, or it stays.
async fn save_from_prune_of(root: &str, branch: &str) -> Result<(), String> {
	let (root, branch) = (Utf8PathBuf::from(root), branch.to_owned());
	let saved = tokio::task::spawn_blocking(move || save_from_prune(&root, &branch)).await;
	saved.map_err(|err| err.to_string())?.map_err(|err| err.to_string())
}

pub(super) async fn move_to_trash(
	state: &CoderState,
	project: &WorkspaceFolderEntry,
	path: &Utf8Path,
) -> Result<(), String> {
	// Tests never touch the user's trash.
	#[cfg(test)]
	{
		let _ = project;
		match state.test_trash.get() {
			Some(trash) => trash(path),
			None => Err("this test has no trash".to_owned()),
		}
	}
	#[cfg(not(test))]
	{
		let _ = state;
		project.host.trash_path(path).await.map_err(|err| err.to_string())
	}
}

async fn edit_claimant(state: &CoderState, claimant: &Claimant, change: impl FnOnce(&mut SessionHeader)) {
	if let Some(rt) = &claimant.rt {
		return edit_header(rt, change).await;
	}
	let dir = sessions_dir(&state.coder_sessions_dir, &claimant.project);
	match sessions::load(&dir, &claimant.id).await {
		Ok(mut loaded) => {
			change(&mut loaded.header);
			save_header(Some(&dir), &loaded.header).await;
		}
		Err(err) => tracing::warn!(error = %err, "could not record a chat's work folder"),
	}
}

fn show_folder_of(state: &CoderState, claimant: &Claimant, root: Option<String>, branch: Option<String>) {
	let sink = FolderEventSink::new(state.events.clone(), claimant.project.to_string(), claimant.id.clone());
	sink.send(CoderEvent::SessionWorktreeChanged {
		id: claimant.id.clone(),
		worktree_root: root,
		worktree_branch: branch,
	});
	sink.send(CoderEvent::WorkspaceFoldersChanged);
}

/// Sends the agent back to finish what the pull request lacks, and after that
/// has not helped often enough, tells the user.
async fn send_back(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	mut work: PullRequestWork,
	root: &str,
	unsaved: &Unsaved,
) {
	if work.sent_back > MAX_SENT_BACK {
		return;
	}
	let mut lacks = Vec::new();
	if unsaved.changed > 0 {
		lacks.push(format!("{} changed file(s) are not committed", unsaved.changed));
	}
	if unsaved.unpushed > 0 {
		lacks.push(match unsaved.is_on_remote {
			true => format!("{} commit(s) are not pushed", unsaved.unpushed),
			false => format!("branch `{}` is not on the remote", work.branch),
		});
	}
	let lacks = lacks.join(" and ");
	work.sent_back += 1;
	let time = work.sent_back;
	let (url, branch) = (work.url.clone(), work.branch.clone());
	keep_work(rt, work).await;
	if time > MAX_SENT_BACK {
		let line = format!(
			"Kept the work folder: {lacks}, so {url} does not hold all the work. The agent was asked {MAX_SENT_BACK} times."
		);
		say(state, rt, sink, &line).await;
		publish_needs_input(state, rt, &json!({ "questions": [{ "question": line }] })).await;
		return;
	}
	let text = format!(
		"{url} was opened before the work was finished: {lacks}. Review and finish the work in `{root}`, commit it and push it to \
		 branch `{branch}` (`git push -u origin HEAD`), so that the same pull request holds it. Don't open another one. \
		 (Reminder {time} of {MAX_SENT_BACK}.)"
	);
	let (state, id) = (state.clone(), sink.session_id().to_owned());
	tokio::spawn(async move { jobs::wake(&state, &id, text).await });
}

/// One line of Rook's own in the chat.
pub(super) async fn say(state: &CoderState, rt: &SessionRuntime, sink: &FolderEventSink, line: &str) {
	// Held to the end, so that no turn starts in between.
	let turn = rt.turn.lock().await;
	if turn.cancel.is_none() {
		notice::add_line(state, rt, Utf8Path::new(&sink.folder), line).await;
	}
}

#[cfg(all(test, unix))]
#[path = "pr_cleanup_tests.rs"]
pub(in crate::runner) mod tests;
