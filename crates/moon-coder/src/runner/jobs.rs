//! Keeps a chat's background jobs on record and goes on with the chat when one
//! ends ([ADR 0177](../../../../specs/decisions/0177-workers-resume-after-jobs.md)).

use super::*;
use crate::jobs::{is_alive, result_message, this_rook, Job, JobRunner, JobStatus};
use crate::tools::{read_tail, JobNews, JobSink, BG_DEFAULT_TAIL_BYTES};

/// Writes a job's latest state to the chat's file.
async fn keep(rt: &SessionRuntime, job: &Job) {
	let (dir, header) = {
		let session = rt.session.lock().await;
		(session.session_dir.clone(), session.header.clone())
	};
	let Some(dir) = dir else {
		return;
	};
	if let Err(err) = sessions::append_record(&dir, &header, &SessionRecord::Job(job.clone())).await {
		tracing::warn!(error = %err, job = %job.id, "could not record a background job");
	}
}

/// Writes all jobs to the chat's file again, after its end was cut off.
pub(super) async fn keep_all(rt: &SessionRuntime) {
	for job in rt.jobs.matching(|_| true) {
		keep(rt, &job).await;
	}
}

/// The same for a chat taken back to an earlier message: what its jobs came to
/// belongs to the part that is gone.
pub(super) async fn keep_all_as_told(rt: &SessionRuntime) {
	let ids: Vec<String> = rt.jobs.matching(|_| true).into_iter().map(|job| job.id).collect();
	rt.jobs.report(&ids);
	keep_all(rt).await;
}

/// Hears of the jobs that Rook itself runs for a chat.
pub(super) fn listener(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, session_id: &str) -> JobSink {
	let (state, session_id) = (state.clone(), session_id.to_owned());
	// Weak: the chat's registry holds this, and the chat holds the registry.
	let rt = Arc::downgrade(rt);
	Arc::new(move |news| {
		let Some(rt) = rt.upgrade() else {
			return;
		};
		// Now, so that a turn that ends next already sees the job.
		let Some(change) = note(&rt, news) else {
			return;
		};
		let (state, session_id) = (state.clone(), session_id.clone());
		tokio::spawn(async move {
			state.awake.follow(&session_id, &change.job);
			keep(&rt, &change.job).await;
			if change.job.is_owed() {
				deliver(&state, &rt, &session_id, &change.job, &change.tail).await;
			}
		});
	})
}

struct Change {
	job: Job,
	tail: String,
}

/// Takes `news` into the ledger. `None` when it held nothing new.
fn note(rt: &SessionRuntime, news: JobNews) -> Option<Change> {
	let (job, tail) = match news {
		JobNews::Started(job) => (rt.jobs.add(job.clone()).then_some(job)?, String::new()),
		JobNews::Writes { id, path } => (rt.jobs.set_output(&id, &path)?, String::new()),
		JobNews::Ended {
			id,
			status,
			exit_code,
			tail,
		} => (rt.jobs.settle(&id, status, exit_code)?, tail),
	};
	Some(Change { job, tail })
}

/// Takes in what Claude Code said of its jobs, and shows it in the panel. It
/// tells its model of their end itself.
pub(super) async fn take_in(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	news: Vec<JobNews>,
) {
	for news in news {
		if let Some(change) = note(rt, news) {
			show(state, rt, sink, &change.job).await;
		}
	}
}

async fn show(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink, job: &Job) {
	state.awake.follow(sink.session_id(), job);
	keep(rt, job).await;
	sink.send(match job.status {
		JobStatus::Running => CoderEvent::BackgroundProcessStarted {
			tool_call_id: job.tool_call_id.clone(),
			id: job.id.clone(),
		},
		status => CoderEvent::BackgroundProcessExited {
			tool_call_id: job.tool_call_id.clone(),
			id: job.id.clone(),
			killed: status == JobStatus::Cancelled,
			lost: status == JobStatus::Lost,
			exit_code: job.exit_code,
		},
	});
}

/// Ends `jobs` the same way, where nobody will report on them.
pub(super) async fn settle_all(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	jobs: &[Job],
	status: JobStatus,
) {
	for job in jobs {
		if let Some(job) = rt.jobs.settle(&job.id, status, None) {
			show(state, rt, sink, &job).await;
		}
	}
}

