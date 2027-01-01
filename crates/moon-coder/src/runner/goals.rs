//! Keeps a chat at work until its goal is met
//! ([ADR 0178](../../../../specs/decisions/0178-goals.md)).

use std::sync::atomic::Ordering;
use std::sync::Weak;
use std::time::Duration;

use super::resume_goals::latest_goal;
use super::*;
use crate::goal::{self, Command, Goal, GoalStatus};
use crate::jobs::{this_rook, Job};
use moon_protocol::git::{GitFileStatus, GitStatusEntry};

/// How often a chat that waits is looked at. No model is asked for this.
const CHECK: Duration = match cfg!(test) {
	true => Duration::from_millis(50),
	false => Duration::from_secs(60),
};

/// How long a chat waits before its agent is asked to look at what it waits for.
const LONG_WAIT: Duration = match cfg!(test) {
	true => Duration::from_secs(2),
	false => Duration::from_secs(30 * 60),
};

const STOPPED: &str = "The agent was stopped.";

/// Untracked files whose changes are looked at. There may be very many.
const MAX_UNTRACKED: usize = 200;

/// What became of a user's message that may be about a goal.
pub(super) enum Heard {
	/// The message to send, reworded when it sets a goal.
	Send(String),
	/// It took the goal away. There is nothing for the agent to do.
	Removed,
}

fn change<T>(rt: &SessionRuntime, act: impl FnOnce(&mut Option<Goal>) -> T) -> T {
	act(&mut rt.goal.lock().unwrap_or_else(|err| err.into_inner()))
}

pub(super) fn of(rt: &SessionRuntime) -> Option<Goal> {
	change(rt, |goal| goal.clone())
}

pub(super) fn is_active(rt: &SessionRuntime) -> bool {
	change(rt, |goal| goal.as_ref().is_some_and(Goal::is_active))
}

/// Puts back the goal read from the chat's file.
pub(super) fn restore(rt: &SessionRuntime, goal: Option<Goal>) {
	change(rt, |known| *known = goal);
}

/// Writes the goal to the chat's file. A chat without one yet gets it with its
/// first message.
pub(super) async fn keep(rt: &SessionRuntime) {
	// The record says which Rook works on it, so that no other one takes it up.
	let owner = match jobs::is_closing(rt) {
		true => String::new(),
		false => this_rook(),
	};
	change(rt, |goal| {
		if let Some(goal) = goal {
			goal.owner = owner;
		}
	});
	let (dir, header) = {
		let session = rt.session.lock().await;
		(session.session_dir.clone(), session.header.clone())
	};
	let Some(dir) = dir else {
		return;
	};
	if let Err(err) = sessions::append_record(&dir, &header, &SessionRecord::Goal(of(rt))).await {
		tracing::warn!(error = %err, "could not record a chat's goal");
	}
}

/// Gives up this Rook's claim on a goal as it closes, for the next start. One of
/// another Rook stays.
pub(super) async fn release(rt: &SessionRuntime) {
	if of(rt).is_some_and(|goal| goal.is_active() && goal.owner == this_rook()) {
		keep(rt).await;
	}
}

/// Records the goal as it is now and shows it in the panel.
pub(super) async fn changed(rt: &SessionRuntime, sink: &FolderEventSink) {
	keep(rt).await;
	sink.send(CoderEvent::GoalChanged { goal: of(rt) });
}

/// Gives a chat of an issue its goal. The issue's own text is not in it: others
/// can have written that.
pub(super) fn set(rt: &SessionRuntime, text: &str) {
	change(rt, |goal| *goal = Some(Goal::new(text)));
}

/// Gives a worker its task as its goal.
pub(super) fn give(rt: &SessionRuntime, task: &str) {
	change(rt, |goal| *goal = Some(Goal::for_worker(task)));
}

/// Takes a coordinator's steer into its worker's goal. Returns the goal as it
/// was, to put back if the message can't be sent.
pub(super) fn steer(rt: &SessionRuntime, instruction: &str) -> Option<Goal> {
	change(rt, |goal| {
		let before = goal.clone();
		if let Some(goal) = goal {
			goal.steer(instruction);
		}
		before
	})
}

