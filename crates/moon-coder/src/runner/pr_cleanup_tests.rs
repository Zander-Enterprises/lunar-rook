//! A finished pull request sends the work folder to the trash (ADR 0200), with
//! real git repositories, a bare remote and the stand-in `claude` of the job tests.
//! "The trash" is a temporary directory: the user's is never touched.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex as StdMutex;
use std::time::Duration;

use super::super::claude_code::tests::wait_for;
use super::super::job_tests::{answers, goes_on_after, starts, state_of, Stage};
use super::*;
use moon_core::trashed;

const URL: &str = "https://host/o/r/pulls/7";
const CREATE: &str = "forgejo-api POST repos/o/r/pulls -";
const REMINDER: &str = "was opened before the work was finished";

/// Where trashed folders end up, and whether the trash is broken.
struct Bin {
	dir: tempfile::TempDir,
	moved: StdMutex<Vec<String>>,
	is_broken: AtomicBool,
	/// How long a move takes.
	takes: StdMutex<Duration>,
	/// Set while a folder is on its way.
	is_moving: AtomicBool,
}

pub(in crate::runner) struct Work {
	pub stage: Stage,
	pub project: Utf8PathBuf,
	/// The chat's work folder, on branch `moon/task`.
	pub root: Utf8PathBuf,
	bin: Arc<Bin>,
	_remote: tempfile::TempDir,
	/// Turns the stand-in has answered.
	turns: usize,
}

pub(in crate::runner) fn git(path: &Utf8Path, args: &[&str]) -> String {
	let out = moon_core::git::command()
		.arg("-C")
		.arg(path.as_std_path())
		.args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
		.args(args)
		.output()
		.unwrap();
	assert!(
		out.status.success(),
		"git {args:?}: {}",
		String::from_utf8_lossy(&out.stderr)
	);
	String::from_utf8_lossy(&out.stdout).into_owned()
}

pub(in crate::runner) fn commit(path: &Utf8Path, file: &str) {
	std::fs::write(path.join(file), file).unwrap();
	git(path, &["add", file]);
	git(path, &["commit", "-qm", file]);
}

pub(in crate::runner) fn push(path: &Utf8Path) {
	git(path, &["push", "-qu", "origin", "HEAD"]);
}

/// A Bash call with its result, as Claude Code reports them.
pub(in crate::runner) fn ran(id: &str, command: &str, printed: &str, is_error: bool) -> Vec<Value> {
	vec![
		json!({ "type": "assistant", "message": { "id": format!("m-{id}"), "content": [{
			"type": "tool_use", "id": id, "name": "Bash", "input": { "command": command },
		}] } }),
		json!({ "type": "user", "message": { "content": [{
			"type": "tool_result", "tool_use_id": id, "content": printed, "is_error": is_error,
		}] } }),
	]
}

pub(in crate::runner) fn opens_the_pr() -> Vec<Value> {
	ran("call-pr", CREATE, URL, false)
}

impl Work {
	/// A chat in its own work folder, with one pushed commit.
	pub async fn new() -> Work {
		let stage = Stage::new().await;
		let project = stage.coder.state.workspaces.folders().await[0].clone();
		let path = Utf8PathBuf::from(&project.folder.path);
		let remote = tempfile::TempDir::new().unwrap();
		let remote_path = Utf8Path::from_path(remote.path()).unwrap();
		git(remote_path, &["init", "-q", "--bare"]);
		git(&path, &["init", "-q", "-b", "main"]);
		commit(&path, "a");
		git(&path, &["remote", "add", "origin", remote_path.as_str()]);
		push(&path);
		let spec = moon_core::host::WorktreeBranch::NewFrom {
			name: "moon/task".into(),
			start: Some("main".into()),
		};
		let entry = add_project_worktree(&stage.coder.state, &project, spec).await.unwrap();
		let root = Utf8PathBuf::from(&entry.folder.path);
		commit(&root, "b");
		push(&root);
		let work = Work {
			bin: Arc::new(Bin {
				dir: tempfile::TempDir::new().unwrap(),
				moved: Default::default(),
				is_broken: Default::default(),
				takes: Default::default(),
				is_moving: Default::default(),
			}),
			stage,
			project: path,
			root,
			_remote: remote,
			turns: 0,
		};
		work.install_bin();
		work.stage.coder.state.reviews_off.store(true, Ordering::Relaxed);
		let rt = work.stage.rt().await;
		let mut session = rt.session.lock().await;
		session.header.worktree_root = Some(work.root.to_string());
		session.header.made_worktree = Some(work.root.to_string());
		session.header.worktree_branch = Some("moon/task".into());
		drop(session);
		work
	}

