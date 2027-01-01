//! A running `claude`, which outlives its turn while it has background jobs:
//! only it sees them end and tells its model ([ADR 0177](../../../../specs/decisions/0177-workers-resume-after-jobs.md)).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Weak;
use std::time::Duration;

use tokio::io::{AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::{mpsc, oneshot};

use super::*;
use crate::jobs::{Job, JobRunner, JobStatus};
use crate::tools::JobNews;

/// How long a `claude` with nothing left to do gets to end by itself.
const CLOSE_GRACE: Duration = Duration::from_secs(2);
/// How long it gets to stop its jobs and itself when told to.
const STOP_GRACE: Duration = Duration::from_secs(5);
/// How long after a job's end it goes on, at most. It usually takes no time.
const GOES_ON_WITHIN: Duration = Duration::from_secs(10);
/// How long the output of one that ended is read on.
const LAST_WORDS: Duration = Duration::from_secs(1);

pub(super) struct ClaudeProcess {
	child: Child,
	/// Its process id, or 0 once it ended and the id may be another's.
	pid: Arc<AtomicU32>,
	stdin: ChildStdin,
	lines: Lines<BufReader<ChildStdout>>,
	pub(super) stderr: Arc<std::sync::Mutex<String>>,
	/// Claude Code's own session, and the folder it runs in.
	session_id: String,
	cwd: String,
	model: String,
	/// Read while no turn was there to take them.
	held_back: VecDeque<Value>,
	/// The ids of messages it was sent and has not taken up.
	unseen: HashSet<String>,
	/// Whether it says when it works and when it rests. Older ones don't.
	pub(super) tells_state: bool,
	resting: bool,
	/// Its output ended, or it didn't react to being interrupted.
	ended: bool,
	pub(super) is_stuck: bool,
	/// The tool call and the description of each task it started.
	tasks: HashMap<String, (String, String)>,
	/// The tasks in the background, as it last listed them.
	in_background: HashSet<String>,
	/// The commands of tool calls without a result yet.
	commands: HashMap<String, String>,
	/// The tool calls without a result yet.
	calls: HashSet<String>,
	/// Jobs it saw end without having answered to that yet.
	untold: HashSet<String>,
	/// How many of the chat's messages it was given or wrote.
	pub(super) knows: usize,
	/// Jobs the user wants stopped.
	stops: mpsc::UnboundedReceiver<String>,
}

/// What a `claude` is started for.
pub(super) struct Setup {
	pub(super) session_id: String,
	pub(super) cwd: String,
	pub(super) model: String,
}

pub(super) enum Heard {
	Message(Value),
	/// One that came while no turn was there to take it.
	HeldBack(Value),
	StopJob(String),
	/// It ended, or can't be read any more.
	Ended,
}

impl ClaudeProcess {
	pub(super) fn new(mut child: Child, setup: Setup, slot: &ClaudeSlot) -> Result<Self, CoderError> {
		let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
			return Err(CoderError::Internal("claude: no pipe to it".into()));
		};
		let stderr = claude_code::collect_stderr(child.stderr.take());
		let (stop, stops) = mpsc::unbounded_channel();
		let pid = Arc::new(AtomicU32::new(child.id().unwrap_or_default()));
		slot.with(|held| {
			held.pid = pid.clone();
			held.stops = Some(stop);
		});
		Ok(Self {
			child,
			pid,
			stdin,
			lines: tokio::io::AsyncBufReadExt::lines(BufReader::new(stdout)),
			stderr,
			session_id: setup.session_id,
			cwd: setup.cwd,
			model: setup.model,
			held_back: VecDeque::new(),
			unseen: HashSet::new(),
			tells_state: false,
			resting: false,
			ended: false,
			is_stuck: false,
			tasks: HashMap::new(),
			in_background: HashSet::new(),
			commands: HashMap::new(),
			calls: HashSet::new(),
			untold: HashSet::new(),
			knows: 0,
			stops,
		})
	}

	/// Whether it can take the next turn of that session in that folder.
	pub(super) fn fits(&self, setup: &Setup) -> bool {
		self.session_id == setup.session_id && self.cwd == setup.cwd
	}

	/// Whether it did all it was asked, by its own word.
	pub(super) fn is_done(&self) -> bool {
		self.tells_state && self.resting && self.unseen.is_empty() && self.held_back.is_empty()
	}

	/// Whether it rests though a message to it was never taken up. That one is
	/// either about to be, or it was dropped, and must not be waited for.
	pub(super) fn is_silent_about_a_message(&self) -> bool {
		self.tells_state && self.resting && !self.unseen.is_empty()
	}

	/// Whether a message to it was not taken up yet.
	pub(super) fn has_unseen(&self) -> bool {
		!self.unseen.is_empty()
	}

	pub(super) fn runs_a_tool(&self) -> bool {
		!self.calls.is_empty()
	}

	pub(super) fn forget_unseen(&mut self) {
		self.unseen.clear();
	}

	/// When it should have gone on with a job that ended.
	fn overdue_from_now(&self) -> Option<tokio::time::Instant> {
		(!self.untold.is_empty()).then(|| tokio::time::Instant::now() + GOES_ON_WITHIN)
	}

	pub(super) fn untold(&self) -> &HashSet<String> {
		&self.untold
	}

	/// Whether it went on by itself and waits for a turn to take that.
	pub(super) fn goes_on(&self) -> bool {
		!self.held_back.is_empty()
	}

	/// Whether it is of no more use, and its jobs run unwatched.
	pub(super) fn is_gone(&self) -> bool {
		self.ended || self.is_stuck
	}

	/// The next thing to act on. Loses nothing when it is dropped unfinished.
	pub(super) async fn hear(&mut self) -> Heard {
		if let Some(message) = self.held_back.pop_front() {
			return Heard::HeldBack(message);
		}
		self.listen().await
	}

	/// The same, past what is held back.
	async fn listen(&mut self) -> Heard {
		loop {
			let line = tokio::select! {
				biased;
				line = self.lines.next_line() => line,
				Some(id) = self.stops.recv() => return Heard::StopJob(id),
				_ = self.child.wait(), if !self.has_exited() => {
					self.pid.store(0, Ordering::Relaxed);
					continue;
				}
				// Something it started still holds its output open.
				() = tokio::time::sleep(LAST_WORDS), if self.has_exited() => Ok(None),
			};
			let Ok(Some(line)) = line else {
				self.ended = true;
				return Heard::Ended;
			};
			if let Ok(message) = serde_json::from_str(&line) {
				return Heard::Message(message);
			}
		}
	}

	fn has_exited(&self) -> bool {
		self.pid.load(Ordering::Relaxed) == 0
	}

	pub(super) async fn write(&mut self, value: &Value) -> Result<(), CoderError> {
		let line = format!("{value}\n");
		let written = async {
			self.stdin.write_all(line.as_bytes()).await?;
			self.stdin.flush().await
		};
		written
			.await
			.map_err(|err: std::io::Error| CoderError::Internal(format!("claude: writing to it failed: {err}")))
	}

	/// Sends a user message, and expects to hear that it was taken up.
	pub(super) async fn say(&mut self, mut message: Value) -> Result<(), CoderError> {
		let id = uuid::Uuid::new_v4().to_string();
		message["uuid"] = json!(id);
		self.unseen.insert(id);
		self.resting = false;
		self.write(&message).await
	}

	pub(super) async fn ask(&mut self, request: Value) -> Result<(), CoderError> {
		let request_id = format!("rook-{}", uuid::Uuid::new_v4());
		self
			.write(&json!({ "type": "control_request", "request_id": request_id, "request": request }))
			.await
	}

	/// Stops the answer it is at, and what was queued behind it. Its jobs go on.
	pub(super) async fn interrupt(&mut self) -> Result<(), CoderError> {
		self.unseen.clear();
		self.ask(json!({ "subtype": "interrupt", "cancel_queued": true })).await
	}

	pub(super) async fn stop_job(&mut self, id: &str) -> Result<(), CoderError> {
		self.ask(json!({ "subtype": "stop_task", "task_id": id })).await
	}

	/// Goes on with another model, when the user picked one meanwhile.
	pub(super) async fn use_model(&mut self, model: &str) -> Result<(), CoderError> {
		if self.model == model {
			return Ok(());
		}
		self.model = model.to_owned();
		self.ask(json!({ "subtype": "set_model", "model": model })).await
	}

	/// Follows what it says of its state and its jobs.
	pub(super) fn note(&mut self, message: &Value) -> Vec<JobNews> {
		let kind = message.get("type").and_then(Value::as_str).unwrap_or_default();
		let subtype = message.get("subtype").and_then(Value::as_str).unwrap_or_default();
		match (kind, subtype) {
			("system", "session_state_changed") => {
				self.tells_state = true;
				self.resting = message["state"] == "idle";
				if !self.resting {
					self.untold.clear();
				}
				Vec::new()
			}
			("system", "task_started") => {
				let (Some(id), Some(call)) = (message["task_id"].as_str(), message["tool_use_id"].as_str()) else {
					return Vec::new();
				};
				let description = message["description"].as_str().unwrap_or_default();
				self
					.tasks
					.insert(id.to_owned(), (call.to_owned(), description.to_owned()));
				self.started(id).into_iter().collect()
			}
			("system", "background_tasks_changed") => self.listed(&message["tasks"]),
			("system", "task_notification") => {
				let news = ended(message);
				if let Some(JobNews::Ended { id, status, .. }) = &news {
					// A command in the foreground ends like this too.
					if *status != JobStatus::Cancelled && self.in_background.contains(id) {
						self.untold.insert(id.clone());
					}
				}
				news.into_iter().collect()
			}
			("assistant", _) => {
				self.untold.clear();
				self.note_calls(&message["message"]["content"]);
				Vec::new()
			}
			// Calls that were cut off get no result of their own.
			("result", _) => {
				self.calls.clear();
				Vec::new()
			}
			("user", _) => {
				if message["isReplay"] == true {
					self.unseen.remove(message["uuid"].as_str().unwrap_or_default());
					// An answer follows, also when it had just come to rest.
					self.resting = false;
				}
				self.note_results(&message["message"]["content"])
			}
			_ => Vec::new(),
		}
	}

	/// The list has every job that runs now, so one that left it has ended.
	fn listed(&mut self, tasks: &Value) -> Vec<JobNews> {
		let ids = tasks.as_array().into_iter().flatten();
		let now: HashSet<String> = ids
			.filter_map(|task| task["task_id"].as_str().map(str::to_owned))
			.collect();
		let gone = self.in_background.difference(&now).map(|id| JobNews::Ended {
			id: id.clone(),
			status: JobStatus::Lost,
			exit_code: None,
			tail: String::new(),
		});
		// How it ended was told before, and counts; this is for one that wasn't.
		let mut news: Vec<JobNews> = gone.collect();
		let new: Vec<String> = now.difference(&self.in_background).cloned().collect();
		self.in_background = now;
		news.extend(new.iter().filter_map(|id| self.started(id)));
		news
	}

	/// A job, once it is known both by its tool call and as a background one.
	fn started(&self, id: &str) -> Option<JobNews> {
		if !self.in_background.contains(id) {
			return None;
		}
		let (call, description) = self.tasks.get(id)?;
		Some(JobNews::Started(Job {
			id: id.to_owned(),
			tool_call_id: call.clone(),
			command: self.commands.get(call).unwrap_or(description).clone(),
			runner: JobRunner::Claude,
			status: JobStatus::Running,
			exit_code: None,
			output_file: None,
			wakes: true,
			reported: false,
			owner: crate::jobs::this_rook(),
			started_at_ms: current_time_ms(),
		}))
	}

	fn note_calls(&mut self, blocks: &Value) {
		let blocks = blocks.as_array().into_iter().flatten();
		for block in blocks.filter(|block| block["type"] == "tool_use") {
			let Some(id) = block["id"].as_str() else {
				continue;
			};
			self.calls.insert(id.to_owned());
			if let Some(command) = block["input"]["command"].as_str() {
				self.commands.insert(id.to_owned(), command.to_owned());
			}
		}
	}

	/// The result of the call that started a job names its output file.
	fn note_results(&mut self, blocks: &Value) -> Vec<JobNews> {
		let mut news = Vec::new();
		for block in blocks.as_array().into_iter().flatten() {
			let Some(call) = block["tool_use_id"].as_str() else {
				continue;
			};
			self.commands.remove(call);
			self.calls.remove(call);
			let task = self.tasks.iter().find(|(_, (started_by, _))| started_by == call);
			let text = claude_code::tool_result_text(block.get("content"));
			if let (Some((id, _)), Some(path)) = (task, output_path(&text)) {
				news.push(JobNews::Writes {
					id: id.clone(),
					path: path.to_owned(),
				});
			}
		}
		news
	}

	/// Whether `message` belongs to an answer, and so needs a turn to take it.
	fn needs_turn(message: &Value) -> bool {
		match message.get("type").and_then(Value::as_str) {
			Some("control_request" | "assistant" | "stream_event") => true,
			Some("system") => message["subtype"] == "session_state_changed" && message["state"] == "running",
			_ => false,
		}
	}

	/// Lets it end by itself, now that it has nothing left to do.
	pub(super) async fn close(mut self, slot: &ClaudeSlot) {
		drop(self.stdin);
		if tokio::time::timeout(CLOSE_GRACE, self.child.wait()).await.is_err() {
			end(&mut self.child).await;
		}
		slot.with(Held::forget_process);
	}

	/// Stops it, and through it the jobs it runs.
	pub(super) async fn stop(mut self, slot: &ClaudeSlot) {
		end(&mut self.child).await;
		slot.with(Held::forget_process);
	}
}