/// The coordinator stops its worker. Called before the turn is cancelled, so
/// that the stop is not read as the user's.
pub(super) async fn stop_by_coordinator(rt: &SessionRuntime, sink: &FolderEventSink, give_up: bool) {
	let has_goal = change(rt, |goal| {
		let Some(goal) = goal else {
			return false;
		};
		goal.stop_by_coordinator(give_up);
		true
	});
	if has_goal {
		changed(rt, sink).await;
	}
}

/// The user stops a chat that its coordinator had stopped already.
pub(super) async fn stop_by_user(state: &Arc<CoderState>, rt: &SessionRuntime, sink: &FolderEventSink) {
	if !change(rt, |goal| goal.as_mut().is_some_and(Goal::stop_by_user)) {
		return;
	}
	changed(rt, sink).await;
	// The end of a running turn tells of it.
	if !is_at_work(rt).await {
		tell_coordinator(state, rt, sink).await;
	}
}

/// Records, as a turn ends, whether the goal tells the coordinator of it, so
/// that the coordinator does not get a second notice for the turn.
pub(super) fn note_end(rt: &SessionRuntime, succeeded: bool) {
	let speaks = change(rt, |goal| {
		goal.as_ref().is_some_and(|goal| match goal.is_active() {
			// It is sent back to work.
			true => succeeded,
			false => !goal.told,
		})
	});
	rt.goal_speaks.store(speaks, Ordering::Relaxed);
}

/// Tells a worker's coordinator, once, how the goal ended.
pub(super) async fn tell_coordinator(state: &Arc<CoderState>, rt: &SessionRuntime, sink: &FolderEventSink) {
	let has_news = |goal: &Goal| !goal.is_active() && !goal.told;
	if !change(rt, |goal| goal.as_ref().is_some_and(has_news)) {
		return;
	}
	let worker = sink.session_id();
	let handle = CoderHandle { state: state.clone() };
	// Mounts the coordinator after a restart.
	let Some(coordinator) = handle.attached_coordinator_of(worker).await else {
		return;
	};
	let goal = change(rt, |goal| {
		let goal = goal.as_mut().filter(|goal| has_news(goal))?;
		goal.told = true;
		Some(goal.clone())
	});
	let Some(goal) = goal else {
		return;
	};
	keep(rt).await;
	let label = worker_label(state, worker).await;
	let note = truncate_for_notice(&goal.note, WORKER_PROMPT_NOTICE_MAX);
	let (how, next) = match goal.status {
		GoalStatus::Done => ("done", "Check it with `observe_worker` or `review_worker_changes`."),
		GoalStatus::Blocked => ("blocked", "Help it with `steer_worker` if you can, or tell the user."),
		GoalStatus::Paused => (
			"paused",
			"The user stopped it, and only the user goes on with it: don't steer it on.",
		),
		GoalStatus::Stuck | GoalStatus::Active => ("stuck", "Steer it on, tell the user, or carry on another way."),
	};
	let notice = format!("Worker {label}: its goal is {how}. {note}\n{next}");
	jobs::wake(state, &coordinator, notice).await;
}

/// Takes in a message of the user's: `/goal` sets or removes a goal, and any
/// other message goes on with one that rested. The caller records the goal after
/// the message, so that rewinding to before the message takes it back too.
pub(super) async fn hear(state: &CoderState, rt: &SessionRuntime, sink: &FolderEventSink, message: String) -> Heard {
	// Canopy's chat only oversees others; it has no work of its own.
	if state.overseer.get().is_some() {
		return Heard::Send(message);
	}
	let message = match goal::command(&message) {
		Some(Command::Set(text)) => {
			change(rt, |goal| *goal = Some(Goal::new(&text)));
			goal::opening(&text)
		}
		Some(Command::Remove) => {
			if change(rt, Option::take).is_some() {
				changed(rt, sink).await;
			}
			return Heard::Removed;
		}
		None => {
			if !change(rt, |goal| goal.as_mut().is_some_and(Goal::resume)) {
				return Heard::Send(message);
			}
			message
		}
	};
	sink.send(CoderEvent::GoalChanged { goal: of(rt) });
	Heard::Send(message)
}

