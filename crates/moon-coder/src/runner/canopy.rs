// Lists what agents ask the owner and answers it for Canopy, through the
// same prompt registry the IDE's own cards answer through (ADR 0171).
use super::{pull_requests, review_card, CoderHandle, OpenCard, PromptOutcome, PromptResponse, QuestionAnswer};
use moon_protocol::assistant::{CanopyAnswer, CanopyCard, CanopyKind, CanopyOption, CanopyQuestion};
use serde_json::Value;
use std::collections::HashSet;

/// Why Canopy's answer was not given: a stale or foreign request, or an
/// answer the card never offered.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
	NotOpen,
	NotOffered(&'static str),
}

impl std::fmt::Display for Refusal {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Refusal::NotOpen => f.write_str("This request is no longer pending."),
			Refusal::NotOffered(why) => write!(f, "The card does not offer that answer: {why}."),
		}
	}
}

impl OpenCard {
	/// The card's questions as the IDE shows them, or `None` for a card that
	/// is not shaped like a question: Canopy never guesses at one.
	fn questions(&self) -> Option<Vec<CanopyQuestion>> {
		let questions = self.args["questions"].as_array()?;
		if questions.is_empty() {
			return None;
		}
		questions.iter().map(question_of).collect()
	}

	/// An answer made only of what the card offers. Checked before anything
	/// is resolved, so a refused answer leaves the card open for the IDE.
	fn response(&self, answers: &[CanopyAnswer]) -> Result<PromptResponse, Refusal> {
		let questions = self.questions().ok_or(Refusal::NotOpen)?;
		if answers.is_empty() {
			return Err(Refusal::NotOffered("nothing was chosen"));
		}
		let mut answered = HashSet::new();
		let mut given = Vec::new();
		for answer in answers {
			let question = questions
				.iter()
				.find(|question| question.id == answer.question_id)
				.ok_or(Refusal::NotOffered("no such question"))?;
			if !answered.insert(question.id.as_str()) {
				return Err(Refusal::NotOffered("a question answered twice"));
			}
			let free_text = answer.free_text.trim();
			if answer.selected.is_empty() && free_text.is_empty() {
				return Err(Refusal::NotOffered("nothing was chosen"));
			}
			// Typed text on a permission is not a yes; only a question takes it.
			if !free_text.is_empty() && self.kind != CanopyKind::Question {
				return Err(Refusal::NotOffered("typed text on a permission"));
			}
			if answer.selected.len() > 1 && !question.allow_multiple {
				return Err(Refusal::NotOffered("several choices for one"));
			}
			let mut picked = HashSet::new();
			for id in &answer.selected {
				if !question.options.iter().any(|option| option.id == *id) {
					return Err(Refusal::NotOffered("no such option"));
				}
				if !picked.insert(id) {
					return Err(Refusal::NotOffered("an option picked twice"));
				}
			}
			given.push(QuestionAnswer {
				question_id: answer.question_id.clone(),
				selected: answer.selected.clone(),
				free_text: free_text.to_owned(),
			});
		}
		Ok(PromptResponse { answers: given })
	}
}

fn question_of(question: &Value) -> Option<CanopyQuestion> {
	let id = question["id"].as_str().filter(|id| !id.is_empty())?;
	let text = question["question"].as_str().filter(|text| !text.trim().is_empty())?;
	let options = question["options"].as_array().filter(|options| !options.is_empty())?;
	let options = options.iter().map(option_of).collect::<Option<Vec<_>>>()?;
	Some(CanopyQuestion {
		id: id.to_owned(),
		question: text.to_owned(),
		options,
		allow_multiple: question["allow_multiple"].as_bool().unwrap_or(false),
	})
}

fn option_of(option: &Value) -> Option<CanopyOption> {
	let id = option["id"].as_str().filter(|id| !id.is_empty())?;
	Some(CanopyOption {
		id: id.to_owned(),
		label: option["label"].as_str().unwrap_or(id).to_owned(),
	})
}

impl CoderHandle {
	/// Every card an agent has open, including background workers, scratch
	/// sessions and worktrees, without opening a session or replaying its
	/// chat history.
	pub async fn canopy_cards(&self) -> Vec<CanopyCard> {
		let workspace = self.workspace_id().await;
		let by_folder = self.state.sessions_by_folder.read().await;
		let folders: Vec<_> = by_folder
			.iter()
			.map(|(path, folder)| (path.clone(), folder.clone()))
			.collect();
		drop(by_folder);
		let mut pending = Vec::new();
		for (project, folder) in folders {
			let runtimes = folder.runtimes.read().await.clone();
			for (session, runtime) in runtimes {
				let cards = runtime.open_cards.lock().map(|cards| cards.clone()).unwrap_or_default();
				for card in cards {
					let Some(questions) = card.questions() else {
						continue;
					};
					if !runtime.prompts.holds(&card.id).await {
						continue;
					}
					let (title, reviewed) = {
						let chat = runtime.session.lock().await;
						let reviewed = chat.header.review.as_ref().map(|review| review.url.clone());
						(chat.header.title.clone(), reviewed)
					};
					// A reviewer's other cards, such as a permission, are no Merge card.
					let pull_request = reviewed
						.filter(|_| review_card::is_card(&card.id))
						.map(|url| pull_requests::address_of(&project, &url));
					pending.push(CanopyCard {
						workspace: workspace.clone(),
						workspace_name: workspace.clone(),
						session: session.clone(),
						title,
						kind: card.kind,
						questions,
						call_id: card.id,
						started_at_ms: card.started_at_ms,
						pull_request,
					});
				}
			}
		}
		pending
	}

	/// Answer one open card of this workspace the way the IDE's panel does:
	/// by resolving its parked prompt. The first answer wins, so one from the
	/// IDE or an earlier click finds nothing to resolve.
	pub async fn canopy_decide(
		&self,
		workspace: &str,
		session: &str,
		call_id: &str,
		answers: &[CanopyAnswer],
	) -> Result<(), Refusal> {
		if workspace != self.workspace_id().await {
			return Err(Refusal::NotOpen);
		}
		let (runtime, _) = self.state.runtime_for_session(session).await.ok_or(Refusal::NotOpen)?;
		let card = runtime
			.open_cards
			.lock()
			.ok()
			.and_then(|cards| cards.iter().find(|card| card.id == call_id).cloned())
			.ok_or(Refusal::NotOpen)?;
		let response = card.response(answers)?;
		if runtime
			.prompts
			.resolve(call_id, PromptOutcome::Answered(response))
			.await
		{
			return Ok(());
		}
		Err(Refusal::NotOpen)
	}
}

#[cfg(test)]
mod tests;