/// Records that the agent was told how these jobs ended.
pub(super) async fn told(rt: &SessionRuntime, ids: &[String]) {
	for job in rt.jobs.report(ids) {
		keep(rt, &job).await;
	}
}

/// Records it for the jobs of Claude Code, which tells its model by itself. Not
/// for the lost ones, nor for those in `untold`, whose end it has yet to take up.
pub(super) async fn claude_was_told(rt: &SessionRuntime, untold: &HashSet<String>) {
	let ended = rt
		.jobs
		.matching(|job| job.runner == JobRunner::Claude && job.is_owed() && job.status != JobStatus::Lost);
	let ids: Vec<String> = ended
		.into_iter()
		.map(|job| job.id)
		.filter(|id| !untold.contains(id))
		.collect();
	told(rt, &ids).await;
}

/// Tells the chat how `job` ended, once. A job it could not be told of stays
/// owed, and it is told after the next start.
async fn deliver(state: &Arc<CoderState>, rt: &SessionRuntime, session_id: &str, job: &Job, tail: &str) {
	if is_closing(rt) || !rt.jobs.begin_telling(&job.id) {
		return;
	}
	let origin = MessageOrigin::Job(job.id.clone());
	if !send_and_go_on(state, session_id, result_message(job, tail), origin).await {
		rt.jobs.failed_telling(&job.id);
	}
}

/// Tells a chat what it waited for, so that it goes on.
pub(super) async fn wake(state: &Arc<CoderState>, session_id: &str, text: String) {
	send_and_go_on(state, session_id, text, MessageOrigin::Rook).await;
}

/// Gives `text` to the running turn, or starts one with it. Where that fails the
/// chat says so: left silent, it would look finished. True when it went out.
pub(super) async fn send_and_go_on(
	state: &Arc<CoderState>,
	session_id: &str,
	text: String,
	origin: MessageOrigin,
) -> bool {
	let handle = CoderHandle { state: state.clone() };
	let sent = handle.send_to_inner(session_id, text.clone(), Vec::new(), origin).await;
	let Err(err) = sent else {
		return true;
	};
	let Some((rt, folder)) = state.runtime_for_session(session_id).await else {
		tracing::warn!(session_id, "there was news for a chat that is closed");
		return false;
	};
	let message = format!(
		"This chat could not go on by itself: {err}\nIt was to hear:\n{}\nSend a message to go on.",
		truncate_for_notice(&text, 400)
	);
	persist_error_record(&rt, &message).await;
	let sink = FolderEventSink::new(state.events.clone(), folder.to_string(), session_id.to_owned());
	sink.send(CoderEvent::Error { message });
	false
}

/// Delivers every end the agent has not heard of.
pub(super) async fn deliver_owed(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, session_id: &str) {
	for job in rt.jobs.matching(|job| job.is_owed() && !is_anothers(job)) {
		deliver_with_output(state, rt, session_id, &job).await;
	}
}

/// Tells a turn that starts what an earlier attempt could not. Claude Code tells
/// its model of its jobs itself, unless they were lost.
pub(super) async fn deliver_missed(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, session_id: &str) {
	let is_ours = |job: &Job| job.runner == JobRunner::Rook || job.status == JobStatus::Lost;
	for job in rt.jobs.matching(|job| job.is_owed() && is_ours(job)) {
		deliver_with_output(state, rt, session_id, &job).await;
	}
}

async fn deliver_with_output(state: &Arc<CoderState>, rt: &SessionRuntime, session_id: &str, job: &Job) {
	let path = job.output_file.clone().unwrap_or_default();
	let tail = read_tail(Utf8Path::new(&path).as_std_path(), BG_DEFAULT_TAIL_BYTES);
	deliver(state, rt, session_id, job, &tail).await;
}

/// Whether another Rook that still runs has the job, and will report on it.
fn is_anothers(job: &Job) -> bool {
	job.owner != this_rook() && is_alive(&job.owner)
}

/// The jobs of a chat just read from disk that ran when Rook last ended.
pub(super) fn unwatched(rt: &SessionRuntime) -> Vec<Job> {
	rt.jobs
		.matching(|job| job.status == JobStatus::Running && !is_anothers(job))
}

