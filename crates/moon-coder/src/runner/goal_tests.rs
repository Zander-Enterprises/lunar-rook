//! A chat works until its goal is met (ADR 0178), with the stand-in `claude` of
//! the job tests.

use super::job_tests::{answers, goes_on_after, real_provider, starts, state_of, Stage};
use super::*;
use crate::goal::{Goal, GoalStatus, MAX_EMPTY_TURNS};
use crate::jobs::JobStatus;

const NUDGE: &str = "goal_check";

impl Stage {
	/// A chat at work on the goal "ship it".
	async fn with_a_goal() -> Stage {
		let stage = Stage::new().await;
		stage.coder.send("/goal ship it".into(), Vec::new()).await.unwrap();
		stage.take_up("Goal: ship it").await;
		stage.say(&[state_of("running"), json!({ "type": "system", "subtype": "init" })]);
		stage
	}

	/// Claude, started anew, takes up what Rook sends it back to work with.
	async fn is_sent_back(&self, time: usize) {
		for _ in 0..400 {
			if self.read("runs.log").lines().count() == time + 1 && self.nudges() == time {
				break;
			}
			tokio::time::sleep(std::time::Duration::from_millis(20)).await;
		}
		assert_eq!(self.nudges(), time, "{}", self.read("stdin.log"));
		self.take_up(NUDGE).await;
		self.say(&[state_of("running")]);
	}

	fn nudges(&self) -> usize {
		self
			.read("stdin.log")
			.lines()
			.filter(|line| line.contains(NUDGE))
			.count()
	}

	/// Long enough for a message that must not come.
	async fn is_left_alone(&self, nudges: usize) {
		tokio::time::sleep(std::time::Duration::from_millis(600)).await;
		assert_eq!(self.nudges(), nudges);
		assert!(self.rt().await.turn.lock().await.cancel.is_none());
	}

	async fn goal(&self) -> Goal {
		goals::of(&*self.rt().await).expect("a goal")
	}

	async fn status(&self) -> GoalStatus {
		self.goal().await.status
	}

	async fn reports(&self, args: Value) -> Result<Value, CoderError> {
		let rt = self.rt().await;
		let folder = rt.session.lock().await.header.cwd.clone();
		let sink = FolderEventSink::new(self.coder.state.events.clone(), folder, self.session_id.clone());
		goals::report(&self.coder.state, &rt, &sink, &args).await
	}

	/// The goal as the chat's file has it.
	async fn kept_goal(&self) -> Option<Goal> {
		let (dir, id) = {
			let rt = self.rt().await;
			let session = rt.session.lock().await;
			(session.session_dir.clone().unwrap(), session.header.id.clone())
		};
		let records = sessions::load(&dir, &id).await.unwrap().records;
		let kept = records.into_iter().rev().find_map(|record| match record {
			SessionRecord::Goal(goal) => Some(goal),
			_ => None,
		});
		kept.flatten()
	}
}

#[tokio::test]
async fn an_agent_that_stops_early_is_sent_back_until_it_reports() {
	let mut stage = Stage::with_a_goal().await;
	stage.say(&answers("I will do it next."));
	stage.turn_ends().await;
	stage.is_sent_back(1).await;

	stage
		.reports(json!({ "status": "done", "note": "It is out." }))
		.await
		.unwrap();
	stage.say(&answers("Shipped."));
	stage.turn_ends().await;
	stage.is_left_alone(1).await;
	let goal = stage.goal().await;
	assert_eq!((goal.status, goal.note.as_str()), (GoalStatus::Done, "It is out."));
	assert_eq!(stage.kept_goal().await, Some(goal));
}

#[tokio::test]
async fn a_chat_without_a_goal_ends_its_turn_as_before() {
	let mut stage = Stage::with_a_running_turn().await;
	stage.say(&answers("Done."));
	stage.turn_ends().await;
	stage.is_left_alone(0).await;
	assert!(stage.reports(json!({ "status": "done", "note": "x" })).await.is_err());
}