	fn install_bin(&self) {
		let bin = self.bin.clone();
		let trash: TestTrash = Box::new(move |path| {
			bin.is_moving.store(true, Ordering::SeqCst);
			std::thread::sleep(*bin.takes.lock().unwrap());
			if bin.is_broken.load(Ordering::Relaxed) {
				return Err("the trash is full".to_owned());
			}
			let count = bin.moved.lock().unwrap().len();
			let to = bin.dir.path().join(format!("{count}-{}", path.file_name().unwrap()));
			std::fs::rename(path, to).map_err(|err| err.to_string())?;
			bin.moved.lock().unwrap().push(path.to_string());
			Ok(())
		});
		assert!(self.stage.coder.state.test_trash.set(trash).is_ok());
	}

	/// Sends a message, or takes one Rook sent, and waits for Claude to have it.
	pub async fn starts_turn(&mut self, send: Option<&str>, heard: &str) {
		if let Some(text) = send {
			self.stage.coder.send(text.into(), Vec::new()).await.unwrap();
		}
		self.stage.take_up(heard).await;
		self
			.stage
			.say(&[state_of("running"), json!({ "type": "system", "subtype": "init" })]);
	}

	/// Claude does `does` and answers; the turn ends.
	pub async fn answers(&mut self, does: &[Value]) -> Vec<CoderEvent> {
		self.turns += 1;
		self.stage.say(does);
		self.stage.say(&answers(&format!("Done {}.", self.turns)));
		self.stage.turn_ends().await
	}

	/// One turn of the user's in which Claude does `does`.
	pub async fn turn(&mut self, message: &str, does: &[Value]) {
		self.starts_turn(Some(message), message).await;
		self.answers(does).await;
	}

	/// What the stand-in forge answers from now on.
	pub fn forge_says(&self, answer: Result<PullRequestState, LookUpError>) {
		*self.stage.coder.state.test_forge.lock().unwrap() = Some(answer);
	}

	/// How often it was asked.
	fn asked(&self) -> usize {
		self.stage.coder.state.test_asked.load(Ordering::SeqCst)
	}

	/// The folders that went to the trash so far.
	pub fn moved(&self) -> Vec<String> {
		self.bin.moved.lock().unwrap().clone()
	}

	/// The folders noted to be deleted from the trash later.
	pub fn noted(&self) -> Vec<String> {
		let dir = self
			.stage
			.coder
			.state
			.coder_sessions_dir
			.with_file_name(trashed::DIR_NAME);
		let notes = trashed::notes(&dir).into_iter();
		notes.map(|(_, note)| note.path.display().to_string()).collect()
	}

	/// Makes every later move to the trash fail.
	pub fn breaks_the_bin(&self) {
		self.bin.is_broken.store(true, Ordering::Relaxed);
	}

	/// Waits for a line of Rook's own with `text` in it.
	pub async fn is_said(&mut self, text: &str) -> String {
		let seen = wait_for(
			&mut self.stage.events,
			|event| matches!(event, CoderEvent::AssistantMessageEnd { text: said, .. } if said.contains(text)),
		)
		.await;
		match seen.into_iter().next_back() {
			Some(CoderEvent::AssistantMessageEnd { text, .. }) => text,
			_ => unreachable!(),
		}
	}

	pub async fn is_trashed(&mut self) {
		self.is_said("in the system's trash").await;
		assert!(!self.root.exists());
		assert_eq!(*self.bin.moved.lock().unwrap(), [self.root.to_string()]);
	}

