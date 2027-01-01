//! A chat goes on when its background jobs end (ADR 0177). `claude` is a stand-in
//! that says what the test tells it to, so the order of events is the test's.

use std::io::Write;

use super::claude_code::tests::{claude_workspace, wait_for};
use super::*;
use crate::jobs::tests::job;
use crate::jobs::{Job, JobStatus};

/// Copies what the test writes into `say` to its output, and its input to
/// `stdin.log`.
const PUPPET: &str = r#"#!/bin/sh
here="$(dirname "$0")"
echo run >> "$here/runs.log"
echo "$*" | tr '\n' ' ' >> "$here/args.log"; echo >> "$here/args.log"
echo "$CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS" >> "$here/env.log"
rm -f "$here/say"; mkfifo "$here/say"
exec 3<>"$here/say"
cat <&3 &
speaker=$!
trap 'echo ended >> "$here/ends.log"; kill $speaker; exit 143' TERM
while read -r line; do printf '%s\n' "$line" >> "$here/stdin.log"; done
echo closed >> "$here/ends.log"
kill $speaker
"#;

pub(super) struct Stage {
	pub coder: CoderHandle,
	home: Utf8PathBuf,
	pub session_id: String,
	pub events: broadcast::Receiver<CoderEventEnvelope>,
	_dirs: Vec<tempfile::TempDir>,
}

impl Stage {
	/// A chat whose `claude` took up its first message and is at work.
	pub async fn with_a_running_turn() -> Stage {
		let stage = Stage::new().await;
		stage.start_turn().await;
		stage
	}

	pub async fn start_turn(&self) {
		self.coder.send("run the tests".into(), Vec::new()).await.unwrap();
		self.take_up("run the tests").await;
		self.say(&[state_of("running"), json!({ "type": "system", "subtype": "init" })]);
	}

	/// The same after it started the job `b1` and ended its turn.
	async fn waiting_for_a_job() -> Stage {
		let mut stage = Stage::with_a_running_turn().await;
		stage.say(&starts("b1"));
		stage.say(&answers("They run."));
		stage.turn_ends().await;
		stage
	}

	pub async fn new() -> Stage {
		let (coder, home, dirs, session) = claude_workspace(PUPPET).await;
		Stage {
			events: coder.subscribe(),
			coder,
			home,
			session_id: session.id,
			_dirs: dirs,
		}
	}

	/// A second Rook on the same files, with no chat loaded.
	pub async fn another_rook(&self) -> CoderHandle {
		let folder = moon_gate::canonical(self._dirs[0].path()).unwrap();
		let data = self.home.parent().unwrap();
		let registry = Arc::new(WorkspaceRegistry::new("test-workspace".into()));
		registry
			.add_folder(Utf8PathBuf::from_path_buf(folder).unwrap())
			.await
			.unwrap();
		let models = self.coder.state.models.read().await.clone();
		CoderHandle::new(
			registry,
			data.join("workspaces"),
			data.join("coder-sessions"),
			data.join("folder-summaries"),
			models,
			Arc::new(moon_terminal::TerminalRegistry::default()),
		)
		.unwrap()
	}

	/// Closes Rook and starts it again.
	pub async fn restart(&mut self) {
		self.coder.kill_all_background_processes().await;
		self.is_idle().await;
		let coder = self.another_rook().await;
		self.events = coder.subscribe();
		self.coder = coder;
	}

	pub fn read(&self, name: &str) -> String {
		std::fs::read_to_string(self.home.join(name)).unwrap_or_default()
	}

	/// Claude's words, all at once.
	pub fn say(&self, messages: &[Value]) {
		let lines: String = messages.iter().map(|message| format!("{message}\n")).collect();
		let mut pipe = std::fs::OpenOptions::new()
			.write(true)
			.open(self.home.join("say"))
			.unwrap();
		pipe.write_all(lines.as_bytes()).unwrap();
	}

	/// Waits until `claude` was sent a line with `text` in it.
	pub async fn hears(&self, text: &str) -> Value {
		for _ in 0..200 {
			let log = self.read("stdin.log");
			if let Some(line) = log.lines().rev().find(|line| line.contains(text)) {
				return serde_json::from_str(line).unwrap();
			}
			tokio::time::sleep(std::time::Duration::from_millis(50)).await;
		}
		panic!("claude never heard {text:?}: {}", self.read("stdin.log"));
	}

	/// Has it say that it took up the message with `text` in it.
	pub async fn take_up(&self, text: &str) {
		let mut message = self.hears(text).await;
		message["isReplay"] = json!(true);
		self.say(&[message]);
	}

	pub async fn turn_ends(&mut self) -> Vec<CoderEvent> {
		let seen = wait_for(&mut self.events, |event| {
			matches!(
				event,
				CoderEvent::TurnComplete | CoderEvent::Error { .. } | CoderEvent::Aborted
			)
		})
		.await;
		self.is_idle().await;
		seen
	}

