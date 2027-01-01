//! A turn whose `claude` goes silent ends, and one that works is left alone
//! (ADR 0202). `claude` is the stand-in of the job tests.

use serde_json::{json, Value};

use super::super::job_tests::{answers, state_of, Stage};
use super::*;
use crate::event::CoderEvent;
use crate::prompts::{PromptResponse, QuestionAnswer};

const SHORT: Duration = Duration::from_millis(500);
/// Longer than any test waits.
const LONG: Duration = Duration::from_secs(600);
const ALL_LONG: Patience = Patience {
	thinking: LONG,
	in_a_tool: LONG,
	answered: LONG,
};

/// A turn at work that then hears `messages`. The limits count from there, so
/// that a slow start of the stand-in is not taken for silence.
async fn working_with(patience: Patience, messages: &[Value]) -> Stage {
	let stage = Stage::new().await;
	stage.start_turn().await;
	assert!(stage.coder.state.patience.set(patience).is_ok());
	stage.say(&[state_of("running")]);
	stage.say(messages);
	stage
}

fn calls_a_tool() -> Value {
	let call = json!({ "type": "tool_use", "id": "t1", "name": "WebFetch", "input": { "url": "https://example.com" } });
	json!({ "type": "assistant", "message": { "id": "m1", "content": [call] } })
}

fn tool_ends() -> Value {
	let result = json!({ "type": "tool_result", "tool_use_id": "t1", "content": "a page" });
	json!({ "type": "user", "message": { "content": [result] } })
}

/// An answer without the word that Claude rests, which is the last of them.
fn answers_without_rest(text: &str) -> Vec<Value> {
	let mut messages = answers(text);
	messages.pop();
	messages
}

fn is_stopped(seen: &[CoderEvent]) -> bool {
	matches!(seen.last(), Some(CoderEvent::Error { message }) if message.contains("Claude Code said nothing"))
}

fn is_complete(seen: &[CoderEvent]) -> bool {
	matches!(seen.last(), Some(CoderEvent::TurnComplete))
}

/// Well past the short limit.
async fn a_while() {
	tokio::time::sleep(SHORT * 4).await;
}

async fn still_runs(stage: &Stage) -> bool {
	stage.rt().await.turn.lock().await.cancel.is_some()
}

#[tokio::test]
async fn a_silent_turn_is_stopped_and_the_chat_goes_on_with_the_next_message() {
	let mut stage = working_with(
		Patience {
			// The second turn's start has to fit in it too.
			thinking: Duration::from_secs(3),
			..ALL_LONG
		},
		&[],
	)
	.await;
	let seen = stage.turn_ends().await;
	assert!(is_stopped(&seen), "{seen:?}");
	let snapshot = stage.coder.observe_session(&stage.session_id).await.unwrap();
	assert!(!snapshot.running, "nobody is told that it still works");
	assert_eq!(stage.read("ends.log").trim(), "ended", "the silent claude is gone");

	stage.coder.send("go on".into(), Vec::new()).await.unwrap();
	stage.take_up("go on").await;
	// Sent again, since it never got an answer.
	stage.take_up("run the tests").await;
	stage.say(&answers("Here again."));
	let seen = stage.turn_ends().await;
	assert!(is_complete(&seen), "{seen:?}");
}

#[tokio::test]
async fn a_tool_may_be_silent_for_longer() {
	let mut stage = working_with(
		Patience {
			thinking: SHORT,
			..ALL_LONG
		},
		&[calls_a_tool()],
	)
	.await;
	a_while().await;
	assert!(still_runs(&stage).await);
	let mut messages = vec![tool_ends()];
	messages.extend(answers("Read it."));
	stage.say(&messages);
	let seen = stage.turn_ends().await;
	assert!(is_complete(&seen), "{seen:?}");
}

#[tokio::test]
async fn after_its_tool_ended_a_turn_has_the_usual_time() {
	let mut stage = working_with(
		Patience {
			thinking: SHORT,
			..ALL_LONG
		},
		&[calls_a_tool(), tool_ends()],
	)
	.await;
	let seen = stage.turn_ends().await;
	assert!(is_stopped(&seen), "{seen:?}");
}

#[tokio::test]
async fn a_tool_that_never_ends_is_stopped_too() {
	let mut stage = working_with(
		Patience {
			in_a_tool: SHORT,
			..ALL_LONG
		},
		&[calls_a_tool()],
	)
	.await;
	let seen = stage.turn_ends().await;
	assert!(is_stopped(&seen), "{seen:?}");
}

#[tokio::test]
async fn a_finished_answer_ends_the_turn_though_claude_never_says_it_rests() {
	let mut stage = working_with(
		Patience {
			answered: SHORT,
			..ALL_LONG
		},
		&answers_without_rest("All fixed."),
	)
	.await;
	let seen = stage.turn_ends().await;
	assert!(is_complete(&seen), "it did its work, so this is no error: {seen:?}");
}

#[tokio::test]
async fn work_after_an_answer_is_not_cut_off() {
	let mut messages = answers_without_rest("First part.");
	messages.push(calls_a_tool());
	let mut stage = working_with(
		Patience {
			answered: SHORT,
			..ALL_LONG
		},
		&messages,
	)
	.await;
	a_while().await;
	assert!(still_runs(&stage).await);
	let mut messages = vec![tool_ends()];
	messages.extend(answers("Second part."));
	stage.say(&messages);
	let seen = stage.turn_ends().await;
	assert!(is_complete(&seen), "{seen:?}");
}

#[tokio::test]
async fn a_message_claude_has_not_taken_up_is_not_passed_over() {
	let mut stage = Stage::new().await;
	let patience = Patience {
		answered: SHORT,
		..ALL_LONG
	};
	assert!(stage.coder.state.patience.set(patience).is_ok());
	stage.coder.send("run the tests".into(), Vec::new()).await.unwrap();
	stage.hears("run the tests").await;
	stage.say(&[state_of("running")]);
	stage.say(&answers_without_rest("An answer to something else."));
	a_while().await;
	assert!(still_runs(&stage).await);
	stage.take_up("run the tests").await;
	stage.say(&answers("Green."));
	let seen = stage.turn_ends().await;
	assert!(is_complete(&seen), "{seen:?}");
}

#[tokio::test]
async fn a_question_waits_for_the_user_as_long_as_it_takes() {
	let request =
		json!({ "subtype": "can_use_tool", "tool_name": "WebFetch", "input": { "url": "https://example.com" } });
	let asks = json!({ "type": "control_request", "request_id": "r1", "request": request });
	let all_short = Patience {
		thinking: SHORT,
		in_a_tool: SHORT,
		answered: SHORT,
	};
	let mut stage = working_with(all_short, &[asks]).await;
	let card = loop {
		let event = stage.events.recv().await.unwrap().event;
		match event {
			CoderEvent::ToolCall { id, name, .. } if name == "ask_user" => break id,
			CoderEvent::Error { message } => panic!("stopped before the card: {message}"),
			_ => {}
		}
	};
	a_while().await;
	assert!(still_runs(&stage).await, "it waits for the user, not for Claude");

	let no = PromptResponse {
		answers: vec![QuestionAnswer {
			question_id: "permission".into(),
			selected: vec!["deny".into()],
			free_text: String::new(),
		}],
	};
	assert!(stage.coder.respond_to_prompt(&card, no).await);
	// The limit starts anew with the answer, and Claude stays silent.
	let seen = stage.turn_ends().await;
	assert!(is_stopped(&seen), "{seen:?}");
}