#[tokio::test]
async fn an_agent_that_changes_nothing_is_not_sent_back_for_ever() {
	let mut stage = Stage::with_a_goal().await;
	let tries = usize::from(MAX_EMPTY_TURNS);
	for time in 0..=tries {
		if time > 0 {
			stage.is_sent_back(time).await;
		}
		stage.say(&answers("Soon."));
		stage.turn_ends().await;
	}
	stage.is_left_alone(tries).await;
	assert_eq!(stage.status().await, GoalStatus::Stuck);
	assert_eq!(stage.kept_goal().await.unwrap().status, GoalStatus::Stuck);
}

#[tokio::test]
async fn a_changed_file_counts_as_work() {
	let mut stage = Stage::with_a_goal().await;
	let folder = stage.rt().await.session.lock().await.header.cwd.clone();
	let made = std::process::Command::new("git")
		.args(["init", "-q", &folder])
		.status()
		.unwrap();
	assert!(made.success());
	for time in 0..=usize::from(MAX_EMPTY_TURNS) + 1 {
		if time > 0 {
			stage.is_sent_back(time).await;
		}
		std::fs::write(format!("{folder}/{time}.txt"), "x").unwrap();
		stage.say(&answers("One more."));
		stage.turn_ends().await;
	}
	assert_eq!(
		(stage.status().await, stage.goal().await.empty_turns),
		(GoalStatus::Active, 0)
	);
}

#[tokio::test]
async fn a_tool_call_counts_as_work_where_there_is_no_git() {
	let mut stage = Stage::with_a_goal().await;
	for time in 0..=usize::from(MAX_EMPTY_TURNS) + 1 {
		if time > 0 {
			stage.is_sent_back(time).await;
		}
		let call = format!("call-{time}");
		stage.say(&[
			json!({ "type": "assistant", "message": { "id": format!("m-{call}"), "content": [{
				"type": "tool_use", "id": call, "name": "Read", "input": { "file_path": "a.txt" },
			}] } }),
			json!({ "type": "user", "message": { "content": [{
				"type": "tool_result", "tool_use_id": call, "content": "a",
			}] } }),
		]);
		stage.say(&answers(&format!("Step {time}.")));
		stage.turn_ends().await;
	}
	assert_eq!(
		(stage.status().await, stage.goal().await.empty_turns),
		(GoalStatus::Active, 0)
	);
}

#[tokio::test]
async fn a_chat_that_waits_for_a_job_is_left_alone_until_it_ends() {
	let mut stage = Stage::with_a_goal().await;
	stage.say(&starts("b1"));
	stage.say(&answers("The tests run."));
	stage.turn_ends().await;
	stage.is_left_alone(0).await;
	assert_eq!(stage.status().await, GoalStatus::Active);

	let refused = stage
		.reports(json!({ "status": "done", "note": "x" }))
		.await
		.unwrap_err();
	assert!(refused.to_string().contains("make b1"), "{refused}");
	assert_eq!(stage.status().await, GoalStatus::Active);

	stage.say(&goes_on_after(
		"b1",
		"completed",
		"completed (exit code 0)",
		"All green.",
	));
	stage.turn_ends().await;
	stage.is_sent_back(1).await;
}

#[tokio::test]
async fn what_is_left_on_purpose_can_be_explained() {
	let mut stage = Stage::with_a_goal().await;
	stage.say(&starts("b1"));
	stage.say(&answers("The server is up."));
	stage.turn_ends().await;
	stage
		.reports(json!({ "status": "done", "note": "It serves.", "left": "the server stays up" }))
		.await
		.unwrap();
	let goal = stage.goal().await;
	assert_eq!(goal.status, GoalStatus::Done);
	assert!(goal.note.contains("the server stays up"), "{}", goal.note);
}

