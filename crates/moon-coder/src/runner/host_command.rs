//! Asks the owner before a command runs on the host (ADR 0142). The question
//! is shown as an `ask_user` card, so the panel and the phone companion can
//! answer it with what they already have, but it is the gate's own question:
//! the model never sees it, and only the owner's own yes counts.

use std::sync::Arc;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{current_time_ms, publish_needs_input, CoderState, FolderEventSink, SessionRuntime};
use crate::error::CoderError;
use crate::event::CoderEvent;
use crate::prompts::{PromptOutcome, PromptResponse};
use crate::tools::{AskHostCommand, HostAsker, HostQuestion};

/// How a host-command card's id starts. A prompt with this id is the
/// owner's to answer: no agent may answer it for them.
pub(crate) const CARD_PREFIX: &str = "host-command:";

/// The id of the one question on the card, and of its two answers.
const QUESTION: &str = "run";
const YES: &str = "yes";
const NO: &str = "no";

/// `true` when a parked prompt is a host-command card.
pub(crate) fn is_host_command_card(call_id: &str) -> bool {
	call_id.starts_with(CARD_PREFIX)
}

/// The asker for one session: its cards go to that session's panel.
pub(crate) fn owner_asker(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink) -> HostAsker {
	HostAsker::new(Arc::new(OwnerAsker {
		state: state.clone(),
		rt: rt.clone(),
		sink: sink.clone(),
	}))
}

struct OwnerAsker {
	state: Arc<CoderState>,
	rt: Arc<SessionRuntime>,
	sink: FolderEventSink,
}

#[async_trait::async_trait]
impl AskHostCommand for OwnerAsker {
	async fn ask(
		&self,
		tool: &str,
		tool_call_id: &str,
		question: HostQuestion<'_>,
		cancel: &CancellationToken,
	) -> Result<bool, CoderError> {
		let card_id = format!("{CARD_PREFIX}{tool_call_id}");
		let args = card(tool, question);
		self.sink.send(CoderEvent::ToolCall {
			id: card_id.clone(),
			name: "ask_user".to_owned(),
			args: args.clone(),
			started_at_ms: Some(current_time_ms()),
		});
		let answer = self.rt.prompts.register(&card_id).await;
		publish_needs_input(&self.state, &self.rt, &args).await;
		let outcome = tokio::select! {
			biased;
			() = cancel.cancelled() => {
				// Take the parked sender away, so a late answer finds nothing.
				self.rt.prompts.resolve(&card_id, PromptOutcome::Skipped).await;
				self.settle(&card_id, false);
				return Err(CoderError::Aborted);
			}
			outcome = answer => outcome.ok(),
		};
		let yes = owner_said_yes(outcome.as_ref());
		self.settle(&card_id, yes);
		Ok(yes)
	}
}

impl OwnerAsker {
	/// Closes the card in the panel with what was decided.
	fn settle(&self, card_id: &str, yes: bool) {
		self.sink.send(CoderEvent::ToolResult {
			id: card_id.to_owned(),
			result: json!({ "status": if yes { "answered" } else { "skipped" }, "ran": yes }),
			is_error: false,
			duration_ms: None,
		});
	}
}

/// The card: one question, the whole command or path, and two answers.
fn card(tool: &str, question: HostQuestion<'_>) -> Value {
	let (asked, yes, no) = match question {
		HostQuestion::Command(command) => (
			format!("Run this on your PC, outside the workspace container? ({tool})\n\n{command}"),
			"Run it",
			"Don't run it",
		),
		HostQuestion::Write(path) => (
			format!("Write this file on your PC, outside the project? ({tool})\n\n{path}"),
			"Write it",
			"Don't write it",
		),
		HostQuestion::AgentFile(path) => (
			format!("Let the agent change this file? Agents take their instructions or settings from it. ({tool})\n\n{path}"),
			"Change it",
			"Don't change it",
		),
	};
	json!({
		"questions": [{
			"id": QUESTION,
			"question": asked,
			"options": [
				{ "id": YES, "label": yes },
				{ "id": NO, "label": no },
			],
		}],
	})
}