	async fn is_idle(&self) {
		let rt = self.rt().await;
		for _ in 0..200 {
			if rt.turn.lock().await.cancel.is_none() {
				return;
			}
			tokio::time::sleep(std::time::Duration::from_millis(10)).await;
		}
		panic!("the turn never ended");
	}

	pub async fn rt(&self) -> Arc<SessionRuntime> {
		self
			.coder
			.state
			.runtime_for_session(&self.session_id)
			.await
			.expect("mounted")
			.0
	}

	async fn job(&self, id: &str) -> Job {
		self.rt().await.jobs.get(id).expect("known job")
	}

	/// The jobs as the chat's file has them.
	async fn kept_jobs(&self) -> Vec<Job> {
		let (dir, id) = {
			let rt = self.rt().await;
			let session = rt.session.lock().await;
			(session.session_dir.clone().unwrap(), session.header.id.clone())
		};
		let mut jobs = Vec::new();
		for record in sessions::load(&dir, &id).await.unwrap().records {
			if let SessionRecord::Job(job) = record {
				crate::jobs::fold_into(&mut jobs, job);
			}
		}
		jobs
	}

	/// Fails when a turn starts though nothing asked for one.
	async fn stays_quiet(&mut self) {
		tokio::time::sleep(std::time::Duration::from_millis(300)).await;
		self.is_idle().await;
		while let Ok(envelope) = self.events.try_recv() {
			assert!(
				!matches!(
					envelope.event,
					CoderEvent::TurnComplete | CoderEvent::Error { .. } | CoderEvent::AssistantMessageStart { .. }
				),
				"{:?}",
				envelope.event
			);
		}
	}
}

pub(super) fn state_of(state: &str) -> Value {
	json!({ "type": "system", "subtype": "session_state_changed", "state": state })
}

fn background(ids: &[&str]) -> Value {
	let tasks: Vec<Value> = ids.iter().map(|id| json!({ "task_id": id })).collect();
	json!({ "type": "system", "subtype": "background_tasks_changed", "tasks": tasks })
}

/// The messages with which a background command starts.
pub(super) fn starts(id: &str) -> Vec<Value> {
	let call = format!("call-{id}");
	vec![
		json!({ "type": "assistant", "message": { "id": format!("m-{id}"), "content": [{
			"type": "tool_use", "id": call, "name": "Bash",
			"input": { "command": format!("make {id}"), "run_in_background": true },
		}] } }),
		background(&[id]),
		json!({ "type": "system", "subtype": "task_started", "task_id": id, "tool_use_id": call, "description": "make" }),
		json!({ "type": "user", "message": { "content": [{
			"type": "tool_result", "tool_use_id": call,
			"content": format!("Command running in background with ID: {id}. Output is being written to: /tmp/{id}.output. You will be notified."),
		}] } }),
	]
}

/// An answer, and the end of its turn.
pub(super) fn answers(text: &str) -> Vec<Value> {
	let id = format!("m-{text}");
	vec![
		json!({ "type": "assistant", "message": { "id": id, "content": [{ "type": "text", "text": text }] } }),
		json!({ "type": "result", "subtype": "success", "is_error": false, "result": text }),
		state_of("idle"),
	]
}

fn ends(id: &str, status: &str, summary: &str) -> Value {
	json!({ "type": "system", "subtype": "task_notification", "task_id": id, "status": status, "summary": summary })
}

/// What Claude says when its only job is done and it goes on by itself.
pub(super) fn goes_on_after(id: &str, status: &str, summary: &str, text: &str) -> Vec<Value> {
	let mut messages = vec![ends(id, status, summary), background(&[]), state_of("running")];
	messages.extend(answers(text));
	messages
}

fn said(events: &[CoderEvent]) -> Vec<String> {
	let ends = events.iter().filter_map(|event| match event {
		CoderEvent::AssistantMessageEnd { text, .. } => Some(text.clone()),
		_ => None,
	});
	ends.collect()
}