	/// Long enough for a clean-up that must not happen.
	pub async fn is_kept(&self) {
		tokio::time::sleep(Duration::from_millis(500)).await;
		assert!(self.root.join(".git").exists(), "the work folder is gone");
		assert!(self.bin.moved.lock().unwrap().is_empty());
	}

	pub async fn header(&self) -> SessionHeader {
		self.stage.rt().await.session.lock().await.header.clone()
	}

	/// Waits until the running turn's pull request is on the chat's record.
	async fn has_noted_the_pr(&self) {
		for _ in 0..400 {
			if self.header().await.pull_request.is_some() {
				return;
			}
			tokio::time::sleep(Duration::from_millis(10)).await;
		}
		panic!("the pull request was never noted");
	}

	/// How often Rook sent the agent back.
	fn reminders(&self) -> usize {
		self
			.stage
			.read("stdin.log")
			.lines()
			.filter(|line| line.contains(REMINDER))
			.count()
	}
}

#[tokio::test]
async fn a_complete_pull_request_sends_the_work_folder_to_the_trash() {
	let mut work = Work::new().await;
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_trashed().await;
	assert_eq!(work.noted(), [work.root.to_string()]);

	let branches = git(&work.project, &["branch", "--list", "moon/task"]);
	assert!(branches.contains("moon/task"), "the branch stays");
	let listed = git(&work.project, &["worktree", "list"]);
	assert!(!listed.contains(work.root.as_str()), "git forgot it: {listed}");
	let folders = work.stage.coder.state.workspaces.folders().await;
	assert_eq!(folders.len(), 1, "it left the folder bar");

	let header = work.header().await;
	assert_eq!((header.worktree_root, header.worktree_branch), (None, None));
	let trashed = header.trashed_worktree.unwrap();
	assert_eq!(
		(trashed.path.as_str(), trashed.branch.as_str()),
		(work.root.as_str(), "moon/task")
	);

	let rt = work.stage.rt().await;
	let (dir, id) = {
		let session = rt.session.lock().await;
		(session.session_dir.clone().unwrap(), session.header.id.clone())
	};
	let saved = sessions::load(&dir, &id).await.unwrap().header;
	assert_eq!(saved.trashed_worktree, Some(trashed), "kept across a restart");
	assert_eq!(saved.pull_request.unwrap().url, URL);
}

#[tokio::test]
async fn a_failed_attempt_to_open_a_pull_request_cleans_nothing() {
	let mut work = Work::new().await;
	work
		.turn("open the PR", &ran("call-pr", CREATE, "Exit code 1\nrefused", true))
		.await;
	work.is_kept().await;
	assert_eq!(work.header().await.pull_request, None);
}

#[tokio::test]
async fn unfinished_work_goes_back_to_the_agent_three_times_and_then_to_the_user() {
	let mut work = Work::new().await;
	std::fs::write(work.root.join("left"), "x").unwrap();
	let mut settled = work.stage.coder.state.turn_settled.subscribe();
	work.turn("open the PR", &opens_the_pr()).await;
	for time in 1..=MAX {
		work.starts_turn(None, &format!("Reminder {time} of 3")).await;
		work.answers(&[]).await;
	}
	let line = work.is_said("Kept the work folder").await;
	assert!(line.contains("1 changed file(s) are not committed"), "{line}");
	work.is_kept().await;
	assert_eq!(work.reminders(), MAX);
	let mut asked = false;
	while let Ok(settled) = settled.try_recv() {
		asked |= matches!(settled.outcome, TurnOutcome::NeedsInput { .. });
	}
	assert!(asked, "the user is told");

	// Told once; and once the work is in the pull request it is cleaned up after all.
	work.turn("look again", &[]).await;
	work.is_kept().await;
	commit(&work.root, "left");
	push(&work.root);
	work.turn("now", &[]).await;
	work.is_trashed().await;
	assert_eq!(work.reminders(), MAX);
}

const MAX: usize = 3;

#[tokio::test]
async fn unpushed_commits_send_the_agent_back_until_they_are_pushed() {
	let mut work = Work::new().await;
	commit(&work.root, "c");
	work.turn("open the PR", &opens_the_pr()).await;
	work.starts_turn(None, "1 commit(s) are not pushed").await;
	work.is_kept().await;
	push(&work.root);
	work.answers(&[]).await;
	work.is_trashed().await;
}