/// Ends `claude` in the way it cleans up after: killed outright, it would
/// leave its jobs running with nobody to watch them.
async fn end(child: &mut Child) {
	if let Some(pid) = child.id() {
		ask_to_end(pid);
	}
	if tokio::time::timeout(STOP_GRACE, child.wait()).await.is_err() {
		let _ = child.kill().await;
	}
}

#[cfg(unix)]
fn ask_to_end(pid: u32) {
	let Ok(pid) = libc::pid_t::try_from(pid) else {
		return;
	};
	// SAFETY: `kill` takes no memory; the id is of a child not yet waited for.
	unsafe {
		libc::kill(pid, libc::SIGTERM);
	}
}

#[cfg(not(unix))]
fn ask_to_end(_pid: u32) {}

/// The end of a job, as Claude Code puts it.
fn ended(message: &Value) -> Option<JobNews> {
	let id = message["task_id"].as_str()?.to_owned();
	let summary = message["summary"].as_str().unwrap_or_default();
	let exit_code = exit_code_in(summary);
	let status = match message["status"].as_str()? {
		"completed" => JobStatus::Done,
		"stopped" | "killed" => JobStatus::Cancelled,
		_ if summary.contains("timed out") || exit_code == Some(124) => JobStatus::TimedOut,
		_ => JobStatus::Failed,
	};
	Some(JobNews::Ended {
		id,
		status,
		exit_code,
		tail: String::new(),
	})
}