#[tokio::test]
async fn a_job_that_ends_while_the_chat_is_idle_starts_the_follow_up_turn() {
	let mut stage = Stage::waiting_for_a_job().await;
	let waiting = stage.job("b1").await;
	assert_eq!(
		(waiting.status, waiting.command.as_str()),
		(JobStatus::Running, "make b1")
	);
	assert_eq!(waiting.output_file.as_deref(), Some("/tmp/b1.output"));
	assert_eq!(stage.coder.state.awake.holds(), 1, "the PC stays on");

	stage.say(&goes_on_after(
		"b1",
		"completed",
		"completed (exit code 0)",
		"All green.",
	));
	let seen = stage.turn_ends().await;
	assert!(matches!(seen.last(), Some(CoderEvent::TurnComplete)), "{seen:?}");
	assert_eq!(said(&seen), ["All green."]);
	let done = stage.job("b1").await;
	assert_eq!(
		(done.status, done.exit_code, done.reported),
		(JobStatus::Done, Some(0), true)
	);
	assert_eq!(stage.kept_jobs().await, [done]);
	assert_eq!(
		stage.read("runs.log").lines().count(),
		1,
		"the same claude all the time"
	);
	assert_eq!(stage.read("ends.log").trim(), "closed", "and none left behind");
	assert_eq!(stage.coder.state.awake.holds(), 0);
	stage.stays_quiet().await;
}

#[tokio::test]
async fn a_job_that_ends_before_its_turn_does_is_part_of_that_turn() {
	let mut stage = Stage::with_a_running_turn().await;
	stage.say(&starts("b1"));
	stage.say(&[ends("b1", "completed", "(exit code 0)"), background(&[])]);
	stage.say(&answers("Done already."));
	stage.turn_ends().await;
	assert!(stage.job("b1").await.reported);
	stage.stays_quiet().await;
}

#[tokio::test]
async fn a_job_that_ends_with_its_turn_is_not_lost() {
	// All of it is there before Rook has read the first turn's end.
	let mut stage = Stage::with_a_running_turn().await;
	let mut messages = starts("b1");
	messages.extend(answers("They run."));
	messages.extend(goes_on_after("b1", "completed", "(exit code 0)", "All green."));
	stage.say(&messages);
	let mut heard = Vec::new();
	while !heard.contains(&"All green.".to_owned()) {
		heard.extend(said(&stage.turn_ends().await));
	}
	assert_eq!(heard, ["They run.", "All green."]);
	stage.stays_quiet().await;
	assert!(stage.job("b1").await.reported);
}

#[tokio::test]
async fn each_of_several_jobs_brings_the_chat_back() {
	let mut stage = Stage::with_a_running_turn().await;
	stage.say(&starts("b1"));
	let mut second = starts("b2");
	second[1] = background(&["b1", "b2"]);
	stage.say(&second);
	stage.say(&answers("Both run."));
	stage.turn_ends().await;
	let snapshot = stage.coder.observe_session(&stage.session_id).await.unwrap();
	assert!(!snapshot.running);
	assert_eq!(snapshot.waiting_for, ["make b1", "make b2"], "waiting isn't finished");

	let mut first = goes_on_after("b2", "completed", "(exit code 0)", "One left.");
	first[1] = background(&["b1"]);
	stage.say(&first);
	assert_eq!(said(&stage.turn_ends().await), ["One left."]);
	let snapshot = stage.coder.observe_session(&stage.session_id).await.unwrap();
	assert_eq!(snapshot.waiting_for, ["make b1"]);

	stage.say(&goes_on_after("b1", "completed", "(exit code 0)", "All done."));
	assert_eq!(said(&stage.turn_ends().await), ["All done."]);
	let snapshot = stage.coder.observe_session(&stage.session_id).await.unwrap();
	assert!(snapshot.waiting_for.is_empty());
}

#[tokio::test]
async fn an_end_told_twice_starts_one_turn() {
	let mut stage = Stage::waiting_for_a_job().await;
	let end = ends("b1", "failed", "failed with exit code 3");
	stage.say(&[end.clone(), end.clone(), background(&[]), background(&[]), end]);
	stage.say(&[state_of("running"), state_of("running")]);
	stage.say(&answers("It failed."));
	assert_eq!(said(&stage.turn_ends().await), ["It failed."]);
	stage.stays_quiet().await;
	let failed = stage.job("b1").await;
	assert_eq!((failed.status, failed.exit_code), (JobStatus::Failed, Some(3)));
}

#[tokio::test]
async fn failure_and_timeout_are_kept_as_what_they_are() {
	for (status, summary, kept) in [
		("failed", "failed with exit code 3", (JobStatus::Failed, Some(3))),
		("failed", "failed with exit code 124", (JobStatus::TimedOut, Some(124))),
	] {
		let mut stage = Stage::waiting_for_a_job().await;
		stage.say(&goes_on_after("b1", status, summary, "I see."));
		assert_eq!(said(&stage.turn_ends().await), ["I see."]);
		let jobs = stage.kept_jobs().await;
		assert_eq!((jobs[0].status, jobs[0].exit_code), kept);
	}
}

