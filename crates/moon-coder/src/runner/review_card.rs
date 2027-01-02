//! The card a review ends with: Merge, send the findings back, or not now. Rook
//! merges, and only on the owner's answer to this card (ADR 0201).

use super::*;
use crate::prompts::{PromptOutcome, PromptResponse};
use crate::sessions::ReviewOf;

/// The tool a reviewer ends with.
pub(crate) const TOOL: &str = "finish_review";

/// Marks the card as the owner's alone to answer.
const CARD_PREFIX: &str = "review-merge:";

const QUESTION: &str = "review";
const MERGE: &str = "merge";
const FINDINGS: &str = "findings";
const NOT_NOW: &str = "not_now";

/// How much of the findings the card shows.
const SHOWN: usize = 4000;

pub(crate) fn definition() -> crate::inference::ToolDefinition {
	crate::inference::ToolDefinition::function(
		TOOL,
		"End your review. The user gets a card with your verdict and findings and decides there whether the pull request is merged; you cannot merge it. Call once, when the review is done. It answers when the user has.",
		json!({
			"type": "object",
			"properties": {
				"verdict": { "type": "string", "enum": ["ready", "changes_needed"] },
				"findings": { "type": "string", "description": "Short: what is wrong, most serious first, each with its file. `None.` when nothing is." }
			},
			"required": ["verdict", "findings"]
		}),
	)
}

pub(super) fn is_card(call_id: &str) -> bool {
	call_id.starts_with(CARD_PREFIX)
}

#[derive(serde::Deserialize)]
struct Verdict {
	verdict: String,
	findings: String,
}

#[derive(Debug, PartialEq)]
enum Choice {
	Merge,
	SendFindings,
	NotNow,
}

/// Anything but one of the card's own options, picked alone and with nothing
/// typed, is "not now".
fn owners_choice(outcome: Option<&PromptOutcome>) -> Choice {
	let Some(PromptOutcome::Answered(PromptResponse { answers })) = outcome else {
		return Choice::NotNow;
	};
	let [answer] = answers.as_slice() else {
		return Choice::NotNow;
	};
	if answer.question_id != QUESTION || !answer.free_text.trim().is_empty() {
		return Choice::NotNow;
	}
	match answer.selected.as_slice() {
		[picked] if picked == MERGE => Choice::Merge,
		[picked] if picked == FINDINGS => Choice::SendFindings,
		_ => Choice::NotNow,
	}
}

/// Keeps the commit this turn of a reviewer reads, for its verdict to be about.
pub(super) async fn note_turn_start(rt: &SessionRuntime) {
	let session = rt.session.lock().await;
	let head = session.header.review.as_ref().map(|review| review.head.clone());
	*rt.turn_review_head.lock().unwrap_or_else(|err| err.into_inner()) = head;
}

/// Raises the card, waits for the owner, and does what they chose.
pub(super) async fn finish(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	cancel: &CancellationToken,
	call_id: &str,
	args: &Value,
) -> Result<Value, CoderError> {
	let parsed: Verdict =
		serde_json::from_value(args.clone()).map_err(|err| CoderError::invalid_args(TOOL, err.to_string()))?;
	// Which pull request and commit is Rook's record, never the model's word.
	let Some(review) = rt.session.lock().await.header.review.clone() else {
		return Err(CoderError::invalid_args(TOOL, "this chat reviews no pull request"));
	};
	let read = rt
		.turn_review_head
		.lock()
		.unwrap_or_else(|err| err.into_inner())
		.clone();
	if read.as_deref() != Some(review.head.as_str()) {
		return Err(CoderError::tool_failed(
			TOOL,
			format!(
				"the commit under review changed to {} after this turn began, so this verdict is not about it. Review that \
				 commit, then call again in your next turn.",
				review.head
			),
		));
	}
	let findings: String = parsed.findings.chars().take(SHOWN).collect();
	let verdict = match parsed.verdict.as_str() {
		"ready" => "ready to merge",
		_ => "changes needed",
	};
	let short = review.head.get(..8).unwrap_or(&review.head);
	let card = json!({ "questions": [{
		"id": QUESTION,
		"question": format!("Merge {}?\n\nReviewed commit: {short}. The reviewer says: {verdict}.\n\n{findings}", review.url),
		"options": [
			{ "id": MERGE, "label": "Merge" },
			{ "id": FINDINGS, "label": "Send the findings to the author" },
			{ "id": NOT_NOW, "label": "Not now" },
		],
	}] });
	// A model may number its calls anew each turn; an old answer must not fit.
	let card_id = format!("{CARD_PREFIX}{call_id}:{}", new_message_id());
	rt.show_card(sink, &card_id, &card, CanopyKind::Question);
	let answer = rt.prompts.register(&card_id).await;
	publish_needs_input(state, rt, &card).await;
	let outcome = tokio::select! {
		biased;
		() = cancel.cancelled() => {
			rt.prompts.resolve(&card_id, PromptOutcome::Skipped).await;
			settle(rt, sink, &card_id, None);
			return Err(CoderError::Aborted);
		}
		outcome = answer => outcome.ok(),
	};
	let choice = owners_choice(outcome.as_ref());
	let picked = match (&choice, &outcome) {
		(Choice::Merge, _) => Some(MERGE),
		(Choice::SendFindings, _) => Some(FINDINGS),
		(Choice::NotNow, Some(PromptOutcome::Answered(_))) => Some(NOT_NOW),
		(Choice::NotNow, _) => None,
	};
	settle(rt, sink, &card_id, picked);
	match choice {
		Choice::NotNow => Ok(json!({ "status": "not_merged", "note": "The user did not merge. End your turn." })),
		Choice::Merge => {
			// A look at the queue that comes meanwhile waits, and finds it merged.
			let address = pull_requests::address_of(Utf8Path::new(&sink.folder), &review.url);
			state.pulls.merging(&address, merge(state, sink, &review)).await?;
			if let Some((author, _)) = state.runtime_for_session(&review.author).await {
				pr_cleanup::forget_pull_request(&author, &review.url).await;
			}
			Ok(json!({ "status": "merged", "note": "Merged. End your turn." }))
		}
		Choice::SendFindings => send_findings(state, &review, &parsed.findings).await,
	}
}