/// Rests the goal when the turn that ends was stopped or failed. The caller
/// holds the turn's lock and clears the turn next, so that a message the user
/// sends right after finds the goal at rest and goes on with it.
pub(super) fn settle(rt: &SessionRuntime, result: &Result<(), CoderError>, was_stopped: bool) {
	// Rook ends the turn when it closes. The goal is still the user's wish.
	if jobs::is_closing(rt) {
		return;
	}
	change(rt, |goal| {
		let Some(goal) = goal.as_mut().filter(|goal| goal.is_active()) else {
			return;
		};
		match result {
			Ok(()) if !was_stopped => goal.limit_is_over(),
			Ok(()) | Err(CoderError::Aborted) => goal.rest(GoalStatus::Paused, STOPPED),
			Err(CoderError::PlanLimit { resets_at, .. }) => goal.hit_limit(*resets_at, current_time_ms()),
			Err(err) => goal.rest(GoalStatus::Stuck, format!("A turn failed: {err}")),
		}
	});
}

/// What the end of a turn means for the goal.
pub(super) enum Next {
	/// Nothing to do: no goal, or it rests.
	Rest,
	/// The chat is woken when its background work ends.
	Wait,
	/// A plan limit holds it up until then, in ms since 1970.
	AwaitReset(i64),
	/// Send this to the agent.
	GoOn(String),
}

/// Decides how a chat with a goal goes on after a turn, which [`settle`] has
/// seen before.
pub(super) async fn after_turn(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink) -> Next {
	if jobs::is_closing(rt) {
		return Next::Rest;
	}
	let Some(goal) = of(rt) else {
		return Next::Rest;
	};
	if matches!(goal.status, GoalStatus::Paused | GoalStatus::Stuck) {
		changed(rt, sink).await;
	}
	if !goal.is_active() && !is_at_work(rt).await {
		tell_coordinator(state, rt, sink).await;
	}
	// The end of a newer turn decides for itself.
	if !goal.is_active() || is_at_work(rt).await {
		return Next::Rest;
	}
	if let Some(at) = goal.resume_at_ms {
		changed(rt, sink).await;
		return Next::AwaitReset(at);
	}
	if !waited_for(state, rt, sink.session_id()).await.names.is_empty() {
		// A turn that went through may have ended a wait for a reset.
		keep(rt).await;
		return Next::Wait;
	}
	let work = state_of_the_work(state, rt, sink).await;
	let goes_on = change(rt, |goal| goal.as_mut().is_some_and(|goal| goal.ended_a_turn(work)));
	let Some(goal) = of(rt) else {
		return Next::Rest;
	};
	if goes_on {
		changed(rt, sink).await;
		return Next::GoOn(goal::reminder(&goal));
	}
	give_up(state, rt, sink).await;
	Next::Rest
}

/// Carries out what [`after_turn`] decided, once the turn is settled.
pub(super) fn follow(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink, next: Next) {
	let (state, sink) = (state.clone(), sink.clone());
	match next {
		Next::Rest => {}
		Next::GoOn(text) => {
			let rt = rt.clone();
			tokio::spawn(async move { say(&state, &rt, &sink, text).await });
		}
		Next::Wait => {
			let watch = rt.goal_watch.fetch_add(1, Ordering::Relaxed) + 1;
			// Weak: a chat that is closed is not kept for this.
			tokio::spawn(watch_over(state, Arc::downgrade(rt), sink, watch));
		}
		Next::AwaitReset(at) => {
			let watch = rt.goal_watch.fetch_add(1, Ordering::Relaxed) + 1;
			tokio::spawn(await_reset(state, Arc::downgrade(rt), sink, watch, at));
		}
	}
}