#[tokio::test]
async fn a_job_the_user_stops_starts_no_turn() {
	let mut stage = Stage::waiting_for_a_job().await;
	stage
		.coder
		.stop_background_process(&stage.session_id, "b1")
		.await
		.unwrap();
	let request = stage.hears("stop_task").await;
	assert_eq!(request["request"]["task_id"], "b1");
	stage.say(&[ends("b1", "stopped", "was stopped"), background(&[]), state_of("idle")]);
	stage.stays_quiet().await;
	let kept = stage.kept_jobs().await;
	assert_eq!((kept[0].status, kept[0].is_owed()), (JobStatus::Cancelled, false));
	assert_eq!(
		stage.read("ends.log").trim(),
		"closed",
		"claude has nothing left to wait for"
	);
}

#[tokio::test]
async fn stopping_the_turn_leaves_its_job_running() {
	let mut stage = Stage::with_a_running_turn().await;
	stage.say(&starts("b1"));
	wait_for(&mut stage.events, |event| {
		matches!(event, CoderEvent::BackgroundProcessStarted { .. })
	})
	.await;
	stage.coder.abort_session(&stage.session_id).await;
	stage.hears("interrupt").await;
	stage.say(&[
		json!({ "type": "result", "subtype": "error_during_execution", "is_error": true }),
		state_of("idle"),
	]);
	let seen = stage.turn_ends().await;
	assert!(matches!(seen.last(), Some(CoderEvent::Aborted)), "{seen:?}");
	assert_eq!(stage.job("b1").await.status, JobStatus::Running);

	stage.say(&goes_on_after("b1", "completed", "(exit code 0)", "Still done."));
	assert_eq!(said(&stage.turn_ends().await), ["Still done."]);
}

#[tokio::test]
async fn a_message_sent_while_it_waits_goes_to_the_same_claude() {
	let mut stage = Stage::waiting_for_a_job().await;
	stage.coder.send("how far?".into(), Vec::new()).await.unwrap();
	stage.take_up("how far?").await;
	stage.say(&[state_of("running")]);
	stage.say(&answers("Half way."));
	assert_eq!(said(&stage.turn_ends().await), ["Half way."]);
	stage.say(&goes_on_after("b1", "completed", "(exit code 0)", "All green."));
	assert_eq!(said(&stage.turn_ends().await), ["All green."]);
	assert_eq!(stage.read("runs.log").lines().count(), 1);
}

#[tokio::test]
async fn two_messages_answered_at_once_still_end_the_turn() {
	let mut stage = Stage::with_a_running_turn().await;
	stage.coder.send("and lint".into(), Vec::new()).await.unwrap();
	// Between two steps Claude takes up what was sent meanwhile.
	stage.say(&[json!({ "type": "user", "message": { "content": [] } })]);
	stage.take_up("and lint").await;
	stage.say(&answers("Both are fine."));
	let seen = stage.turn_ends().await;
	assert!(matches!(seen.last(), Some(CoderEvent::TurnComplete)), "{seen:?}");
	assert_eq!(said(&seen), ["Both are fine."]);
}

#[tokio::test]
async fn a_claude_that_dies_with_a_job_is_not_waited_for() {
	let mut stage = Stage::waiting_for_a_job().await;
	let pid = stage.rt().await.claude.pid_for_test().expect("a process");
	// SAFETY: the id is that of our own stand-in.
	assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0);
	let told = stage.hears("status=\\\"lost\\\"").await;
	assert!(told.to_string().contains("make b1"), "{told}");
	let lost = stage.job("b1").await;
	assert_eq!((lost.status, lost.reported), (JobStatus::Lost, true));
	stage.take_up("status=\\\"lost\\\"").await;
	stage.say(&answers("I will look."));
	assert_eq!(said(&stage.turn_ends().await).last().unwrap(), "I will look.");
	stage.stays_quiet().await;
}

/// Puts `jobs` into the chat's file and reads the chat anew, as after a restart.
async fn restart_with(stage: &mut Stage, jobs: &[Job]) {
	let rt = stage.rt().await;
	let (dir, header) = {
		let session = rt.session.lock().await;
		(session.session_dir.clone().unwrap(), session.header.clone())
	};
	for job in jobs {
		sessions::append_record(&dir, &header, &SessionRecord::Job(job.clone()))
			.await
			.unwrap();
	}
	reopen(stage).await;
}

async fn reopen(stage: &mut Stage) {
	let (fs, _) = stage.coder.state.active_folder_session().await.unwrap();
	fs.runtimes.write().await.clear();
	stage.coder.open_session(stage.session_id.clone()).await.unwrap();
}

/// A chat with one finished turn, on disk.
async fn finished_chat() -> Stage {
	let mut stage = Stage::with_a_running_turn().await;
	stage.say(&answers("Hello."));
	stage.turn_ends().await;
	stage
}

fn of_a_dead_rook(id: &str) -> Job {
	Job {
		owner: "1:1:another-boot".into(),
		..job(id)
	}
}