/// Closes the card in the panel, showing the answer taken.
fn settle(rt: &SessionRuntime, sink: &FolderEventSink, card_id: &str, picked: Option<&str>) {
	rt.close_card(card_id);
	let result = match picked {
		Some(id) => json!({
			"status": "answered",
			"answers": [{ "question_id": QUESTION, "selected": [id], "free_text": "" }],
		}),
		None => json!({ "status": "skipped" }),
	};
	sink.send(CoderEvent::ToolResult {
		id: card_id.to_owned(),
		result,
		is_error: false,
		duration_ms: None,
	});
}

async fn merge(state: &CoderState, sink: &FolderEventSink, review: &ReviewOf) -> Result<(), CoderError> {
	let project = Utf8Path::new(&sink.folder);
	// Tests never reach a forge.
	#[cfg(test)]
	let merged = {
		let _ = project;
		match state.test_merge.get() {
			Some(merge) => merge(&review.url, &review.head),
			None => Err("this test has no forge".to_owned()),
		}
	};
	#[cfg(not(test))]
	let merged = {
		let _ = state;
		moon_core::review_merge::merge(project, &review.url, &review.head, "forgejo-api").await
	};
	merged.map_err(|why| {
		CoderError::tool_failed(
			TOOL,
			format!(
				"{} was not merged and stays open: {why}. Tell the user that.",
				review.url
			),
		)
	})
}

async fn send_findings(state: &Arc<CoderState>, review: &ReviewOf, findings: &str) -> Result<Value, CoderError> {
	let text = format!(
		"The user sent you the findings of the review of {} at commit {}. Check each one, fix what holds, then commit and \
		 push to the pull request's branch.\n\n{findings}",
		review.url, review.head
	);
	let handle = CoderHandle { state: state.clone() };
	handle.mount_session_anywhere(&review.author).await?;
	handle.send_to(&review.author, text, Vec::new()).await?;
	Ok(json!({ "status": "sent_to_author", "note": "End your turn. You will be asked to look again after a push." }))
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
	fn only_the_cards_own_option_picked_alone_does_anything() {
		let choice = |outcome: PromptOutcome| owners_choice(Some(&outcome));
		assert_eq!(choice(answered(QUESTION, &[MERGE], "")), Choice::Merge);
		assert_eq!(choice(answered(QUESTION, &[FINDINGS], "")), Choice::SendFindings);
		for outcome in [
			answered(QUESTION, &[NOT_NOW], ""),
			answered("other", &[MERGE], ""),
			answered(QUESTION, &[MERGE], "but wait"),
			answered(QUESTION, &[], "merge"),
			answered(QUESTION, &[MERGE, FINDINGS], ""),
			answered(QUESTION, &["yes"], ""),
			PromptOutcome::Answered(PromptResponse { answers: Vec::new() }),
			PromptOutcome::Skipped,
		] {
			assert_eq!(choice(outcome), Choice::NotNow);
		}
		assert_eq!(owners_choice(None), Choice::NotNow);
	}
}