#[tokio::test]
async fn a_failing_trash_keeps_the_folder_and_the_chat_says_why() {
	let mut work = Work::new().await;
	work.bin.is_broken.store(true, Ordering::Relaxed);
	work.turn("open the PR", &opens_the_pr()).await;
	let line = work.is_said("Kept the work folder").await;
	assert!(line.contains("the trash is full"), "{line}");
	work.is_kept().await;
	assert!(work.noted().is_empty());
	let header = work.header().await;
	assert_eq!(header.worktree_root.as_deref(), Some(work.root.as_str()));
	assert_eq!(header.trashed_worktree, None);
	let listed = git(&work.project, &["worktree", "list"]);
	assert!(listed.contains(work.root.as_str()));
}

/// A chat whose tools stay in the main checkout adds `.worktrees/own` itself,
/// does `work_in` there and opens the pull request of it.
async fn adds_a_folder(work: &mut Work, work_in: impl FnOnce(&Utf8Path)) -> Utf8PathBuf {
	{
		let rt = work.stage.rt().await;
		let mut session = rt.session.lock().await;
		session.header.worktree_root = None;
		session.header.worktree_branch = None;
	}
	work.starts_turn(Some("build it"), "build it").await;
	let root = work.project.join(".worktrees/own");
	git(
		&work.project,
		&["worktree", "add", "-q", root.as_str(), "-b", "moon/own"],
	);
	commit(&root, "own");
	push(&root);
	work_in(&root);
	let add = ran("call-add", "git worktree add .worktrees/own -b moon/own", "ok", false);
	let create = ran("call-pr", "gh pr create --head moon/own", URL, false);
	work.answers(&[add, create].concat()).await;
	root
}

#[tokio::test]
async fn a_folder_the_chat_added_itself_is_trashed_and_the_chat_told() {
	let mut work = Work::new().await;
	let root = adds_a_folder(&mut work, |_| {}).await;
	work.is_said("in the system's trash").await;
	assert!(!root.exists());
	assert!(work.root.join(".git").exists(), "a folder it did not add");
	assert_eq!(work.header().await.worktree_root, None, "the chat itself is not moved");

	work.turn("carry on", &[]).await;
	let heard = work.stage.hears("carry on").await.to_string();
	assert!(
		heard.contains("system's trash") && heard.contains("moon/own"),
		"{heard}"
	);
	work.turn("and once more", &[]).await;
	let heard = work.stage.hears("and once more").await.to_string();
	assert!(!heard.contains("system's trash"), "told once: {heard}");

	// A chat read anew has not heard it, and the folder is still gone.
	work.stage.restart().await;
	work.stage.coder.state.reviews_off.store(true, Ordering::Relaxed);
	work
		.stage
		.coder
		.open_session(work.stage.session_id.clone())
		.await
		.unwrap();
	work.turn("after a restart", &[]).await;
	let heard = work.stage.hears("after a restart").await.to_string();
	assert!(
		heard.contains("system's trash") && heard.contains("moon/own"),
		"{heard}"
	);
}

#[tokio::test]
async fn unfinished_work_in_an_added_folder_sends_the_agent_back() {
	let mut work = Work::new().await;
	let root = adds_a_folder(&mut work, |root| std::fs::write(root.join("left"), "x").unwrap()).await;
	let heard = work.stage.hears(REMINDER).await.to_string();
	assert!(heard.contains(".worktrees/own"), "{heard}");
	assert!(root.join("left").exists());
}

#[tokio::test]
async fn a_folder_that_was_there_before_the_command_is_not_the_chats() {
	let mut work = Work::new().await;
	let root = work.project.join(".worktrees/own");
	git(
		&work.project,
		&["worktree", "add", "-q", root.as_str(), "-b", "moon/own"],
	);
	push(&root);
	// Older than the turn by more than the clocks may differ.
	tokio::time::sleep(Duration::from_millis(1500)).await;
	{
		let rt = work.stage.rt().await;
		rt.session.lock().await.header.worktree_root = None;
	}
	let add = ran("call-add", "git worktree add .worktrees/own moon/own", "ok", false);
	let create = ran("call-pr", "gh pr create --head moon/own", URL, false);
	work.turn("open the PR", &[add, create].concat()).await;
	tokio::time::sleep(Duration::from_millis(500)).await;
	assert!(root.join(".git").exists());
	assert!(work.header().await.added_worktrees.is_empty());
}