#[tokio::test]
async fn after_a_restart_the_chat_looks_into_its_jobs_once_and_reruns_none() {
	let mut stage = finished_chat().await;
	let cancelled = Job {
		status: JobStatus::Cancelled,
		..of_a_dead_rook("cancelled")
	};
	let told = Job {
		status: JobStatus::Done,
		reported: true,
		..of_a_dead_rook("told")
	};
	let untold = Job {
		status: JobStatus::Failed,
		exit_code: Some(3),
		..of_a_dead_rook("untold")
	};
	let running = of_a_dead_rook("running");
	restart_with(&mut stage, &[running, cancelled, told, untold]).await;

	stage.take_up("id=\\\"running\\\" status=\\\"lost\\\"").await;
	stage.say(&answers("Looked into it."));
	stage
		.take_up("id=\\\"untold\\\" status=\\\"error\\\" exit_code=\\\"3\\\"")
		.await;
	stage.say(&answers("And into this."));
	stage.turn_ends().await;
	let log = stage.read("stdin.log");
	assert!(!log.contains("cancelled") && !log.contains("id=\\\"told"));

	let heard = stage.read("stdin.log").lines().count();
	reopen(&mut stage).await;
	stage.stays_quiet().await;
	assert_eq!(stage.read("stdin.log").lines().count(), heard, "once is enough");
	assert!(stage.kept_jobs().await.iter().all(|job| job.status.is_final()));
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_job_of_another_rook_that_runs_is_left_alone() {
	let mut stage = finished_chat().await;
	let mut other = std::process::Command::new("sleep").arg("30").spawn().unwrap();
	let theirs = Job {
		owner: crate::jobs::owner_name(other.id()).unwrap(),
		..job("theirs")
	};
	restart_with(&mut stage, &[theirs]).await;
	stage.stays_quiet().await;
	assert_eq!(stage.job("theirs").await.status, JobStatus::Running);
	other.kill().unwrap();
	other.wait().unwrap();
	reopen(&mut stage).await;
	stage.hears("status=\\\"lost\\\"").await;
}

#[tokio::test]
async fn closing_rook_stops_the_jobs_and_the_next_start_looks_into_them() {
	let mut stage = Stage::waiting_for_a_job().await;
	stage.coder.kill_all_background_processes().await;
	assert_eq!(
		stage.read("ends.log").trim(),
		"ended",
		"asked to end, so that it stops its jobs"
	);
	let kept = stage.kept_jobs().await;
	assert_eq!((kept[0].status, kept[0].is_owed()), (JobStatus::Lost, true));
	reopen(&mut stage).await;
	stage.hears("status=\\\"lost\\\"").await;
}

#[tokio::test]
async fn a_chat_that_cannot_go_on_says_so_and_keeps_the_news() {
	let mut stage = finished_chat().await;
	let provider = stage.coder.state.models.write().await.providers.remove(0);
	stage.rt().await.jobs.add(Job {
		status: JobStatus::Done,
		..job("b1")
	});
	let rt = stage.rt().await;
	jobs::deliver_owed(&stage.coder.state, &rt, &stage.session_id).await;
	let seen = stage.turn_ends().await;
	let Some(CoderEvent::Error { message }) = seen.last() else {
		panic!("{seen:?}");
	};
	assert!(!message.is_empty());
	stage.stays_quiet().await;
	drop(provider);
}

#[tokio::test]
async fn a_job_of_rooks_own_wakes_the_chat_with_its_exit_code() {
	let mut stage = finished_chat().await;
	let rt = stage.rt().await;
	let bash = moon_core::bash::find().expect("a bash");
	let mut command = tokio::process::Command::new(bash);
	command.args(["-c", "echo two failed; exit 3"]);
	rt.background
		.spawn("bg_own".into(), "call-own".into(), command, "make".into(), "host", true)
		.unwrap();
	let told = stage.hears("bg_own").await.to_string();
	assert!(
		told.contains("exit_code=\\\"3\\\"") && told.contains("two failed"),
		"{told}"
	);
	stage.take_up("bg_own").await;
	stage.say(&answers("Two failed."));
	stage.turn_ends().await;
	stage.stays_quiet().await;
	let kept = stage.kept_jobs().await;
	assert_eq!((kept[0].status, kept[0].reported), (JobStatus::Failed, true));
}

#[tokio::test]
async fn news_queued_behind_a_turn_that_fails_still_starts_the_next() {
	let mut stage = Stage::with_a_running_turn().await;
	// In the middle of an answer, where nothing is passed on to it.
	let part = json!({ "type": "content_block_delta", "delta": { "type": "text_delta", "text": "I" } });
	stage.say(&[json!({ "type": "stream_event", "event": part })]);
	wait_for(&mut stage.events, |event| {
		matches!(event, CoderEvent::AssistantMessageStart { .. })
	})
	.await;
	let rt = stage.rt().await;
	rt.jobs.add(Job {
		status: JobStatus::Done,
		runner: JobRunner::Rook,
		..job("bg_own")
	});
	jobs::deliver_owed(&stage.coder.state, &rt, &stage.session_id).await;
	assert!(!rt.jobs.get("bg_own").unwrap().reported, "it is only queued");
	// Dies without an answer, so the turn fails.
	let pid = rt.claude.pid_for_test().unwrap();
	// SAFETY: the id is that of our own stand-in.
	assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0);
	let seen = stage.turn_ends().await;
	assert!(matches!(seen.last(), Some(CoderEvent::Error { .. })), "{seen:?}");
	stage.hears("bg_own").await;
	assert!(rt.jobs.get("bg_own").unwrap().reported);
}