/// The number in "failed with exit code 3" and "completed (exit code 0)".
fn exit_code_in(summary: &str) -> Option<i32> {
	let (_, after) = summary.rsplit_once("exit code ")?;
	let digits = after.find(|c: char| !c.is_ascii_digit()).unwrap_or(after.len());
	after[..digits].parse().ok()
}

fn output_path(result: &str) -> Option<&str> {
	let (_, after) = result.split_once("Output is being written to: ")?;
	let end = after.find(".output")? + ".output".len();
	Some(&after[..end])
}

/// Where a chat keeps its `claude` between turns.
#[derive(Default)]
pub(super) struct ClaudeSlot {
	held: std::sync::Mutex<Held>,
	/// Ends the watcher when the chat itself goes.
	gone: CancellationToken,
}

#[derive(Default)]
struct Held {
	/// Asks the watcher for the process.
	recall: Option<oneshot::Sender<oneshot::Sender<ClaudeProcess>>>,
	stops: Option<mpsc::UnboundedSender<String>>,
	/// 0 without a process.
	pid: Arc<AtomicU32>,
	/// Claude goes on by itself, and no turn has taken it up yet.
	goes_on: bool,
}

impl Held {
	fn forget_process(&mut self) {
		self.stops = None;
		self.pid.store(0, Ordering::Relaxed);
	}
}