/// What the forge says of a pull request of the work folder as it is now.
fn pull(work: &Work, is_open: bool, branch: &str) -> PullRequestState {
	PullRequestState {
		is_open,
		branch: branch.to_owned(),
		head: git(&work.root, &["rev-parse", "HEAD"]).trim().to_owned(),
		is_default_branch: false,
	}
}

#[tokio::test]
async fn a_closed_pull_request_takes_no_more_work() {
	let mut work = Work::new().await;
	work.forge_says(Ok(pull(&work, false, "moon/task")));
	std::fs::write(work.root.join("more"), "x").unwrap();
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_said("no longer open").await;
	work.is_kept().await;
	assert_eq!((work.reminders(), work.header().await.pull_request), (0, None));
}

#[tokio::test]
async fn the_forges_branch_counts_not_the_one_the_command_suggested() {
	let mut work = Work::new().await;
	work.forge_says(Ok(pull(&work, true, "moon/task")));
	let create = ran("call-pr", "gh pr create --head wrong-guess", URL, false);
	work.turn("open the PR", &create).await;
	work.is_trashed().await;
	assert_eq!(work.header().await.pull_request.unwrap().branch, "moon/task");
}

#[tokio::test]
async fn a_folder_that_is_not_at_the_pull_requests_commit_stays() {
	let mut work = Work::new().await;
	let mut other = pull(&work, true, "moon/task");
	other.head = "0".repeat(40);
	work.forge_says(Ok(other));
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_said("is not at the commit").await;
	work.is_kept().await;
}

#[tokio::test]
async fn a_pull_request_of_the_default_branch_is_left_alone() {
	let mut work = Work::new().await;
	let mut default = pull(&work, true, "moon/task");
	default.is_default_branch = true;
	work.forge_says(Ok(default));
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_kept().await;
}

#[tokio::test]
async fn a_forge_that_does_not_answer_is_asked_again_and_then_given_up_on() {
	let mut work = Work::new().await;
	work.forge_says(Err(LookUpError::Unreachable("no network".to_owned())));
	work.turn("open the PR", &opens_the_pr()).await;
	let line = work.is_said("could not be asked about").await;
	assert!(line.contains("no network"), "{line}");
	assert!(work.asked() > 3, "{}", work.asked());
	work.is_kept().await;
}

#[tokio::test]
async fn a_forge_that_answers_later_is_acted_on() {
	let mut work = Work::new().await;
	work.forge_says(Err(LookUpError::Unreachable("no network".to_owned())));
	work.turn("open the PR", &opens_the_pr()).await;
	tokio::time::sleep(Duration::from_millis(100)).await;
	work.forge_says(Ok(pull(&work, true, "moon/task")));
	work.is_trashed().await;
}

#[tokio::test]
async fn an_address_that_is_not_the_projects_is_dropped() {
	let mut work = Work::new().await;
	work.forge_says(Err(LookUpError::NotTheProjects("another remote".to_owned())));
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_said("Nothing is cleaned up").await;
	work.is_kept().await;
	assert_eq!(work.header().await.pull_request, None);
}

#[tokio::test]
async fn the_forge_is_not_asked_while_the_chat_has_work_going() {
	let mut work = Work::new().await;
	work.starts_turn(Some("build it"), "build it").await;
	work.stage.say(&starts("b1"));
	work.answers(&opens_the_pr()).await;
	tokio::time::sleep(Duration::from_millis(300)).await;
	assert_eq!(work.asked(), 0);
}