/// Only one answer is a yes: the card's own question, answered with "yes"
/// alone and nothing typed. A skipped card, a lost one, both boxes ticked or
/// any typed text are a no, since none of them is plainly a yes to this
/// command.
fn owner_said_yes(outcome: Option<&PromptOutcome>) -> bool {
	let Some(PromptOutcome::Answered(PromptResponse { answers })) = outcome else {
		return false;
	};
	let [answer] = answers.as_slice() else {
		return false;
	};
	let picked_yes_alone = answer.selected.len() == 1 && answer.selected[0] == YES;
	answer.question_id == QUESTION && picked_yes_alone && answer.free_text.trim().is_empty()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::prompts::QuestionAnswer;

	fn answered(question_id: &str, selected: &[&str], free_text: &str) -> PromptOutcome {
		PromptOutcome::Answered(PromptResponse {
			answers: vec![QuestionAnswer {
				question_id: question_id.to_owned(),
				selected: selected.iter().map(|id| (*id).to_owned()).collect(),
				free_text: free_text.to_owned(),
			}],
		})
	}

	#[test]
	fn a_plain_yes_is_a_yes() {
		assert!(owner_said_yes(Some(&answered(QUESTION, &[YES], ""))));
		assert!(owner_said_yes(Some(&answered(QUESTION, &[YES], "  "))));
	}

	// Each case differs from the plain yes in one thing only, so each
	// condition is shown to decide the answer by itself.
	#[test]
	fn anything_but_a_plain_yes_is_a_no() {
		assert!(!owner_said_yes(None), "a lost card");
		assert!(!owner_said_yes(Some(&PromptOutcome::Skipped)), "a skipped card");
		assert!(!owner_said_yes(Some(&answered(QUESTION, &[NO], ""))), "a no");
		assert!(!owner_said_yes(Some(&answered(QUESTION, &[], ""))), "nothing picked");
		assert!(
			!owner_said_yes(Some(&answered(QUESTION, &[YES, NO], ""))),
			"both picked"
		);
		assert!(
			!owner_said_yes(Some(&answered(QUESTION, &[YES], "but only once"))),
			"typed text"
		);
		assert!(
			!owner_said_yes(Some(&answered("other", &[YES], ""))),
			"another question"
		);
		let none = PromptOutcome::Answered(PromptResponse { answers: Vec::new() });
		assert!(!owner_said_yes(Some(&none)), "no answers");
		let PromptOutcome::Answered(mut two) = answered(QUESTION, &[YES], "") else {
			unreachable!()
		};
		two.answers.push(two.answers[0].clone());
		assert!(!owner_said_yes(Some(&PromptOutcome::Answered(two))), "two answers");
	}

	#[test]
	fn the_card_shows_the_whole_command_and_two_answers() {
		let command = "x".repeat(5000);
		let card = card("bash", HostQuestion::Command(&command));
		let question = card.pointer("/questions/0/question").and_then(Value::as_str).unwrap();
		assert!(question.contains(&command));
		assert_eq!(card.pointer("/questions/0/options/0/id"), Some(&json!(YES)));
		assert_eq!(card.pointer("/questions/0/options/1/id"), Some(&json!(NO)));
		assert_eq!(
			card
				.pointer("/questions/0/options")
				.and_then(Value::as_array)
				.map(Vec::len),
			Some(2)
		);
	}

	#[test]
	fn a_write_card_shows_the_whole_path_and_asks_about_writing() {
		let card = card("write_file", HostQuestion::Write("/home/someone/notes/a.txt"));
		let question = card.pointer("/questions/0/question").and_then(Value::as_str).unwrap();
		assert!(question.contains("/home/someone/notes/a.txt"));
		assert!(question.starts_with("Write this file"));
		assert_eq!(card.pointer("/questions/0/options/0/id"), Some(&json!(YES)));
		assert_eq!(card.pointer("/questions/0/options/1/id"), Some(&json!(NO)));
	}

	#[test]
	fn an_agent_file_card_says_what_the_file_is() {
		let card = card("edit_file", HostQuestion::AgentFile("/p/AGENTS.md"));
		let question = card.pointer("/questions/0/question").and_then(Value::as_str).unwrap();
		assert!(question.contains("/p/AGENTS.md"));
		assert!(question.contains("instructions or settings"));
		assert_eq!(card.pointer("/questions/0/options/0/id"), Some(&json!(YES)));
	}

	#[test]
	fn only_ids_with_the_prefix_are_host_command_cards() {
		assert!(is_host_command_card("host-command:call_1"));
		assert!(!is_host_command_card("call_1"));
	}
}