impl Drop for ClaudeSlot {
	fn drop(&mut self) {
		self.gone.cancel();
	}
}

impl ClaudeSlot {
	fn with<T>(&self, act: impl FnOnce(&mut Held) -> T) -> T {
		act(&mut self.held.lock().unwrap_or_else(|err| err.into_inner()))
	}

	pub(super) fn goes_on(&self) -> bool {
		self.with(|held| held.goes_on)
	}

	/// A turn is there for what Claude goes on with.
	pub(super) fn take_up(&self) {
		self.with(|held| held.goes_on = false);
	}

	/// Takes the process back from its watcher, for a turn.
	pub(super) async fn recall(&self) -> Option<ClaudeProcess> {
		let recall = self.with(|held| held.recall.take())?;
		let (reply, process) = oneshot::channel();
		recall.send(reply).ok()?;
		let process = process.await.ok();
		// Whatever it went on with goes to this turn.
		self.take_up();
		process
	}

	/// Asks for a job to be stopped. False when no process is there to do it.
	pub(super) fn stop_job(&self, id: &str) -> bool {
		self.with(|held| {
			held
				.stops
				.as_ref()
				.is_some_and(|stops| stops.send(id.to_owned()).is_ok())
		})
	}

	#[cfg(test)]
	pub(super) fn pid_for_test(&self) -> Option<libc::pid_t> {
		self.with(|held| held.pid.load(Ordering::Relaxed)).try_into().ok()
	}