#[tokio::test]
async fn two_messages_at_the_same_moment_start_one_turn() {
	let mut stage = finished_chat().await;
	let (one, two) = (stage.coder.clone(), stage.coder.clone());
	let id = stage.session_id.clone();
	let (first, second) = tokio::join!(
		one.send_to(&id, "news one".into(), Vec::new()),
		two.send_to(&id, "news two".into(), Vec::new()),
	);
	first.unwrap();
	second.unwrap();
	stage.hears("news one").await;
	assert_eq!(stage.read("runs.log").lines().count(), 2, "one for each turn so far");
	let mut queued = 0;
	while let Ok(envelope) = stage.events.try_recv() {
		queued += usize::from(matches!(envelope.event, CoderEvent::UserMessage { queued: true, .. }));
	}
	assert_eq!(queued, 1);
}

#[tokio::test]
async fn looking_at_a_worker_never_blocks_the_end_of_its_turn() {
	let stage = finished_chat().await;
	let rt = stage.rt().await;
	// What the end of a turn does: its own lock first, then the session's.
	let turn = rt.turn.lock().await;
	let (coder, id) = (stage.coder.clone(), stage.session_id.clone());
	let look = tokio::spawn(async move { coder.observe_session(&id).await });
	tokio::time::sleep(std::time::Duration::from_millis(100)).await;
	assert!(rt.session.try_lock().is_ok());
	drop(turn);
	assert!(look.await.unwrap().is_some());
}

#[tokio::test]
async fn news_already_on_its_way_is_not_sent_again() {
	let mut stage = Stage::with_a_running_turn().await;
	let rt = stage.rt().await;
	rt.jobs.add(Job {
		status: JobStatus::Done,
		runner: JobRunner::Rook,
		..job("bg_own")
	});
	for _ in 0..3 {
		jobs::deliver_owed(&stage.coder.state, &rt, &stage.session_id).await;
	}
	let mut queued = 0;
	while let Ok(envelope) = stage.events.try_recv() {
		let is_news = matches!(&envelope.event, CoderEvent::UserMessage { text, .. } if text.contains("bg_own"));
		queued += usize::from(is_news && matches!(envelope.event, CoderEvent::UserMessage { queued: true, .. }));
	}
	assert_eq!(queued, 1);
}

#[tokio::test]
async fn what_could_not_be_told_comes_with_the_users_next_message() {
	let mut stage = finished_chat().await;
	let provider = stage.coder.state.models.write().await.providers.remove(0);
	let rt = stage.rt().await;
	rt.jobs.add(Job {
		status: JobStatus::Done,
		runner: JobRunner::Rook,
		..job("bg_own")
	});
	jobs::deliver_owed(&stage.coder.state, &rt, &stage.session_id).await;
	let seen = stage.turn_ends().await;
	assert!(matches!(seen.last(), Some(CoderEvent::Error { .. })), "{seen:?}");
	assert!(rt.jobs.get("bg_own").unwrap().is_owed());

	stage.coder.state.models.write().await.providers.push(provider);
	stage.coder.send("go on".into(), Vec::new()).await.unwrap();
	stage.hears("go on").await;
	stage.hears("bg_own").await;
	assert!(rt.jobs.get("bg_own").unwrap().reported);
}

#[tokio::test]
async fn a_message_claude_dropped_does_not_hold_the_turn_open() {
	let mut stage = Stage::with_a_running_turn().await;
	stage.coder.send("/unknown".into(), Vec::new()).await.unwrap();
	stage.say(&[json!({ "type": "user", "message": { "content": [] } })]);
	stage.hears("/unknown").await;
	stage.say(&answers("Done."));
	let seen = stage.turn_ends().await;
	assert!(matches!(seen.last(), Some(CoderEvent::TurnComplete)), "{seen:?}");
}

