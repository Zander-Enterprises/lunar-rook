// Only live, owner-only permission cards are eligible for Canopy.
use super::{CanopyAccess, CoderHandle, OpenCard, PromptOutcome, PromptResponse, QuestionAnswer};
use moon_protocol::assistant::CanopyCard;

impl OpenCard {
	// The host gate and Claude use different option IDs. Never forward a
	// model question, free text or a session-wide grant from the popup.
	fn permission(&self, allow: bool) -> Option<(&str, QuestionAnswer)> {
		let [question] = self.args["questions"].as_array()?.as_slice() else {
			return None;
		};
		let id = question["id"].as_str()?;
		let (yes, no) = match (self.access, id) {
			(CanopyAccess::HostOnce, "run") => ("yes", "no"),
			(CanopyAccess::ClaudeOnce, "permission") => ("once", "deny"),
			_ => return None,
		};
		let text = question["question"].as_str()?;
		let options = question["options"].as_array()?;
		if text.trim().is_empty()
			|| ![yes, no]
				.iter()
				.all(|id| options.iter().any(|option| option["id"] == *id))
		{
			return None;
		}
		let picked = if allow { yes } else { no };
		Some((
			text,
			QuestionAnswer {
				question_id: id.to_owned(),
				selected: vec![picked.to_owned()],
				free_text: String::new(),
			},
		))
	}
}

impl CoderHandle {
	/// Include background workers, scratch sessions and worktrees, without
	/// opening a session or replaying its chat history.
	pub async fn canopy_cards(&self) -> Vec<CanopyCard> {
		let workspace = self.workspace_id().await;
		let folders: Vec<_> = self.state.sessions_by_folder.read().await.values().cloned().collect();
		let mut pending = Vec::new();
		for folder in folders {
			let runtimes = folder.runtimes.read().await.clone();
			for (session, runtime) in runtimes {
				let cards = runtime.open_cards.lock().map(|cards| cards.clone()).unwrap_or_default();
				for card in cards {
					let Some((action, _)) = card.permission(true) else {
						continue;
					};
					if !runtime.prompts.holds(&card.id).await {
						continue;
					}
					pending.push(CanopyCard {
						workspace: workspace.clone(),
						workspace_name: workspace.clone(),
						session: session.clone(),
						title: runtime.session.lock().await.header.title.clone(),
						action: action.to_owned(),
						call_id: card.id,
						started_at_ms: card.started_at_ms,
					});
				}
			}
		}
		pending
	}