	/// Ends the process, also under a running turn, which then sees it end.
	pub(super) async fn shut_down(&self) {
		if let Some(process) = self.recall().await {
			return process.stop(self).await;
		}
		// Read last: the turn may have seen it end meanwhile.
		let pid = self.with(|held| held.pid.load(Ordering::Relaxed));
		if pid != 0 {
			ask_to_end(pid);
		}
	}
}

/// Keeps `process` for its jobs, now that its turn is over.
pub(super) fn park(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink, process: ClaudeProcess) {
	let (recall, recalled) = oneshot::channel();
	rt.claude.with(|held| held.recall = Some(recall));
	let watcher = Watcher {
		state: state.clone(),
		rt: Arc::downgrade(rt),
		gone: rt.claude.gone.clone(),
		sink: sink.clone(),
	};
	tokio::spawn(watcher.watch(process, recalled));
}

/// Listens to a `claude` between two turns.
struct Watcher {
	state: Arc<CoderState>,
	/// Weak, so that a deleted chat takes its process along.
	rt: Weak<SessionRuntime>,
	gone: CancellationToken,
	sink: FolderEventSink,
}

impl Watcher {
	async fn watch(self, mut process: ClaudeProcess, mut recalled: oneshot::Receiver<oneshot::Sender<ClaudeProcess>>) {
		// Claude goes on with a job that ended. If it doesn't, it is told.
		let mut overdue = process.overdue_from_now();
		loop {
			let heard = tokio::select! {
				biased;
				turn = &mut recalled => return self.hand_over(process, turn.ok()).await,
				() = self.gone.cancelled() => return end(&mut process.child).await,
				// Also while a turn is awaited: that one may fail to come.
				heard = process.listen() => Some(heard),
				() = claude_code::at(overdue) => None,
			};
			let Some(rt) = self.rt.upgrade() else {
				return end(&mut process.child).await;
			};
			let message = match heard {
				Some(Heard::Message(message) | Heard::HeldBack(message)) => message,
				Some(Heard::StopJob(id)) => {
					// One that can't be written to is about to be heard ending.
					let _ = process.stop_job(&id).await;
					continue;
				}
				Some(Heard::Ended) => return self.lost(&rt, process).await,
				None => {
					overdue = None;
					process.untold.clear();
					jobs::deliver_owed(&self.state, &rt, self.sink.session_id()).await;
					continue;
				}
			};
			jobs::take_in(&self.state, &rt, &self.sink, process.note(&message)).await;
			overdue = overdue
				.or(process.overdue_from_now())
				.filter(|_| !process.untold.is_empty());
			if process.goes_on() {
				process.held_back.push_back(message);
				continue;
			}
			if ClaudeProcess::needs_turn(&message) {
				if !self.still_claudes(&rt, &process).await {
					return self.tell_ourselves(&rt, process).await;
				}
				process.held_back.push_back(message);
				rt.claude.with(|held| held.goes_on = true);
				jobs::go_on(self.state.clone(), self.sink.session_id().to_owned()).await;
				continue;
			}
			// The last job was stopped, which starts no answer.
			let rests = message["state"] == "idle" && process.is_done() && process.untold.is_empty();
			if rests && rt.jobs.running(JobRunner::Claude).is_empty() {
				return process.close(&rt.claude).await;
			}
		}
	}

