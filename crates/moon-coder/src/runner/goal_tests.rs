//! A chat works until its goal is met (ADR 0178), with the stand-in `claude` of
//! the job tests.

use super::claude_code::tests::wait_for;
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
async fn a_worker_leaves_the_push_to_its_coordinator_and_says_so() {
	let stage = Stage::with_a_goal().await;
	let rt = stage.rt().await;
	let folder = rt.session.lock().await.header.cwd.clone();
	rt.session.lock().await.header.worktree_root = Some(folder.clone());
	rt.goal.lock().unwrap().as_mut().unwrap().from_coordinator = true;
	git(&folder, &["init", "-q", "-b", "work"]);
	std::fs::write(format!("{folder}/a"), "x").unwrap();
	let done = json!({ "status": "done", "note": "It is built." });

	let refused = stage.reports(done.clone()).await.unwrap_err().to_string();
	assert!(refused.contains("1 changed file(s)"), "{refused}");
	git(&folder, &["add", "."]);
	git(&folder, &["commit", "-qm", "one"]);
	stage.reports(done).await.unwrap();
	let note = stage.kept_goal().await.unwrap().note;
	assert!(note.contains("Left to you: the branch has no upstream"), "{note}");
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

// ── After a restart (ADR 0186) ──────────────────────────────────

const CUT_OFF: &str = "you were cut off";

impl Stage {
	/// A chat with a goal that waits for the job `b1`.
	async fn with_a_goal_and_a_job() -> Stage {
		let mut stage = Stage::with_a_goal().await;
		stage.say(&starts("b1"));
		stage.say(&answers("The tests run."));
		stage.turn_ends().await;
		// Until the end of the turn is on record.
		stage.is_left_alone(0).await;
		stage
	}

	fn runs(&self) -> usize {
		self.read("runs.log").lines().count()
	}

	/// Where the chat's file is.
	async fn file(&self) -> (Utf8PathBuf, String) {
		let rt = self.rt().await;
		let session = rt.session.lock().await;
		(session.session_dir.clone().unwrap(), session.header.id.clone())
	}
}

async fn goal_in_file(dir: &Utf8Path, id: &str) -> Goal {
	let records = sessions::load(dir, id).await.unwrap().records;
	let kept = records.into_iter().rev().find_map(|record| match record {
		SessionRecord::Goal(goal) => Some(goal),
		_ => None,
	});
	kept.flatten().expect("a goal")
}

async fn pause_for(millis: u64) {
	tokio::time::sleep(std::time::Duration::from_millis(millis)).await;
}

#[tokio::test]
async fn a_chat_cut_off_mid_turn_goes_on_without_a_click() {
	let mut stage = Stage::with_a_goal().await;
	stage.say(&[json!({ "type": "assistant", "message": { "id": "m-1", "content": [{
		"type": "tool_use", "id": "call-1", "name": "Bash", "input": { "command": "make deploy" },
	}] } })]);
	wait_for(&mut stage.events, |event| matches!(event, CoderEvent::ToolCall { .. })).await;
	stage.restart().await;
	let other = stage.coder.new_session().await.unwrap();

	stage.coder.resume_goals().await;
	let heard = stage.hears(CUT_OFF).await.to_string();
	assert!(
		heard.contains("make deploy") && heard.contains("run nothing again"),
		"{heard}"
	);
	let (folder, _) = stage.coder.state.active_folder_session().await.unwrap();
	assert_eq!(folder.visible_session_id().await, Some(other.id));
	assert_eq!((stage.nudges(), stage.status().await), (1, GoalStatus::Active));
}

#[tokio::test]
async fn a_lost_job_is_named_in_the_one_message() {
	let mut stage = Stage::with_a_goal_and_a_job().await;
	stage.restart().await;
	stage.coder.resume_goals().await;
	stage.take_up(CUT_OFF).await;
	pause_for(600).await;
	let heard = stage.read("stdin.log");
	let after = heard.lines().skip_while(|line| !line.contains(CUT_OFF));
	assert_eq!(after.count(), 1, "{heard}");
	assert!(stage.hears(CUT_OFF).await.to_string().contains("make b1"), "{heard}");
	let job = stage.rt().await.jobs.get("b1").unwrap();
	assert_eq!((job.status, job.reported), (JobStatus::Lost, true));
}

#[tokio::test]
async fn a_goal_that_rests_stays_as_it_was() {
	for status in [GoalStatus::Paused, GoalStatus::Blocked, GoalStatus::Done] {
		let mut stage = Stage::with_a_goal().await;
		match status {
			GoalStatus::Paused => stage.coder.abort().await,
			GoalStatus::Blocked => {
				stage
					.reports(json!({ "status": "blocked", "note": "x" }))
					.await
					.unwrap();
			}
			_ => {
				stage.reports(json!({ "status": "done", "note": "x" })).await.unwrap();
			}
		}
		stage.say(&answers("Hm."));
		stage.turn_ends().await;
		stage.is_left_alone(0).await;
		let (dir, id) = stage.file().await;
		let before = goal_in_file(&dir, &id).await;
		stage.restart().await;
		stage.coder.resume_goals().await;
		pause_for(600).await;
		assert_eq!((stage.runs(), stage.nudges()), (1, 0), "{status:?}");
		assert_eq!(goal_in_file(&dir, &id).await, before);
	}
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_chat_of_a_rook_that_still_runs_is_left_to_it() {
	let stage = Stage::with_a_goal_and_a_job().await;
	stage.another_rook().await.resume_goals().await;
	pause_for(600).await;
	assert_eq!((stage.runs(), stage.nudges()), (1, 0));
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn starting_twice_sends_the_message_once() {
	let mut stage = Stage::with_a_goal_and_a_job().await;
	stage.restart().await;
	let other = stage.another_rook().await;
	tokio::join!(
		stage.coder.resume_goals(),
		other.resume_goals(),
		stage.coder.resume_goals()
	);
	pause_for(1000).await;
	assert_eq!((stage.runs(), stage.nudges()), (2, 1));
}

#[tokio::test]
async fn a_damaged_chat_file_does_not_stop_the_others() {
	let mut stage = Stage::with_a_goal_and_a_job().await;
	let (dir, _) = stage.file().await;
	std::fs::write(dir.join("broken.jsonl"), "moon_goal, but no header\n").unwrap();
	stage.restart().await;
	stage.coder.resume_goals().await;
	stage.hears(CUT_OFF).await;
}

#[tokio::test]
async fn a_chat_whose_worktree_is_gone_is_not_started() {
	let mut stage = Stage::with_a_goal_and_a_job().await;
	let (dir, id) = stage.file().await;
	let rt = stage.rt().await;
	rt.session.lock().await.header.worktree_root = Some(dir.join("gone").into_string());
	claude_code::persist_header(&rt).await;
	stage.restart().await;
	stage.coder.resume_goals().await;
	pause_for(600).await;
	assert_eq!(stage.runs(), 1);
	let goal = goal_in_file(&dir, &id).await;
	assert_eq!(goal.status, GoalStatus::Stuck);
	assert!(goal.note.contains("worktree"), "{}", goal.note);
}

// ── Plan limits (ADR 0186) ──────────────────────────────────────

/// A turn that the plan refuses, with the reset this many seconds from now.
fn limited(reset_in: Option<i64>) -> Vec<Value> {
	let mut info = json!({ "status": "rejected", "rateLimitType": "five_hour" });
	if let Some(seconds) = reset_in {
		info["resetsAt"] = json!(sessions::current_time_ms() / 1000 + seconds);
	}
	vec![
		json!({ "type": "rate_limit_event", "rate_limit_info": info }),
		json!({ "type": "result", "subtype": "success", "is_error": true, "result": "You've hit your limit" }),
		state_of("idle"),
	]
}

impl Stage {
	async fn hits_a_limit(reset_in: Option<i64>) -> Stage {
		let mut stage = Stage::with_a_goal().await;
		stage.say(&limited(reset_in));
		stage.turn_ends().await;
		// Until the end of the turn is on record.
		stage.is_left_alone(0).await;
		stage
	}

	/// Past the reset of [`limited`], with nothing sent.
	async fn stays_stopped(&self) {
		pause_for(4500).await;
		assert_eq!((self.runs(), self.nudges()), (1, 0), "{}", self.read("stdin.log"));
	}
}

#[tokio::test]
async fn a_chat_that_hit_its_plan_limit_goes_on_after_the_reset() {
	let stage = Stage::hits_a_limit(Some(3)).await;
	let goal = stage.goal().await;
	assert_eq!(goal.status, GoalStatus::Active);
	assert!(
		goal.resume_at_ms.is_some() && goal.note.contains("plan limit"),
		"{goal:?}"
	);
	assert_eq!(stage.kept_goal().await, Some(goal));
	stage.is_sent_back(1).await;
	assert_eq!(stage.goal().await.resume_at_ms, None);
}

#[tokio::test]
async fn a_limit_without_a_reset_time_stops_the_goal() {
	let stage = Stage::hits_a_limit(None).await;
	let goal = stage.goal().await;
	assert_eq!(goal.status, GoalStatus::Stuck);
	assert!(goal.note.contains("no time for its reset"), "{}", goal.note);
}

#[tokio::test]
async fn stop_during_the_wait_ends_it() {
	let stage = Stage::hits_a_limit(Some(3)).await;
	stage.coder.abort().await;
	stage.stays_stopped().await;
	assert_eq!(stage.status().await, GoalStatus::Paused);
}

#[tokio::test]
async fn removing_the_goal_ends_the_wait() {
	let stage = Stage::hits_a_limit(Some(3)).await;
	stage.coder.send("/goal stop".into(), Vec::new()).await.unwrap();
	stage.stays_stopped().await;
}

#[tokio::test]
async fn deleting_the_chat_ends_the_wait() {
	let stage = Stage::hits_a_limit(Some(3)).await;
	let (dir, id) = stage.file().await;
	stage.coder.delete_session(id.clone()).await.unwrap();
	pause_for(4500).await;
	assert_eq!(stage.runs(), 1);
	assert!(!dir.join(format!("{id}.jsonl")).exists());
}

#[tokio::test]
async fn the_wait_survives_a_restart() {
	let mut stage = Stage::hits_a_limit(Some(4)).await;
	stage.restart().await;
	stage.coder.resume_goals().await;
	stage.is_left_alone(0).await;
	stage.is_sent_back(1).await;
	assert!(!stage.read("stdin.log").contains(CUT_OFF));
}

// ── Coordinators and their workers (ADR 0188) ───────────────────

/// A coordinator and the worker it started, which is the stage's chat. The
/// coordinator is made to look busy, so that what it is told waits in its queue.
async fn fleet() -> (Stage, String) {
	let mut stage = Stage::new().await;
	let coordinator = stage.coder.new_session().await.unwrap().id;
	let (rt, folder) = stage.coder.state.runtime_for_session(&coordinator).await.unwrap();
	let dir = sessions_dir(&stage.coder.state.coder_sessions_dir, &folder);
	let header = {
		let mut session = rt.session.lock().await;
		session.session_dir = Some(dir.clone());
		session.header.cwd = folder.to_string();
		session.header.clone()
	};
	let asked = SessionRecord::User {
		text: "land it".into(),
		images: Vec::new(),
		from_coordinator: false,
	};
	sessions::append_record(&dir, &header, &asked).await.unwrap();
	rt.turn.lock().await.cancel = Some(CancellationToken::new());
	let sink = FolderEventSink::new(
		stage.coder.state.events.clone(),
		folder.to_string(),
		coordinator.clone(),
	);
	let args = json!({ "task": "ship it", "name": "ship", "worktree": false });
	let spawned = handle_spawn_worker(&stage.coder.state, &sink, "call-1", &args)
		.await
		.unwrap();
	stage.session_id = spawned["worker_id"].as_str().unwrap().to_owned();
	stage.take_up("Goal: ship it").await;
	stage.say(&[state_of("running"), json!({ "type": "system", "subtype": "init" })]);
	(stage, coordinator)
}

impl Stage {
	/// What waits for the coordinator, once it had time to arrive.
	async fn told(&self, coordinator: &str) -> Vec<String> {
		pause_for(600).await;
		let (rt, _) = self.coder.state.runtime_for_session(coordinator).await.unwrap();
		let session = rt.session.lock().await;
		session.pending_steers.iter().map(|steer| steer.text.clone()).collect()
	}

	/// The coordinator, with a goal of its own, reports it.
	async fn coordinator_reports(&self, coordinator: &str, status: &str) -> Result<Value, CoderError> {
		let (rt, folder) = self.coder.state.runtime_for_session(coordinator).await.unwrap();
		goals::restore(&rt, Some(Goal::new("land it")));
		let sink = FolderEventSink::new(
			self.coder.state.events.clone(),
			folder.to_string(),
			coordinator.to_owned(),
		);
		goals::report(&self.coder.state, &rt, &sink, &json!({ "status": status, "note": "x" })).await
	}

	async fn coordinator_aborts(&self, give_up: bool) {
		let args = json!({ "worker_id": self.session_id, "give_up": give_up });
		handle_abort_worker(&self.coder.state, &args).await.unwrap();
	}

	async fn coordinator_steers(&self, text: &str) {
		let args = json!({ "worker_id": self.session_id, "text": text });
		handle_steer_worker(&self.coder.state, &args).await.unwrap();
	}

	async fn ends_its_turn(&mut self) {
		self.say(&answers("Hm."));
		self.turn_ends().await;
		self.is_left_alone(self.nudges()).await;
	}
}

#[tokio::test]
async fn a_worker_started_by_a_coordinator_has_its_task_as_its_goal() {
	let (stage, _) = fleet().await;
	let goal = stage.goal().await;
	assert_eq!(
		(goal.text.as_str(), goal.status, goal.from_coordinator),
		("ship it", GoalStatus::Active, true)
	);
	assert_eq!(stage.kept_goal().await.unwrap().text, "ship it");
}

#[tokio::test]
async fn the_coordinator_is_told_once_how_the_goal_ended() {
	for (status, how) in [("done", "is done"), ("blocked", "is blocked")] {
		let (mut stage, coordinator) = fleet().await;
		stage
			.reports(json!({ "status": status, "note": "It is out." }))
			.await
			.unwrap();
		assert!(stage.told(&coordinator).await.is_empty(), "not before the turn ends");
		stage.ends_its_turn().await;
		let told = stage.told(&coordinator).await;
		assert_eq!(told.len(), 1, "{told:?}");
		assert!(told[0].contains(how) && told[0].contains("It is out."), "{told:?}");
	}
}

#[tokio::test]
async fn the_coordinator_is_told_once_of_a_worker_that_got_stuck() {
	let (mut stage, coordinator) = fleet().await;
	let tries = usize::from(MAX_EMPTY_TURNS);
	for time in 0..=tries {
		if time > 0 {
			assert!(stage.told(&coordinator).await.is_empty());
			stage.is_sent_back(time).await;
		}
		stage.say(&answers("Soon."));
		stage.turn_ends().await;
	}
	let told = stage.told(&coordinator).await;
	assert_eq!(told.len(), 1, "{told:?}");
	assert!(told[0].contains("is stuck"), "{told:?}");
}

#[tokio::test]
async fn the_users_stop_stays_the_users() {
	let (mut stage, coordinator) = fleet().await;
	stage.coder.abort_session(&stage.session_id).await;
	stage.ends_its_turn().await;
	let told = stage.told(&coordinator).await;
	assert_eq!(told.len(), 1, "{told:?}");
	assert!(told[0].contains("is paused"), "{told:?}");

	stage.coordinator_steers("go on").await;
	assert_eq!(stage.status().await, GoalStatus::Paused);
}

#[tokio::test]
async fn a_steer_after_the_coordinators_own_stop_goes_on_with_the_goal() {
	let (mut stage, coordinator) = fleet().await;
	stage.coordinator_aborts(false).await;
	stage.ends_its_turn().await;
	assert_eq!(stage.status().await, GoalStatus::Paused);
	assert!(stage.told(&coordinator).await.is_empty(), "it stopped it itself");

	stage.coordinator_steers("test it too").await;
	let goal = stage.goal().await;
	assert_eq!(goal.status, GoalStatus::Active);
	assert!(
		goal.text.contains("ship it") && goal.text.contains("test it too"),
		"{}",
		goal.text
	);
}

#[tokio::test]
async fn the_users_stop_after_the_coordinators_takes_it_over() {
	let (mut stage, coordinator) = fleet().await;
	stage.coordinator_aborts(false).await;
	stage.ends_its_turn().await;
	stage.coder.abort_session(&stage.session_id).await;
	assert_eq!(stage.told(&coordinator).await.len(), 1);
	stage.coordinator_steers("go on").await;
	assert_eq!(stage.status().await, GoalStatus::Paused);
}

#[tokio::test]
async fn done_is_refused_while_a_worker_is_not_finished_but_blocked_is_not() {
	let (stage, coordinator) = fleet().await;
	let refused = stage.coordinator_reports(&coordinator, "done").await.unwrap_err();
	let refused = refused.to_string();
	assert!(
		refused.contains(&stage.session_id) && refused.contains("still at work"),
		"{refused}"
	);
	assert!(refused.contains("give_up"), "{refused}");
	stage.coordinator_reports(&coordinator, "blocked").await.unwrap();
}

#[tokio::test]
async fn a_worker_that_is_given_up_disconnected_or_deleted_does_not_block() {
	for way in ["given up", "disconnected", "deleted"] {
		let (stage, coordinator) = fleet().await;
		match way {
			"given up" => stage.coordinator_aborts(true).await,
			"disconnected" => {
				stage.coder.disconnect_worker(&stage.session_id).await;
			}
			_ => stage.coder.delete_session(stage.session_id.clone()).await.unwrap(),
		}
		let reported = stage.coordinator_reports(&coordinator, "done").await;
		assert!(reported.is_ok(), "{way}: {reported:?}");
	}
}

#[tokio::test]
async fn a_coordinator_rests_while_its_worker_works_and_is_not_asked() {
	let (stage, coordinator) = fleet().await;
	let (rt, folder) = stage.coder.state.runtime_for_session(&coordinator).await.unwrap();
	rt.turn.lock().await.cancel = None;
	goals::restore(&rt, Some(Goal::new("land it")));
	let sink = FolderEventSink::new(stage.coder.state.events.clone(), folder.to_string(), coordinator);
	let next = goals::after_turn(&stage.coder.state, &rt, &sink).await;
	assert!(matches!(next, goals::Next::Wait));
	goals::follow(&stage.coder.state, &rt, &sink, next);
	// Past the time after which other work is asked about.
	pause_for(2500).await;
	assert_eq!(goals::of(&rt).map(|goal| (goal.asks, goal.nudges)), Some((0, 0)));
	assert!(rt.turn.lock().await.cancel.is_none());
}

#[tokio::test]
async fn after_a_restart_the_coordinator_loaded_first_still_counts_its_worker() {
	let (mut stage, coordinator) = fleet().await;
	stage.restart().await;
	stage.coder.open_session(coordinator.clone()).await.unwrap();
	let refused = stage.coordinator_reports(&coordinator, "done").await.unwrap_err();
	assert!(refused.to_string().contains(&stage.session_id), "{refused}");
}

#[tokio::test]
async fn after_a_restart_a_worker_loaded_first_still_tells_its_coordinator() {
	let (mut stage, coordinator) = fleet().await;
	stage.restart().await;
	stage.coder.open_session(stage.session_id.clone()).await.unwrap();
	stage.coder.abort_session(&stage.session_id).await;
	wait_for(
		&mut stage.events,
		|event| matches!(event, CoderEvent::UserMessage { text, .. } if text.contains("its goal is paused")),
	)
	.await;
	assert!(stage.coder.state.runtime_for_session(&coordinator).await.is_some());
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