	/// Resolve only the original session's oneshot. An answer from the IDE
	/// or an earlier click wins even if the card is still on screen.
	pub async fn canopy_decide(&self, workspace: &str, session: &str, call_id: &str, allow: bool) -> bool {
		if workspace != self.workspace_id().await {
			return false;
		}
		let Some((runtime, _)) = self.state.runtime_for_session(session).await else {
			return false;
		};
		let answer = runtime.open_cards.lock().ok().and_then(|cards| {
			cards
				.iter()
				.find(|card| card.id == call_id)?
				.permission(allow)
				.map(|(_, answer)| answer)
		});
		let Some(answer) = answer else {
			return false;
		};
		let response = PromptResponse { answers: vec![answer] };
		runtime
			.prompts
			.resolve(call_id, PromptOutcome::Answered(response))
			.await
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::cloud::Source;
	use crate::runner::{host_command, CoderModels, FolderEventSink};
	use camino::Utf8PathBuf;
	use serde_json::json;
	use std::sync::Arc;
	use tokio_util::sync::CancellationToken;

	async fn fixture() -> (tempfile::TempDir, CoderHandle, FolderEventSink, String) {
		keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
		let root = tempfile::TempDir::new().unwrap();
		let dir = Utf8PathBuf::from_path_buf(root.path().canonicalize().unwrap()).unwrap();
		let registry = Arc::new(moon_core::WorkspaceRegistry::new("local".into()));
		registry.add_folder(dir.clone()).await.unwrap();
		registry.set_active_folder(dir.as_str()).await.unwrap();
		let coder = CoderHandle::new(
			registry,
			dir.join("workspaces"),
			dir.join("sessions"),
			dir.join("summaries"),
			CoderModels::default(),
			Arc::new(moon_terminal::TerminalRegistry::default()),
		)
		.unwrap();
		let (_, session, _) = coder.state.active_visible_runtime().await.unwrap();
		let sink = FolderEventSink::new(coder.state.events.clone(), dir.to_string(), session.as_str());
		(root, coder, sink, session)
	}

	#[tokio::test]
	async fn canopy_cannot_list_or_answer_project_wide_cloud_consent() {
		let (root, coder, sink, session) = fixture().await;
		let (runtime, _) = coder.state.runtime_for_session(&session).await.unwrap();
		let source = Source::Project(root.path().to_str().unwrap().to_owned());
		let cancel = CancellationToken::new();
		let ask = host_command::allow_cloud(&coder.state, &runtime, &sink, &source, "example", &cancel);
		let review = async {
			while !runtime.prompts.has_pending().await {
				tokio::task::yield_now().await;
			}
			let id = runtime.open_cards.lock().unwrap()[0].id.clone();
			assert!(coder.canopy_cards().await.is_empty());
			assert!(!coder.canopy_decide("local", &session, &id, true).await);
			assert!(!coder.canopy_decide("local", &session, &id, false).await);
			assert!(runtime.prompts.resolve(&id, PromptOutcome::Skipped).await);
		};
		let (result, ()) = tokio::join!(ask, review);
		assert!(matches!(result, Err(crate::error::CoderError::CloudNotAllowed)));
	}

	#[tokio::test]
	async fn canopy_binds_each_one_time_answer_to_a_live_permission() {
		let (_root, coder, sink, session) = fixture().await;
		let (runtime, _) = coder.state.runtime_for_session(&session).await.unwrap();
		let host = json!({"questions":[{"id":"run","question":"Run this?\n\npwd","options":[{"id":"yes"},{"id":"chat"},{"id":"no"}]}]});
		let claude = json!({"questions":[{"id":"permission","question":"Use the tool?","options":[{"id":"once"},{"id":"session"},{"id":"deny"}]}]});
		runtime.show_card(&sink, "ordinary", &host, CanopyAccess::IdeOnly);
		let _ordinary = runtime.prompts.register("ordinary").await;
		runtime.show_card(&sink, "host-command:first", &host, CanopyAccess::HostOnce);
		let first = runtime.prompts.register("host-command:first").await;
		runtime.show_card(&sink, "host-command:next", &claude, CanopyAccess::ClaudeOnce);
		let next = runtime.prompts.register("host-command:next").await;

		let cards = coder.canopy_cards().await;
		assert_eq!(cards.len(), 2);
		assert_eq!(cards[0].action, "Run this?\n\npwd");
		assert!(!coder.canopy_decide("remote", &session, &cards[0].call_id, true).await);
		assert!(!coder.canopy_decide("local", "wrong", &cards[0].call_id, true).await);
		assert!(!coder.canopy_decide("local", &session, "ordinary", true).await);
		let decide = || coder.canopy_decide("local", &session, &cards[0].call_id, true);
		let (a, b) = tokio::join!(decide(), decide());
		assert_ne!(a, b);
		let PromptOutcome::Answered(response) = first.await.unwrap() else {
			panic!("missing answer")
		};
		assert_eq!(response.answers[0].selected, ["yes"]);
		assert_eq!(coder.canopy_cards().await.len(), 1);
		assert!(coder.canopy_decide("local", &session, &cards[1].call_id, false).await);
		let PromptOutcome::Answered(response) = next.await.unwrap() else {
			panic!("missing denial")
		};
		assert_eq!(response.answers[0].selected, ["deny"]);
		assert!(coder.canopy_cards().await.is_empty());
		assert!(runtime.prompts.holds("ordinary").await);
	}
}