	async fn hand_over(&self, process: ClaudeProcess, turn: Option<oneshot::Sender<ClaudeProcess>>) {
		let refused = match turn {
			Some(turn) => turn.send(process).err(),
			None => Some(process),
		};
		if let Some(mut process) = refused {
			end(&mut process.child).await;
		}
	}

	/// Whether the chat still runs in this Claude Code session.
	async fn still_claudes(&self, rt: &SessionRuntime, process: &ClaudeProcess) -> bool {
		let session = rt.session.lock().await;
		let pinned = session.header.claude_code.as_ref();
		pinned.is_some_and(|claude| claude.session_id == process.session_id)
	}

	/// The chat went on with another model, so that one is told instead.
	async fn tell_ourselves(&self, rt: &Arc<SessionRuntime>, process: ClaudeProcess) {
		let cut_short = rt.jobs.running(JobRunner::Claude);
		jobs::settle_all(&self.state, rt, &self.sink, &cut_short, JobStatus::Lost).await;
		process.stop(&rt.claude).await;
		jobs::deliver_owed(&self.state, rt, self.sink.session_id()).await;
	}

	/// It ended with jobs still running, and nobody else saw how they went.
	async fn lost(&self, rt: &Arc<SessionRuntime>, process: ClaudeProcess) {
		process.stop(&rt.claude).await;
		let unwatched = rt.jobs.running(JobRunner::Claude);
		jobs::settle_all(&self.state, rt, &self.sink, &unwatched, JobStatus::Lost).await;
		jobs::deliver_owed(&self.state, rt, self.sink.session_id()).await;
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_jobs_end_is_read_from_claudes_words() {
		let end = |status: &str, summary: &str| {
			let message = json!({ "task_id": "b1", "status": status, "summary": summary });
			match ended(&message) {
				Some(JobNews::Ended { status, exit_code, .. }) => (status, exit_code),
				_ => panic!("no end"),
			}
		};
		assert_eq!(
			end("completed", "Background command \"x\" completed (exit code 0)"),
			(JobStatus::Done, Some(0))
		);
		assert_eq!(
			end("failed", "Background command \"exit code 7\" failed with exit code 3"),
			(JobStatus::Failed, Some(3))
		);
		assert_eq!(end("failed", "failed with exit code 124").0, JobStatus::TimedOut);
		assert_eq!(end("failed", "Background command timed out").0, JobStatus::TimedOut);
		assert_eq!(end("stopped", "was stopped"), (JobStatus::Cancelled, None));
		assert_eq!(end("killed", "").0, JobStatus::Cancelled);
	}

	#[test]
	fn the_output_file_is_read_from_the_result() {
		let result = "Command running in background with ID: b1. Output is being written to: /tmp/a b/tasks/b1.output. You will be notified when it completes.";
		assert_eq!(output_path(result), Some("/tmp/a b/tasks/b1.output"));
		assert_eq!(output_path("done"), None);
	}
}