/// Looks after a chat that waits. What it waits for wakes it, but not all of it
/// does: a worker or a sub-agent that the user stops says nothing.
async fn watch_over(state: Arc<CoderState>, rt: Weak<SessionRuntime>, sink: FolderEventSink, watch: u64) {
	let started = tokio::time::Instant::now();
	let mut was_idle = false;
	loop {
		tokio::time::sleep(CHECK).await;
		let Some(rt) = rt.upgrade() else {
			return;
		};
		// The end of a later turn has set a watch of its own.
		if !may_go_on(&rt).await || rt.goal_watch.load(Ordering::Relaxed) != watch {
			return;
		}
		if is_at_work(&rt).await {
			was_idle = false;
			continue;
		}
		let waited_for = waited_for(&state, &rt, sink.session_id()).await;
		if !waited_for.names.is_empty() {
			was_idle = false;
			if started.elapsed() < LONG_WAIT || !waited_for.needs_a_look {
				continue;
			}
			return ask_about(&state, &rt, &sink, &waited_for.names).await;
		}
		// Twice, since news of what just ended may be on its way.
		if was_idle {
			if let Some(goal) = of(&rt) {
				say(&state, &rt, &sink, goal::reminder(&goal)).await;
			}
			return;
		}
		was_idle = true;
	}
}

/// Sends the agent back to work when a plan limit has reset, unless the wait
/// ended before. The clock is looked at in steps, since a sleeping PC stops
/// tokio's timers.
async fn await_reset(state: Arc<CoderState>, rt: Weak<SessionRuntime>, sink: FolderEventSink, watch: u64, at: i64) {
	loop {
		let Some(rt) = rt.upgrade() else {
			return;
		};
		let still_waits = of(&rt).is_some_and(|goal| goal.resume_at_ms == Some(at));
		if !still_waits || rt.goal_watch.load(Ordering::Relaxed) != watch || !may_go_on(&rt).await {
			return;
		}
		// A deleted chat is gone from its folder.
		let mounted = state.runtime_for_session(sink.session_id()).await;
		if !mounted.is_some_and(|(mounted, _)| Arc::ptr_eq(&mounted, &rt)) {
			return;
		}
		let left = u64::try_from(at - current_time_ms()).unwrap_or(0);
		if left == 0 && !is_at_work(&rt).await {
			change(&rt, |goal| {
				if let Some(goal) = goal {
					goal.limit_is_over();
				}
			});
			changed(&rt, &sink).await;
			if let Some(goal) = of(&rt) {
				say(&state, &rt, &sink, goal::limit_over(&goal)).await;
			}
			return;
		}
		drop(rt);
		let step = match left {
			0 => CHECK,
			left => CHECK.min(Duration::from_millis(left)),
		};
		tokio::time::sleep(step).await;
	}
}

/// Asks the agent whether what it has long waited for gets on.
async fn ask_about(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink, waited_for: &[String]) {
	let asks = change(rt, |goal| goal.as_mut().is_some_and(Goal::asks_again));
	let Some(goal) = of(rt) else {
		return;
	};
	if !asks {
		return give_up(state, rt, sink).await;
	}
	keep(rt).await;
	say(state, rt, sink, goal::still_waiting(&goal, waited_for)).await;
}

pub(super) async fn is_at_work(rt: &SessionRuntime) -> bool {
	rt.turn.lock().await.cancel.is_some()
}

async fn may_go_on(rt: &SessionRuntime) -> bool {
	is_active(rt) && !jobs::is_closing(rt) && !rt.session.lock().await.header.archived
}

/// Sends the agent a message of Rook's, unless it is at work by now or may not
/// go on.
async fn say(state: &Arc<CoderState>, rt: &SessionRuntime, sink: &FolderEventSink, text: String) {
	if !is_at_work(rt).await && may_go_on(rt).await {
		jobs::wake(state, sink.session_id(), text).await;
	}
}

/// The agent was stopped, or what it waited for, while no turn ran.
pub(super) async fn pause(state: &Arc<CoderState>, rt: &SessionRuntime, sink: &FolderEventSink) {
	if is_active(rt) && !is_at_work(rt).await {
		rest(rt, sink, GoalStatus::Paused, STOPPED).await;
		tell_coordinator(state, rt, sink).await;
	}
}

/// The chat was put away. Nothing may start it again but a message.
pub(super) async fn put_away(rt: &SessionRuntime, sink: &FolderEventSink) {
	if is_active(rt) {
		rest(rt, sink, GoalStatus::Paused, "The chat was closed.").await;
	}
}