#[tokio::test]
async fn a_coordinator_is_told_that_its_worker_still_has_a_job() {
	let mut stage = Stage::new().await;
	let coordinator = stage.coder.new_session().await.unwrap().id;
	let state = stage.coder.state.clone();
	state
		.coordinator_workers
		.write()
		.await
		.register(&coordinator, &stage.session_id);
	spawn_dispatch_feeder(state, coordinator.clone());
	let (id, task) = (stage.session_id.clone(), "run the tests".to_owned());
	stage.coder.send_to_as_coordinator(&id, task, Vec::new()).await.unwrap();
	stage.take_up("run the tests").await;
	stage.say(&[state_of("running"), json!({ "type": "system", "subtype": "init" })]);
	stage.say(&starts("b1"));
	stage.say(&answers("They run."));
	let notice = tokio::time::timeout(std::time::Duration::from_secs(10), async {
		loop {
			let envelope = stage.events.recv().await.unwrap();
			if let (true, CoderEvent::UserMessage { text, .. }) = (envelope.session_id == coordinator, envelope.event) {
				return text;
			}
		}
	})
	.await
	.unwrap();
	assert!(
		notice.contains("may not be finished") && notice.contains("`make b1`"),
		"{notice}"
	);
	let look = stage.coder.observe_session(&id).await.unwrap();
	assert!(!look.running && look.waiting_for == ["make b1"]);
}

#[tokio::test]
async fn a_message_the_user_stopped_does_not_run_when_a_job_ends() {
	let mut stage = Stage::waiting_for_a_job().await;
	stage.coder.send("delete it all".into(), Vec::new()).await.unwrap();
	stage.take_up("delete it all").await;
	stage.say(&[state_of("running")]);
	stage.coder.abort_session(&stage.session_id).await;
	let interrupt = stage.hears("interrupt").await;
	assert_eq!(
		interrupt["request"]["cancel_queued"], true,
		"nor does what waits behind it"
	);
	stage.say(&[
		json!({ "type": "result", "subtype": "error_during_execution", "is_error": true }),
		state_of("idle"),
	]);
	stage.turn_ends().await;
	stage.say(&goes_on_after("b1", "completed", "(exit code 0)", "All green."));
	assert_eq!(said(&stage.turn_ends().await), ["All green."]);
	assert_eq!(stage.read("stdin.log").matches("delete it all").count(), 1);
}

#[tokio::test]
async fn an_end_told_just_before_the_turns_own_end_is_still_answered() {
	let mut stage = Stage::with_a_running_turn().await;
	stage.say(&starts("b1"));
	let mut messages = answers("They run.");
	messages.insert(2, ends("b1", "completed", "(exit code 0)"));
	messages.insert(3, background(&[]));
	stage.say(&messages);
	stage.turn_ends().await;
	assert!(!stage.job("b1").await.reported, "no answer came to it yet");
	stage.say(&[state_of("running")]);
	stage.say(&answers("All green."));
	assert_eq!(said(&stage.turn_ends().await), ["All green."]);
	assert!(stage.job("b1").await.reported);
}

#[tokio::test]
async fn a_failed_follow_up_leaves_the_other_jobs_watched() {
	let mut stage = Stage::with_a_running_turn().await;
	stage.say(&starts("b1"));
	let mut second = starts("b2");
	second[1] = background(&["b1", "b2"]);
	stage.say(&second);
	stage.say(&answers("Both run."));
	stage.turn_ends().await;
	stage.coder.state.models.write().await.providers.clear();
	stage.say(&[
		ends("b1", "completed", "(exit code 0)"),
		background(&["b2"]),
		state_of("running"),
	]);
	let seen = stage.turn_ends().await;
	assert!(matches!(seen.last(), Some(CoderEvent::Error { .. })), "{seen:?}");
	stage.say(&[ends("b2", "failed", "failed with exit code 3"), background(&[])]);
	wait_for(
		&mut stage.events,
		|event| matches!(event, CoderEvent::BackgroundProcessExited { id, .. } if id == "b2"),
	)
	.await;
	assert_eq!(stage.job("b2").await.status, JobStatus::Failed);
}

#[tokio::test]
async fn closing_rook_in_the_middle_of_a_turn_leaves_its_job_to_be_told() {
	let mut stage = Stage::with_a_running_turn().await;
	stage.say(&starts("b1"));
	wait_for(&mut stage.events, |event| {
		matches!(event, CoderEvent::BackgroundProcessStarted { .. })
	})
	.await;
	stage.coder.kill_all_background_processes().await;
	stage.turn_ends().await;
	let kept = stage.kept_jobs().await;
	assert_eq!((kept[0].status, kept[0].is_owed()), (JobStatus::Lost, true));
	assert_eq!(stage.read("runs.log").lines().count(), 1, "and starts nothing new");
}