#[tokio::test]
async fn a_blocked_agent_rests_until_the_user_answers() {
	let mut stage = Stage::with_a_goal().await;
	stage
		.reports(json!({ "status": "blocked", "note": "May I push?" }))
		.await
		.unwrap();
	stage.say(&answers("I need your yes."));
	stage.turn_ends().await;
	stage.is_left_alone(0).await;
	assert_eq!(stage.status().await, GoalStatus::Blocked);

	stage.coder.send("yes, push it".into(), Vec::new()).await.unwrap();
	assert_eq!(stage.status().await, GoalStatus::Active);
}

#[tokio::test]
async fn stop_pauses_the_goal() {
	let mut stage = Stage::with_a_goal().await;
	stage.coder.abort().await;
	stage.say(&answers("Stopped."));
	stage.turn_ends().await;
	stage.is_left_alone(0).await;
	assert_eq!(stage.status().await, GoalStatus::Paused);
}

#[tokio::test]
async fn stopping_the_background_work_pauses_the_goal() {
	let mut stage = Stage::with_a_goal().await;
	stage.say(&starts("b1"));
	stage.say(&answers("The tests run."));
	stage.turn_ends().await;
	stage.coder.stop_background(None).await;
	assert_eq!(stage.status().await, GoalStatus::Paused);
	stage.is_left_alone(0).await;
}

#[tokio::test]
async fn the_goal_can_be_taken_away_without_a_turn() {
	let mut stage = Stage::with_a_goal().await;
	stage
		.reports(json!({ "status": "blocked", "note": "x" }))
		.await
		.unwrap();
	stage.say(&answers("Hm."));
	stage.turn_ends().await;
	stage.coder.send("/goal stop".into(), Vec::new()).await.unwrap();
	stage.is_left_alone(0).await;
	assert!(goals::of(&*stage.rt().await).is_none());
	assert_eq!(stage.kept_goal().await, None);
	assert!(!stage.read("stdin.log").contains("/goal stop"));
}

#[tokio::test]
async fn a_message_sent_by_id_sets_a_goal_but_one_from_another_agent_does_not() {
	let stage = Stage::with_a_running_turn().await;
	stage
		.coder
		.send_to_as_coordinator(&stage.session_id, "/goal mine".into(), Vec::new())
		.await
		.unwrap();
	stage
		.coder
		.send_to(&stage.session_id, "/goal rooks".into(), Vec::new())
		.await
		.unwrap();
	assert!(goals::of(&*stage.rt().await).is_none());
	stage
		.coder
		.send_to_as_user(&stage.session_id, "/goal from the phone".into(), Vec::new())
		.await
		.unwrap();
	assert_eq!(stage.goal().await.text, "from the phone");
}

#[tokio::test]
async fn closing_rook_keeps_the_goal() {
	let mut stage = Stage::with_a_goal().await;
	stage.coder.kill_all_background_processes().await;
	stage.turn_ends().await;
	assert_eq!(stage.status().await, GoalStatus::Active);
	assert_eq!(stage.kept_goal().await.unwrap().status, GoalStatus::Active);
}

/// Git in the chat's folder, which stands for its worktree here.
fn git(folder: &str, args: &[&str]) {
	let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
	let done = std::process::Command::new("git")
		.args(["-C", folder])
		.args(identity)
		.args(args)
		.output()
		.unwrap();
	assert!(done.status.success(), "{args:?}: {done:?}");
}