async fn rest(rt: &SessionRuntime, sink: &FolderEventSink, status: GoalStatus, note: &str) {
	change(rt, |goal| {
		if let Some(goal) = goal {
			goal.rest(status, note);
		}
	});
	changed(rt, sink).await;
}

/// Tells of a goal that is stuck by now: the user, and the coordinator, which
/// hears nothing of a worker that is sent back to work.
async fn give_up(state: &Arc<CoderState>, rt: &SessionRuntime, sink: &FolderEventSink) {
	changed(rt, sink).await;
	let note = of(rt).map(|goal| goal.note).unwrap_or_default();
	call_the_user(state, rt, &format!("Rook stopped working on the goal. {note}")).await;
	tell_coordinator(state, rt, sink).await;
}

/// Tells the user that the agent can't go on without them.
async fn call_the_user(state: &CoderState, rt: &SessionRuntime, question: &str) {
	publish_needs_input(state, rt, &json!({ "questions": [{ "question": question }] })).await;
}

/// The jobs that the chat waits for, but for those that never end.
fn jobs_waited_for(rt: &SessionRuntime) -> Vec<Job> {
	let servers = change(rt, |goal| goal.as_ref().map(|goal| goal.servers.clone())).unwrap_or_default();
	let mut jobs = rt.jobs.waited_for();
	jobs.retain(|job| !servers.contains(&job.id));
	jobs
}

pub(super) struct WaitedFor {
	pub(super) names: Vec<String>,
	/// Some of it may run for ever without anybody looking, so the agent is
	/// asked about it in the end. A worker with a goal is looked after by that.
	needs_a_look: bool,
}

/// What will bring the chat back by itself: jobs, sub-agents and workers at work.
pub(super) async fn waited_for(state: &Arc<CoderState>, rt: &SessionRuntime, session_id: &str) -> WaitedFor {
	let mut found: Vec<String> = jobs_waited_for(rt).into_iter().map(|job| job.command).collect();
	if sub_agents(state, session_id).await.running > 0 {
		found.push("a sub-agent".to_owned());
	}
	let mut needs_a_look = !found.is_empty();
	for (worker, worker_rt) in attached_workers(state, session_id).await {
		let is_busy = is_at_work(&worker_rt).await
			|| may_go_on(&worker_rt).await
			|| !worker_rt.jobs.waited_for().is_empty()
			|| sub_agents(state, &worker).await.running > 0;
		if is_busy {
			found.push(format!("worker {}", worker_label(state, &worker).await));
			needs_a_look |= !is_active(&worker_rt);
		}
	}
	WaitedFor {
		names: found,
		needs_a_look,
	}
}

/// The workers of a coordinator whose goal is not met, with how each stands.
/// One that is disconnected, closed, archived, deleted or given up on is not
/// counted. One that is not loaded is read from its file.
async fn unfinished_workers(state: &CoderState, session_id: &str) -> Vec<String> {
	let mut workers = state.coordinator_workers.read().await.workers_of(session_id);
	workers.sort();
	let mut found = Vec::new();
	for (worker, attached) in workers {
		if !attached {
			continue;
		}
		let Some(goal) = goal_of_worker(state, &worker).await else {
			continue;
		};
		if goal.given_up {
			continue;
		}
		let how = match goal.status {
			GoalStatus::Done => continue,
			GoalStatus::Active => "still at work".to_owned(),
			GoalStatus::Paused if goal.stopped_by_coordinator => "stopped by you".to_owned(),
			GoalStatus::Paused => "paused by the user".to_owned(),
			GoalStatus::Blocked => format!("blocked: {}", truncate_for_notice(&goal.note, WORKER_PROMPT_NOTICE_MAX)),
			GoalStatus::Stuck => format!("stuck: {}", truncate_for_notice(&goal.note, WORKER_PROMPT_NOTICE_MAX)),
		};
		found.push(format!("{} is {how}", worker_label(state, &worker).await));
	}
	found
}

