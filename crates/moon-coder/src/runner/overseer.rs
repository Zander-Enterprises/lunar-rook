//! Runs Canopy's overseer tools for a turn (ADR 0170), asking the owner
//! before a session is stopped or an issue is closed.

use std::sync::Arc;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{new_message_id, publish_needs_input, CoderState, FolderEventSink, SessionRuntime};
use crate::error::CoderError;
use crate::event::CoderEvent;
use crate::overseer::{self, SharedOverseer};
use crate::overseer_board;
use crate::prompts::{PromptOutcome, PromptResponse};
use moon_protocol::assistant::CanopyKind;

const CARD_PREFIX: &str = "canopy-stop:";
const QUESTION: &str = "stop";
const YES: &str = "yes";
const NO: &str = "no";

fn card(question: &str, yes: &str, no: &str) -> Value {
	json!({
		"questions": [{
			"id": QUESTION,
			"question": question,
			"options": [
				{ "id": YES, "label": yes },
				{ "id": NO, "label": no },
			],
		}],
	})
}

/// Only the owner's single, plain yes to this question counts.
fn is_yes(outcome: Option<&PromptOutcome>) -> bool {
	let Some(PromptOutcome::Answered(PromptResponse { answers })) = outcome else {
		return false;
	};
	let [answer] = answers.as_slice() else {
		return false;
	};
	answer.question_id == QUESTION && answer.free_text.trim().is_empty() && answer.selected == [YES]
}

async fn owner_says_yes(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	cancel: &CancellationToken,
	args: Value,
) -> Result<bool, CoderError> {
	let card_id = format!("{CARD_PREFIX}{}", new_message_id());
	rt.show_card(sink, &card_id, &args, CanopyKind::Question);
	let answer = rt.prompts.register(&card_id).await;
	publish_needs_input(state, rt, &args).await;
	let outcome = tokio::select! {
		biased;
		() = cancel.cancelled() => {
			rt.prompts.resolve(&card_id, PromptOutcome::Skipped).await;
			rt.close_card(&card_id);
			return Err(CoderError::Aborted);
		}
		outcome = answer => outcome.ok(),
	};
	let yes = is_yes(outcome.as_ref());
	rt.close_card(&card_id);
	sink.send(CoderEvent::ToolResult {
		id: card_id,
		result: json!({ "status": if yes { "answered" } else { "skipped" } }),
		is_error: false,
		duration_ms: None,
	});
	Ok(yes)
}

/// Runs `name` for the Canopy chat. A name that is not an overseer tool is
/// refused, whatever the model remembers from other chats.
pub(super) async fn dispatch(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	cancel: &CancellationToken,
	overseer_of_chat: &SharedOverseer,
	name: &str,
	args: &Value,
) -> Result<Value, CoderError> {
	if !overseer::is_tool(name) {
		return Err(CoderError::tool_failed(
			"canopy",
			format!("there is no tool `{name}` here: this chat only oversees sessions"),
		));
	}
	if name == overseer::STOP {
		let question = overseer::stop_question(overseer_of_chat.as_ref(), args).await?;
		let card = card(&question, "Stop it", "Keep it running");
		if !owner_says_yes(state, rt, sink, cancel, card).await? {
			return Err(CoderError::tool_failed(
				overseer::STOP,
				"not stopped: the owner did not say yes",
			));
		}
	}
	if let Some(question) = overseer_board::close_question(overseer_of_chat.as_ref(), name, args).await? {
		let card = card(&question, "Close it", "Keep it open");
		if !owner_says_yes(state, rt, sink, cancel, card).await? {
			return Err(CoderError::tool_failed(
				overseer_board::MOVE,
				"not closed: the owner did not say yes",
			));
		}
	}
	overseer::run(overseer_of_chat.as_ref(), name, args).await
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::prompts::QuestionAnswer;
	use moon_protocol::assistant::{BoardAsk, RookAction, RookWorkspace};

	fn answered(id: &str, selected: &[&str], text: &str) -> PromptOutcome {
		PromptOutcome::Answered(PromptResponse {
			answers: vec![QuestionAnswer {
				question_id: id.into(),
				selected: selected.iter().map(|s| (*s).to_owned()).collect(),
				free_text: text.into(),
			}],
		})
	}

	#[test]
	fn only_a_plain_yes_to_this_question_stops_a_session() {
		assert!(is_yes(Some(&answered(QUESTION, &[YES], ""))));
		assert!(!is_yes(Some(&answered(QUESTION, &[NO], ""))));
		assert!(!is_yes(Some(&answered(QUESTION, &[YES, NO], ""))));
		assert!(!is_yes(Some(&answered(QUESTION, &[YES], "wait"))));
		assert!(!is_yes(Some(&answered("other", &[YES], ""))));
		assert!(!is_yes(Some(&PromptOutcome::Skipped)));
		assert!(!is_yes(None));
	}

	/// Remembers what reached the workspace.
	#[derive(Default)]
	struct Seen(std::sync::Mutex<Vec<BoardAsk>>);

	#[async_trait::async_trait]
	impl crate::overseer::Overseer for Seen {
		async fn act(&self, action: RookAction) -> Result<Vec<RookWorkspace>, String> {
			let RookAction::Board { ask, .. } = action else {
				return Err("not the board".into());
			};
			self.0.lock().unwrap().push(ask);
			Ok(vec![RookWorkspace {
				id: "w".into(),
				name: "Work".into(),
				error: None,
				unanswered: false,
				sessions: Vec::new(),
				text: Some(r#"{"title":"Trees grow"}"#.into()),
				projects: Vec::new(),
				pull_requests: Vec::new(),
			}])
		}
	}

	#[tokio::test]
	async fn an_issue_is_closed_only_after_the_owners_yes() {
		let stage = crate::runner::job_tests::Stage::new().await;
		let (state, rt) = (stage.coder.state.clone(), stage.rt().await);
		let folder = rt.session.lock().await.header.cwd.clone();
		let sink = FolderEventSink::new(state.events.clone(), folder, stage.session_id.clone());
		for (choice, is_closed) in [(NO, false), (YES, true)] {
			let seen = Arc::new(Seen::default());
			let overseer: SharedOverseer = seen.clone();
			let cancel = CancellationToken::new();
			let args = json!({ "workspace": "w", "number": 7, "column": "done" });
			let closing = dispatch(&state, &rt, &sink, &cancel, &overseer, overseer_board::MOVE, &args);
			let answering = async {
				loop {
					let card = rt
						.open_cards
						.lock()
						.unwrap()
						.first()
						.map(|card| (card.id.clone(), card.args.clone()));
					if let Some((id, args)) = card {
						assert_eq!(args["questions"][0]["question"], "Close issue #7 \"Trees grow\"?");
						assert!(rt.prompts.resolve(&id, answered(QUESTION, &[choice], "")).await);
						return;
					}
					tokio::time::sleep(std::time::Duration::from_millis(5)).await;
				}
			};
			let (result, ()) = tokio::join!(closing, answering);
			assert_eq!(result.is_ok(), is_closed, "{result:?}");
			let moves = seen
				.0
				.lock()
				.unwrap()
				.iter()
				.filter(|ask| matches!(ask, BoardAsk::Move { .. }))
				.count();
			assert_eq!(moves, usize::from(is_closed));
		}
	}
}