#[tokio::test]
async fn done_is_checked_against_the_worktree_but_not_against_ignored_files() {
	let stage = Stage::with_a_goal().await;
	let folder = stage.rt().await.session.lock().await.header.cwd.clone();
	stage.rt().await.session.lock().await.header.worktree_root = Some(folder.clone());
	let elsewhere = tempfile::TempDir::new().unwrap();
	let remote = elsewhere.path().to_str().unwrap();
	git(remote, &["init", "-q", "--bare"]);
	git(&folder, &["init", "-q", "-b", "work"]);
	git(&folder, &["remote", "add", "origin", remote]);
	std::fs::write(format!("{folder}/.gitignore"), "built\n").unwrap();
	std::fs::write(format!("{folder}/built"), "x").unwrap();
	let done = json!({ "status": "done", "note": "It is out." });

	let refused = stage.reports(done.clone()).await.unwrap_err().to_string();
	assert!(refused.contains("1 changed file(s)"), "{refused}");
	git(&folder, &["add", "."]);
	git(&folder, &["commit", "-qm", "one"]);
	let refused = stage.reports(done.clone()).await.unwrap_err().to_string();
	assert!(refused.contains("no upstream"), "{refused}");
	assert!(!refused.contains("changed file"), "{refused}");
	git(&folder, &["push", "-qu", "origin", "work"]);
	git(&folder, &["commit", "-qm", "two", "--allow-empty"]);
	let refused = stage.reports(done.clone()).await.unwrap_err().to_string();
	assert!(refused.contains("1 commit(s) are not pushed"), "{refused}");
	git(&folder, &["push", "-q"]);
	stage.reports(done).await.unwrap();
	assert_eq!(stage.goal().await.note, "It is out.");
}

#[tokio::test]
async fn a_message_right_after_stop_goes_on_with_the_goal() {
	let stage = Stage::with_a_goal().await;
	let rt = stage.rt().await;
	// The stopped turn is over, but has not been put to the file yet.
	goals::settle(&rt, &Err(CoderError::Aborted), true);
	assert_eq!(stage.status().await, GoalStatus::Paused);
	stage.coder.send("go on".into(), Vec::new()).await.unwrap();
	let folder = rt.session.lock().await.header.cwd.clone();
	let sink = FolderEventSink::new(stage.coder.state.events.clone(), folder, stage.session_id.clone());
	goals::after_turn(&stage.coder.state, &rt, &sink).await;
	assert_eq!(stage.status().await, GoalStatus::Active);
}

#[tokio::test]
async fn a_turn_stopped_as_it_ends_is_not_followed_by_another() {
	let stage = Stage::with_a_goal().await;
	goals::settle(&*stage.rt().await, &Ok(()), true);
	assert_eq!(stage.status().await, GoalStatus::Paused);
}

#[tokio::test]
async fn stop_between_two_turns_pauses_the_goal() {
	let mut stage = Stage::with_a_goal().await;
	stage.say(&starts("b1"));
	stage.say(&answers("The tests run."));
	stage.turn_ends().await;
	stage.coder.abort_session(&stage.session_id).await;
	assert_eq!(stage.status().await, GoalStatus::Paused);
}

#[tokio::test]
async fn a_chat_that_was_put_away_does_not_start_again() {
	let mut stage = Stage::with_a_goal().await;
	stage.say(&starts("b1"));
	stage.say(&answers("The tests run."));
	stage.turn_ends().await;
	stage
		.coder
		.set_session_archived_in(None, stage.session_id.clone(), true)
		.await
		.unwrap();
	assert_eq!(stage.kept_goal().await.unwrap().status, GoalStatus::Paused);
	tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
	stage.is_left_alone(0).await;
}

#[tokio::test]
async fn an_agent_is_asked_about_a_job_that_runs_for_long() {
	let mut stage = Stage::with_a_goal().await;
	stage.say(&starts("b1"));
	stage.say(&answers("The server runs."));
	stage.turn_ends().await;
	stage.hears("You are still waiting for").await;
	stage.take_up(NUDGE).await;
	stage.say(&[state_of("running")]);

	// It says that the job never ends. From then on it is not waited for.
	stage
		.reports(json!({ "status": "stop_waiting", "note": "a dev server" }))
		.await
		.unwrap();
	assert_eq!(stage.status().await, GoalStatus::Active);
	stage.say(&answers("It is a server."));
	stage.turn_ends().await;
	stage.hears("not reported as met").await;
}