/// The goal of a worker that still counts. `None` without one, or once the
/// worker's chat is archived or deleted.
async fn goal_of_worker(state: &CoderState, worker: &str) -> Option<Goal> {
	if let Some((rt, _)) = state.runtime_for_session(worker).await {
		let archived = rt.session.lock().await.header.archived;
		return of(&rt).filter(|_| !archived);
	}
	let folder = find_session_folder(state, worker).await?;
	let dir = sessions_dir(&state.coder_sessions_dir, &folder);
	let loaded = sessions::load(&dir, worker).await.ok()?;
	latest_goal(&loaded.records).filter(|_| !loaded.header.archived)
}

struct SubAgents {
	running: usize,
	ended: usize,
}

async fn sub_agents(state: &CoderState, session_id: &str) -> SubAgents {
	let entries = state.detached_tasks.read().await.entries_of(session_id);
	let mut found = SubAgents { running: 0, ended: 0 };
	for entry in entries {
		match entry.finish.lock().await.is_none() {
			true => found.running += 1,
			false => found.ended += 1,
		}
	}
	found
}

async fn attached_workers(state: &CoderState, session_id: &str) -> Vec<(String, Arc<SessionRuntime>)> {
	let workers = state.coordinator_workers.read().await.workers_of(session_id);
	let mut mounted = Vec::new();
	for (worker, attached) in workers {
		if !attached {
			continue;
		}
		if let Some((worker_rt, _)) = state.runtime_for_session(&worker).await {
			mounted.push((worker, worker_rt));
		}
	}
	mounted
}

/// The checkout the chat works in.
async fn checkout(state: &CoderState, rt: &SessionRuntime, folder: &str) -> Option<Arc<WorkspaceFolderEntry>> {
	let worktree = rt.session.lock().await.header.worktree_root.clone();
	state.folder_entry_for(worktree.as_deref().unwrap_or(folder)).await
}

/// Files with changes that git would commit.
async fn changed_files(checkout: &WorkspaceFolderEntry) -> Vec<GitStatusEntry> {
	let mut files = checkout.host.git_status_entries(&[]).await.unwrap_or_default();
	files.retain(|file| file.status != GitFileStatus::Ignored);
	files
}

/// Changes with every commit, file change, and job, sub-agent or worker that
/// gets on. Without git, which would tell of the files, every tool call counts.
async fn state_of_the_work(state: &CoderState, rt: &SessionRuntime, sink: &FolderEventSink) -> String {
	let jobs = rt.jobs.matching(|job| job.status.is_final()).len();
	let sub_agents = sub_agents(state, sink.session_id()).await.ended;
	let mut workers = Vec::new();
	for (_, worker) in attached_workers(state, sink.session_id()).await {
		workers.push(worker.session.lock().await.messages.len());
	}
	workers.sort_unstable();
	let others = format!("{jobs} {sub_agents} {workers:?}");
	let Some(checkout) = checkout(state, rt, &sink.folder).await else {
		return format!("{others} {}", tool_calls(rt).await);
	};
	let head = checkout.host.git_branch().await.unwrap_or_default().head_short_sha;
	// Holds the content of tracked files, but not of the others.
	let tracked = checkout.host.git_snapshot_baseline().await.ok().flatten();
	let files = changed_files(&checkout).await;
	if head.is_none() && files.is_empty() {
		return format!("{others} {}", tool_calls(rt).await);
	}
	let mut untracked = Vec::new();
	let new = files.iter().filter(|file| file.status == GitFileStatus::Untracked);
	for file in new.take(MAX_UNTRACKED) {
		untracked.push(checkout.host.stat(Utf8Path::new(&file.path)).await.ok());
	}
	format!("{others} {head:?} {tracked:?} {files:?} {untracked:?}")
}

async fn tool_calls(rt: &SessionRuntime) -> usize {
	let session = rt.session.lock().await;
	let is_call = |message: &&ChatMessage| matches!(message, ChatMessage::Tool { .. });
	session.messages.iter().filter(is_call).count()
}