#[tokio::test]
async fn unsaved_text_in_the_editor_keeps_the_folder_until_it_is_saved() {
	let mut work = Work::new().await;
	work.stage.coder.set_unsaved_folders(vec![work.root.to_string()]);
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_kept().await;
	work.stage.coder.set_unsaved_folders(Vec::new());
	work.is_trashed().await;
}

#[tokio::test]
async fn submodule_repositories_of_its_own_keep_the_folder() {
	let mut work = Work::new().await;
	std::fs::create_dir_all(work.project.join(".git/worktrees/moon-task/modules/sub")).unwrap();
	work.turn("open the PR", &opens_the_pr()).await;
	let line = work.is_said("Kept the work folder").await;
	assert!(line.contains("submodule"), "{line}");
	work.is_kept().await;
}

#[tokio::test]
async fn a_failing_git_status_keeps_the_folder() {
	let mut work = Work::new().await;
	std::fs::write(work.project.join(".git/worktrees/moon-task/index"), "broken").unwrap();
	work.turn("open the PR", &opens_the_pr()).await;
	let line = work.is_said("Kept the work folder").await;
	assert!(line.contains("git could not tell"), "{line}");
	work.is_kept().await;
}

#[tokio::test]
async fn the_branch_the_pull_request_was_opened_on_counts_not_a_later_one() {
	let mut work = Work::new().await;
	work.starts_turn(Some("two things"), "two things").await;
	work.stage.say(&opens_the_pr());
	work.has_noted_the_pr().await;
	git(&work.root, &["switch", "-qc", "moon/next"]);
	push(&work.root);
	work.answers(&[]).await;
	work.is_kept().await;
	assert_eq!(work.header().await.pull_request.unwrap().branch, "moon/task");
}

#[tokio::test]
async fn a_pull_request_of_another_branch_leaves_the_folder() {
	let mut work = Work::new().await;
	let other = ran("call-pr", "gh pr create --head moon/other", URL, false);
	work.turn("open the PR", &other).await;
	work.is_kept().await;
}

#[tokio::test]
async fn a_running_job_keeps_the_folder_until_it_ends() {
	let mut work = Work::new().await;
	work.starts_turn(Some("open the PR"), "open the PR").await;
	work.stage.say(&starts("b1"));
	work.answers(&opens_the_pr()).await;
	work.is_kept().await;
	work.stage.say(&goes_on_after("b1", "completed", "done", "It passed."));
	work.stage.turn_ends().await;
	work.is_trashed().await;
}

#[tokio::test]
async fn a_running_sub_agent_keeps_the_folder_until_it_ends() {
	let mut work = Work::new().await;
	let entry = work.stage.coder.state.detached_tasks.write().await.register(
		&work.stage.session_id,
		"sub-1",
		work.project.to_string(),
		CancellationToken::new(),
	);
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_kept().await;
	DetachedTaskRegistry::settle(&entry, DetachedFinish::Aborted).await;
	work.is_trashed().await;
}

#[tokio::test]
async fn another_busy_chat_in_the_folder_keeps_it_until_that_one_is_done() {
	let mut work = Work::new().await;
	// Another chat's sub-agent, and then another chat itself, at work in the folder.
	let entry = work.stage.coder.state.detached_tasks.write().await.register(
		"another-chat",
		"sub-2",
		work.root.to_string(),
		CancellationToken::new(),
	);
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_kept().await;

	let (fs, _) = work.stage.coder.state.active_folder_session().await.unwrap();
	let mut other = Session::new_blank();
	other.header.worktree_root = Some(work.root.to_string());
	let id = other.header.id.clone();
	let other = Arc::new(SessionRuntime::new(other));
	other.turn.lock().await.cancel = Some(CancellationToken::new());
	fs.runtimes.write().await.insert(id, other.clone());
	DetachedTaskRegistry::settle(&entry, DetachedFinish::Aborted).await;
	work.is_kept().await;

	other.turn.lock().await.cancel = None;
	work.is_trashed().await;
	// The other chat finds its way back too.
	let header = other.session.lock().await.header.clone();
	assert_eq!(header.worktree_root, None);
	assert!(header.trashed_worktree.is_some());
}