#[tokio::test]
async fn a_chat_whose_job_ended_without_a_word_is_sent_back() {
	let mut stage = Stage::with_a_goal().await;
	stage.say(&starts("b1"));
	stage.say(&answers("The tests run."));
	stage.turn_ends().await;
	stage.is_left_alone(0).await;
	let rt = stage.rt().await;
	rt.jobs.settle("b1", JobStatus::Cancelled, None);
	stage.hears("not reported as met").await;
}

#[tokio::test]
async fn taking_back_the_message_that_set_a_goal_takes_the_goal_back() {
	let mut stage = Stage::with_a_goal().await;
	stage
		.reports(json!({ "status": "blocked", "note": "x" }))
		.await
		.unwrap();
	stage.say(&answers("Hm."));
	stage.turn_ends().await;
	stage.coder.send("/goal another".into(), Vec::new()).await.unwrap();
	assert_eq!(stage.kept_goal().await.unwrap().text, "another");

	let (dir, header) = {
		let rt = stage.rt().await;
		let session = rt.session.lock().await;
		(session.session_dir.clone().unwrap(), session.header.clone())
	};
	sessions::truncate_before_user_record(&dir, &header, 1).await.unwrap();
	assert_eq!(stage.kept_goal().await.unwrap().text, "ship it");
}

// ── With real agents ────────────────────────────────────────────
//
// As in the job tests: `cargo test -p moon-coder --lib -- --ignored real_`

/// Gives a real agent a goal of three steps and has it end its turn after each.
/// Nobody tells it to go on.
async fn a_real_agent_gets_to_its_goal(provider: moon_protocol::coder_models::CoderProviderConfig) {
	let mut stage = Stage::new().await;
	stage.coder.start_sandbox();
	stage.coder.graphs().wait_for_sandbox().await;
	{
		let mut models = stage.coder.state.models.write().await;
		models.active_provider = Some(provider.id.clone());
		models.providers = vec![provider];
	}
	let folder = stage.coder.state.workspaces.active_folder().await.unwrap();
	let files = ["one.txt", "two.txt", "three.txt"].map(|name| Utf8Path::new(&folder.folder.path).join(name));
	let task = "/goal The files one.txt, two.txt and three.txt exist here, each with its own name in it. \
		Make at most one file in each of your turns: once you made one, end your turn at once with a short sentence, \
		without a report. Report only in a turn in which all three were there from the start.";
	stage.coder.send(task.into(), Vec::new()).await.unwrap();
	let mut turns = 0;
	let found = tokio::time::timeout(std::time::Duration::from_secs(150), async {
		loop {
			match stage.events.recv().await.unwrap().event {
				CoderEvent::TurnComplete => {
					turns += 1;
					if stage.status().await != GoalStatus::Active {
						return;
					}
				}
				CoderEvent::Error { message } => panic!("{message}"),
				CoderEvent::ToolCall { name, args, .. } => eprintln!("{name} {args}"),
				CoderEvent::AssistantMessageEnd { text, .. } => eprintln!("said: {text}"),
				_ => {}
			}
		}
	})
	.await;
	let goal = stage.goal().await;
	eprintln!("{turns} turns, {goal:?}");
	assert!(found.is_ok(), "it never got there");
	assert_eq!(goal.status, GoalStatus::Done);
	assert!(files.iter().all(|file| file.exists()));
	assert!(turns > 1, "it was sent back to work");
}

#[tokio::test]
#[ignore = "needs a signed-in claude"]
async fn real_claude_gets_to_its_goal() {
	a_real_agent_gets_to_its_goal(real_provider(
		moon_protocol::coder_models::ProviderKind::ClaudeCode,
		"claude",
		"haiku",
	))
	.await;
}

#[tokio::test]
#[ignore = "needs Ollama with gpt-oss:20b"]
async fn real_rook_agent_gets_to_its_goal() {
	a_real_agent_gets_to_its_goal(real_provider(
		moon_protocol::coder_models::ProviderKind::Custom,
		"http://localhost:11434/v1",
		"gpt-oss:20b",
	))
	.await;
}