/// What speaks against the goal being met. Only a chat's own worktree is looked
/// at: the main checkout may hold work of the user's.
async fn loose_ends(state: &CoderState, rt: &SessionRuntime, folder: &str) -> Vec<String> {
	let mut found: Vec<String> = jobs_waited_for(rt)
		.into_iter()
		.map(|job| format!("still running: {}", job.command))
		.collect();
	if rt.session.lock().await.header.worktree_root.is_none() {
		return found;
	}
	let Some(checkout) = checkout(state, rt, folder).await else {
		return found;
	};
	let changed = changed_files(&checkout).await.len();
	if changed > 0 {
		found.push(format!("{changed} changed file(s) are not committed"));
	}
	// A coordinator lands or publishes its workers' branches.
	if !of(rt).is_some_and(|goal| goal.from_coordinator) {
		found.extend(unpushed(&checkout).await);
	}
	found
}

/// What says that the branch of a checkout is only on this PC.
async fn unpushed(checkout: &WorkspaceFolderEntry) -> Option<String> {
	let branch = checkout.host.git_branch().await.unwrap_or_default();
	if !branch.has_upstream {
		return Some("the branch has no upstream, so it may not be pushed (`git push -u` sets one)".to_owned());
	}
	(branch.ahead > 0).then(|| format!("{} commit(s) are not pushed", branch.ahead))
}

/// For the coordinator, when its worker's work is only on this PC.
async fn left_to_the_coordinator(state: &CoderState, rt: &SessionRuntime, folder: &str) -> Option<String> {
	if !of(rt).is_some_and(|goal| goal.from_coordinator) {
		return None;
	}
	rt.session.lock().await.header.worktree_root.as_ref()?;
	let checkout = checkout(state, rt, folder).await?;
	unpushed(&checkout).await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Verdict {
	Done,
	Blocked,
	StopWaiting,
}

#[derive(serde::Deserialize)]
struct Report {
	status: Verdict,
	note: String,
	#[serde(default)]
	left: String,
}

/// Runs `report_goal`.
pub(super) async fn report(
	state: &CoderState,
	rt: &SessionRuntime,
	sink: &FolderEventSink,
	args: &Value,
) -> Result<Value, CoderError> {
	let report: Report =
		serde_json::from_value(args.clone()).map_err(|err| CoderError::invalid_args(goal::TOOL, err.to_string()))?;
	let note = report.note.trim();
	if note.is_empty() {
		return Err(CoderError::invalid_args(goal::TOOL, "`note` is empty"));
	}
	if !is_active(rt) {
		return Err(CoderError::tool_failed(
			goal::TOOL,
			"this chat has no goal that is worked on",
		));
	}
	if let Verdict::Blocked = report.status {
		rest(rt, sink, GoalStatus::Blocked, note).await;
		call_the_user(state, rt, note).await;
		return Ok(json!({ "goal": "blocked", "next": "End your turn. The user is told." }));
	}
	if let Verdict::StopWaiting = report.status {
		let running = rt.jobs.waited_for().into_iter().map(|job| job.id);
		change(rt, |goal| {
			if let Some(goal) = goal {
				goal.servers.extend(running);
			}
		});
		keep(rt).await;
		return Ok(json!({ "goal": "active", "next": "Go on with the goal." }));
	}
	let workers = unfinished_workers(state, sink.session_id()).await;
	if !workers.is_empty() {
		return Err(CoderError::tool_failed(
			goal::TOOL,
			format!(
				"not done yet: these workers have not met their goals: {}. Steer each on with `steer_worker` and end \
				 your turn: you are told how it goes. To give one up, call `abort_worker` with `give_up: true`, or \
				 `close_worker` it. If only the user can get you further, report `blocked`.",
				workers.join("; ")
			),
		));
	}
	let left = report.left.trim();
	let found = loose_ends(state, rt, &sink.folder).await;
	if !found.is_empty() && left.is_empty() {
		return Err(CoderError::tool_failed(
			goal::TOOL,
			format!(
				"not done yet: {}. Finish that. If it is meant to stay so, call again and explain it in `left`.",
				found.join("; ")
			),
		));
	}
	let note = match found.is_empty() {
		true => note.to_owned(),
		false => format!("{note}\nLeft as it is ({}): {left}", found.join("; ")),
	};
	let note = match left_to_the_coordinator(state, rt, &sink.folder).await {
		Some(unpushed) => format!("{note}\nLeft to you: {unpushed}."),
		None => note,
	};
	rest(rt, sink, GoalStatus::Done, &note).await;
	Ok(json!({ "goal": "done" }))
}