#[tokio::test]
async fn an_active_goal_keeps_the_folder_until_it_is_met() {
	let mut work = Work::new().await;
	work.starts_turn(Some("/goal open the PR"), "Goal: open the PR").await;
	work.answers(&opens_the_pr()).await;
	work.starts_turn(None, "goal_check").await;
	work.is_kept().await;
	let rt = work.stage.rt().await;
	let sink = FolderEventSink::new(
		work.stage.coder.state.events.clone(),
		work.project.to_string(),
		work.stage.session_id.clone(),
	);
	let report = json!({ "status": "done", "note": "opened" });
	goals::report(&work.stage.coder.state, &rt, &sink, &report)
		.await
		.unwrap();
	work.answers(&[]).await;
	work.is_trashed().await;
}

#[tokio::test]
async fn a_stopped_turn_cleans_nothing() {
	let mut work = Work::new().await;
	work.starts_turn(Some("open the PR"), "open the PR").await;
	work.stage.say(&opens_the_pr());
	work.has_noted_the_pr().await;
	work.stage.coder.abort().await;
	work.stage.turn_ends().await;
	work.is_kept().await;
}

#[tokio::test]
async fn the_main_checkout_is_never_touched() {
	let mut work = Work::new().await;
	work.stage.rt().await.session.lock().await.header.worktree_root = None;
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_kept().await;
	assert!(work.project.join("a").exists());
}

#[tokio::test]
async fn a_folder_the_chat_only_entered_stays() {
	let mut work = Work::new().await;
	work.stage.rt().await.session.lock().await.header.made_worktree = None;
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_kept().await;
}

#[tokio::test]
async fn only_a_folder_in_the_projects_worktrees_is_a_work_folder() {
	let work = Work::new().await;
	let state = &work.stage.coder.state;
	assert!(project_of_worktree(state, work.root.as_str()).await.is_some());
	assert!(
		project_of_worktree(state, work.project.as_str()).await.is_none(),
		"the main checkout"
	);
	// One outside `.worktrees/` is never bound in the first place.
	let home = tempfile::TempDir::new().unwrap();
	let beside = Utf8Path::from_path(home.path()).unwrap().join("beside");
	git(
		&work.project,
		&["worktree", "add", "-q", beside.as_str(), "-b", "moon/beside"],
	);
	let refused = state
		.workspaces
		.add_worktree_folder(beside, work.project.to_string(), "moon/beside".into())
		.await;
	assert!(refused.is_err());
	// One deeper down is, and still is not a work folder: only a direct child is.
	let nested = work.project.join(".worktrees/group/nested");
	git(
		&work.project,
		&["worktree", "add", "-q", nested.as_str(), "-b", "moon/nested"],
	);
	let added = state
		.workspaces
		.add_worktree_folder(nested, work.project.to_string(), "moon/nested".into())
		.await
		.unwrap();
	assert!(project_of_worktree(state, &added.folder.path).await.is_none());
}

impl Work {
	/// A chat whose folder is in the trash.
	async fn cleaned() -> Work {
		let mut work = Work::new().await;
		work.turn("open the PR", &opens_the_pr()).await;
		work.is_trashed().await;
		work
	}

	fn branch_of_the_folder(&self) -> String {
		git(&self.root, &["branch", "--show-current"]).trim().to_owned()
	}

	/// The turn did not run, and the chat says why.
	async fn is_refused(&mut self, message: &str) -> String {
		let runs = self.stage.read("runs.log");
		self.stage.coder.send(message.into(), Vec::new()).await.unwrap();
		let seen = self.stage.turn_ends().await;
		let Some(CoderEvent::Error { message: why }) = seen.into_iter().next_back() else {
			panic!("the turn did not fail");
		};
		assert!(why.contains("can't be made again"), "{why}");
		assert!(!self.stage.read("stdin.log").contains(message), "claude was asked");
		assert_eq!(self.stage.read("runs.log"), runs, "claude was started");
		why
	}
}