#[tokio::test]
async fn taking_a_chat_back_does_not_bring_its_old_jobs_up_again() {
	let mut stage = finished_chat().await;
	let done = Job {
		runner: JobRunner::Rook,
		status: JobStatus::Done,
		reported: true,
		..job("bg_old")
	};
	restart_with(&mut stage, &[done]).await;
	let rt = stage.rt().await;
	rt.session.lock().await.header.claude_code = None;
	stage.coder.revert_to_message_in(&stage.session_id, 0).await.unwrap();
	stage.stays_quiet().await;
	let kept = stage.kept_jobs().await;
	assert_eq!((kept[0].status, kept[0].reported), (JobStatus::Done, true));
}

// ── With real agents ────────────────────────────────────────────
//
// Not part of the usual run: they need a sign-in or a model server, and take
// a minute. `cargo test -p moon-coder --lib -- --ignored real_`

/// Asks a real agent for a job of a few seconds and for a file with its exit
/// code once it ended. Nobody tells it to go on.
async fn a_real_agent_comes_back(
	provider: moon_protocol::coder_models::CoderProviderConfig,
	how: &str,
	exit_code: i32,
) {
	let mut stage = Stage::new().await;
	stage.coder.start_sandbox();
	stage.coder.graphs().wait_for_sandbox().await;
	{
		let mut models = stage.coder.state.models.write().await;
		models.active_provider = Some(provider.id.clone());
		models.providers = vec![provider];
	}
	let folder = stage.coder.state.workspaces.active_folder().await.unwrap();
	let marker = Utf8Path::new(&folder.folder.path).join("marker.txt");
	// In a file, so that the agent can only learn the code by being told.
	std::fs::write(marker.with_file_name("job.sh"), format!("sleep 6; exit {exit_code}")).unwrap();
	let task = format!(
		"Do exactly this. 1. Call your bash tool {how} with the command `sh job.sh`. \
		 2. End your turn at once with a short sentence. Do not wait for it and do not check on it. \
		 3. You will be told by itself when it ended. Only then run `echo CODE > marker.txt` in the foreground, \
		 with CODE replaced by the exit code you were told, and end your turn."
	);
	stage.coder.send(task, Vec::new()).await.unwrap();
	let mut turns_before_the_marker = 0;
	let found = tokio::time::timeout(std::time::Duration::from_secs(110), async {
		loop {
			let event = stage.events.recv().await.unwrap().event;
			match event {
				CoderEvent::TurnComplete if marker.exists() => return,
				CoderEvent::TurnComplete => turns_before_the_marker += 1,
				CoderEvent::Error { message } => panic!("{message}"),
				CoderEvent::ToolCall { name, args, .. } => eprintln!("{name} {args}"),
				CoderEvent::AssistantMessageEnd { text, .. } => eprintln!("said: {text}"),
				CoderEvent::BackgroundProcessExited { exit_code, .. } => eprintln!("job ended: {exit_code:?}"),
				_ => {}
			}
		}
	})
	.await;
	assert!(found.is_ok(), "it never came back");
	assert_eq!(turns_before_the_marker, 1, "it ended its turn while the job ran");
	assert_eq!(std::fs::read_to_string(&marker).unwrap().trim(), exit_code.to_string());
	let jobs = stage.kept_jobs().await;
	assert_eq!(
		(jobs.len(), jobs[0].exit_code, jobs[0].reported),
		(1, Some(exit_code), true)
	);
	eprintln!("kept: {:?}", jobs[0]);
}

pub(super) fn real_provider(
	kind: moon_protocol::coder_models::ProviderKind,
	base_url: &str,
	model: &str,
) -> moon_protocol::coder_models::CoderProviderConfig {
	moon_protocol::coder_models::CoderProviderConfig {
		id: "prov-real".into(),
		label: "Real".into(),
		kind,
		base_url: base_url.into(),
		standard_model: model.into(),
		cheap_model: String::new(),
		payload_cap_mb: None,
		subagent_model: None,
		has_api_key: false,
	}
}

#[tokio::test]
#[ignore = "needs a signed-in claude"]
async fn real_claude_comes_back_after_a_job() {
	let claude = || real_provider(moon_protocol::coder_models::ProviderKind::ClaudeCode, "claude", "haiku");
	let how = "with run_in_background set to true";
	tokio::join!(
		a_real_agent_comes_back(claude(), how, 0),
		a_real_agent_comes_back(claude(), how, 37)
	);
}

#[tokio::test]
#[ignore = "needs Ollama with gpt-oss:20b"]
async fn real_rook_agent_comes_back_after_a_job() {
	let local = || {
		real_provider(
			moon_protocol::coder_models::ProviderKind::Custom,
			"http://localhost:11434/v1",
			"gpt-oss:20b",
		)
	};
	let how = "with detach set to true and notify set to true";
	a_real_agent_comes_back(local(), how, 0).await;
	a_real_agent_comes_back(local(), how, 37).await;
}
