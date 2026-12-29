//! Runs Canopy's overseer tools for a turn (ADR 0170), asking the owner
//! before a session is stopped.

use std::sync::Arc;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{new_message_id, publish_needs_input, CoderState, FolderEventSink, SessionRuntime};
use crate::error::CoderError;
use crate::event::CoderEvent;
use crate::overseer::{self, SharedOverseer};
use crate::prompts::{PromptOutcome, PromptResponse};
use moon_protocol::assistant::CanopyKind;

const CARD_PREFIX: &str = "canopy-stop:";
const QUESTION: &str = "stop";
const YES: &str = "yes";
const NO: &str = "no";

fn card(question: &str) -> Value {
	json!({
		"questions": [{
			"id": QUESTION,
			"question": question,
			"options": [
				{ "id": YES, "label": "Stop it" },
				{ "id": NO, "label": "Keep it running" },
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

async fn owner_says_stop(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	cancel: &CancellationToken,
	question: &str,
) -> Result<bool, CoderError> {
	let card_id = format!("{CARD_PREFIX}{}", new_message_id());
	let args = card(question);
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
		if !owner_says_stop(state, rt, sink, cancel, &question).await? {
			return Err(CoderError::tool_failed(
				overseer::STOP,
				"not stopped: the owner did not say yes",
			));
		}
	}
	overseer::run(overseer_of_chat.as_ref(), name, args).await
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::prompts::QuestionAnswer;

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
}