#[tokio::test]
async fn a_message_to_a_cleaned_chat_runs_in_its_folder_on_its_branch() {
	let mut work = Work::cleaned().await;
	work
		.starts_turn(Some("fix the review comment"), "fix the review comment")
		.await;
	assert_eq!(work.branch_of_the_folder(), "moon/task");
	let header = work.header().await;
	assert_eq!(header.worktree_root.as_deref(), Some(work.root.as_str()));
	assert_eq!(header.trashed_worktree, None);
	assert_eq!(work.stage.coder.state.workspaces.folders().await.len(), 2);
	commit(&work.root, "c");
	push(&work.root);
	work.answers(&[]).await;

	// Finished and pushed, it goes to the trash again.
	work.is_said("in the system's trash").await;
	assert!(!work.root.exists());
	assert_eq!(work.bin.moved.lock().unwrap().len(), 2);
	assert!(git(&work.project, &["log", "--format=%s", "moon/task"]).starts_with('c'));
	assert_eq!(git(&work.project, &["branch", "--show-current"]).trim(), "main");
}

#[tokio::test]
async fn the_folder_is_made_again_after_a_restart() {
	let mut work = Work::cleaned().await;
	work.stage.restart().await;
	work
		.stage
		.coder
		.open_session(work.stage.session_id.clone())
		.await
		.unwrap();
	work.starts_turn(Some("one more thing"), "one more thing").await;
	assert_eq!(work.branch_of_the_folder(), "moon/task");
	assert_eq!(work.header().await.worktree_root.as_deref(), Some(work.root.as_str()));
}

#[tokio::test]
async fn a_deleted_branch_refuses_the_turn_instead_of_using_the_main_checkout() {
	let mut work = Work::cleaned().await;
	git(&work.project, &["branch", "-qD", "moon/task"]);
	git(&work.project, &["push", "-q", "origin", "--delete", "moon/task"]);
	let why = work.is_refused("fix it").await;
	assert!(why.contains("moon/task"), "{why}");
	assert!(!work.root.exists());
	assert_eq!(git(&work.project, &["status", "--porcelain"]), "");
	// Brought back, the next message runs.
	git(&work.project, &["branch", "moon/task", "main"]);
	work.starts_turn(Some("again"), "again").await;
	assert_eq!(work.branch_of_the_folder(), "moon/task");
}

#[tokio::test]
async fn a_branch_in_use_elsewhere_or_another_checkout_at_the_path_refuses_the_turn() {
	let mut work = Work::cleaned().await;
	git(&work.project, &["switch", "-q", "moon/task"]);
	work.is_refused("fix it").await;
	git(&work.project, &["switch", "-q", "main"]);
	git(
		&work.project,
		&["worktree", "add", "-qb", "moon/else", work.root.as_str()],
	);
	let why = work.is_refused("fix it now").await;
	assert!(why.contains("not on `moon/task`"), "{why}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_during_the_clean_up_waits_and_runs_in_the_folder_made_again() {
	let mut work = Work::new().await;
	*work.bin.takes.lock().unwrap() = Duration::from_millis(600);
	work.turn("open the PR", &opens_the_pr()).await;
	while !work.bin.is_moving.load(Ordering::SeqCst) {
		tokio::time::sleep(Duration::from_millis(5)).await;
	}
	assert!(work.root.exists(), "the folder is still on its way");
	work.starts_turn(Some("and another thing"), "and another thing").await;
	assert_eq!(work.branch_of_the_folder(), "moon/task");
	assert_eq!(work.bin.moved.lock().unwrap().len(), 1, "it was trashed first");
	assert_eq!(work.header().await.worktree_root.as_deref(), Some(work.root.as_str()));
}

#[tokio::test]
async fn a_chat_moved_to_another_folder_keeps_that_one() {
	let work = Work::cleaned().await;
	let rt = work.stage.rt().await;
	rt.session.lock().await.header.worktree_root = Some("/elsewhere".into());
	let sink = FolderEventSink::new(
		work.stage.coder.state.events.clone(),
		work.project.to_string(),
		work.stage.session_id.clone(),
	);
	reopen(&work.stage.coder.state, &rt, &sink).await.unwrap();
	let header = work.header().await;
	assert_eq!(header.worktree_root.as_deref(), Some("/elsewhere"));
	assert_eq!(header.trashed_worktree, None);
	assert!(!work.root.exists());
}