/// Sorts out the jobs of a chat read from disk. No command is run again: a job
/// that nobody watches any more is lost, and the agent looks into it once.
pub(super) async fn recover(
	state: Arc<CoderState>,
	rt: Arc<SessionRuntime>,
	sink: FolderEventSink,
	unwatched: Vec<Job>,
) {
	settle_all(&state, &rt, &sink, &unwatched, JobStatus::Lost).await;
	// The user put an archived chat away.
	if rt.session.lock().await.header.archived {
		return;
	}
	deliver_owed(&state, &rt, sink.session_id()).await;
}

/// Whether something ended that the chat has to go on with.
async fn has_follow_up(rt: &SessionRuntime) -> bool {
	rt.claude.goes_on() || rt.session.lock().await.pending_steers.iter().any(|steer| steer.wakes)
}

/// Starts the follow-up turn of an idle chat. A running turn sees to it when it
/// ends, so whichever comes last starts it, and only one does.
pub(super) async fn go_on(state: Arc<CoderState>, session_id: String) {
	let Some((rt, folder)) = state.runtime_for_session(&session_id).await else {
		return;
	};
	let cancel = CancellationToken::new();
	{
		let mut turn = rt.turn.lock().await;
		if turn.cancel.is_some() || is_closing(&rt) || !has_follow_up(&rt).await {
			return;
		}
		turn.cancel = Some(cancel.clone());
	}
	let sink = FolderEventSink::new(state.events.clone(), folder.to_string(), session_id);
	spawn_turn_loop(state, rt, sink, folder, cancel, false, None);
}

/// Stops a chat's jobs for good, because the user or its coordinator is done
/// with them.
pub(super) async fn cancel_all(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink) {
	let running = rt.jobs.matching(|job| job.status == JobStatus::Running);
	settle_all(state, rt, sink, &running, JobStatus::Cancelled).await;
	rt.claude.shut_down().await;
	rt.background.cleanup(false).await;
}

/// Stops them because Rook closes. The agent hears of it after the next start.
pub(super) async fn leave_all(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink) {
	rt.is_closing.store(true, std::sync::atomic::Ordering::Relaxed);
	let running = rt.jobs.matching(|job| job.status == JobStatus::Running);
	settle_all(state, rt, sink, &running, JobStatus::Lost).await;
	rt.claude.shut_down().await;
	rt.background.cleanup(true).await;
}

/// Stops them with the chat they belong to, which keeps no record any more.
pub(super) async fn drop_all(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, session_id: &str) {
	for job in rt.jobs.matching(|job| job.status == JobStatus::Running) {
		if let Some(job) = rt.jobs.settle(&job.id, JobStatus::Cancelled, None) {
			state.awake.follow(session_id, &job);
		}
	}
	rt.claude.shut_down().await;
	rt.background.cleanup(false).await;
}

/// Stops a job that Claude Code runs, on the user's word.
pub(super) async fn stop_claudes(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink, job: &Job) {
	// Claude Code says so when it has. Without one, nothing runs any more.
	if !rt.claude.stop_job(&job.id) {
		settle_all(state, rt, sink, std::slice::from_ref(job), JobStatus::Cancelled).await;
	}
}

/// A job of Claude Code, in the shape of `BackgroundProcessRegistry::read`.
pub(super) fn view(job: &Job, tail_bytes: usize) -> Value {
	let path = job.output_file.clone().unwrap_or_default();
	json!({
		"id": job.id,
		"running": !job.status.is_final(),
		"exit_code": job.exit_code,
		"tail": read_tail(Utf8Path::new(&path).as_std_path(), tail_bytes),
		"cmd": job.command,
		"target": "host",
	})
}

/// What a chat waits for, for a notice. `None` when it waits for nothing.
pub(super) fn waiting_line(waited_for: &[Job]) -> Option<String> {
	if waited_for.is_empty() {
		return None;
	}
	let commands: Vec<String> = waited_for
		.iter()
		.map(|job| format!("`{}`", truncate_for_notice(job.command.trim(), 160)))
		.collect();
	Some(format!(
		"{} background job(s) still running: {}",
		commands.len(),
		commands.join(", ")
	))
}

pub(super) fn is_closing(rt: &SessionRuntime) -> bool {
	rt.is_closing.load(std::sync::atomic::Ordering::Relaxed)
}
