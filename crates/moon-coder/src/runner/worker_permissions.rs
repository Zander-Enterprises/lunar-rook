//! The phone shows a chat's worker permission cards in that chat and answers
//! them by name (ADR 0163).

use std::sync::Arc;

use camino::{Utf8Path, Utf8PathBuf};
use moon_protocol::coder_permissions::WorkerPermission;

use super::{is_host_command_card, CoderHandle, FolderSession, SessionRuntime};
use crate::prompts::{PromptOutcome, PromptResponse};

impl CoderHandle {
	/// Open permission cards of `coordinator_id`'s workers, oldest first.
	/// Plain questions stay out: the coordinator may answer those.
	pub async fn worker_permissions(&self, coordinator_id: &str) -> Vec<WorkerPermission> {
		let folders: Vec<(Utf8PathBuf, Arc<FolderSession>)> = self
			.state
			.sessions_by_folder
			.read()
			.await
			.iter()
			.map(|(folder, sessions)| (folder.clone(), sessions.clone()))
			.collect();
		let mut waiting = Vec::new();
		for (folder, sessions) in folders {
			let runtimes: Vec<(String, Arc<SessionRuntime>)> = sessions
				.runtimes
				.read()
				.await
				.iter()
				.map(|(id, rt)| (id.clone(), rt.clone()))
				.collect();
			for (session_id, rt) in runtimes {
				waiting.extend(cards_for(&rt, coordinator_id, &folder, &session_id).await);
			}
		}
		waiting.sort_by_key(|card| card.started_at_ms);
		waiting
	}

	/// Like [`CoderHandle::respond_to_prompt`], for one named chat only.
	/// `false` when that chat no longer waits on that card.
	pub async fn respond_to_session_prompt(
		&self,
		folder: &str,
		session_id: &str,
		call_id: &str,
		response: PromptResponse,
	) -> bool {
		let sessions = self
			.state
			.sessions_by_folder
			.read()
			.await
			.get(Utf8Path::new(folder))
			.cloned();
		let Some(sessions) = sessions else {
			return false;
		};
		let Some(rt) = sessions.runtime(session_id).await else {
			return false;
		};
		rt.prompts.resolve(call_id, PromptOutcome::Answered(response)).await
	}
}

/// One session's open permission cards, when `coordinator_id` runs it.
async fn cards_for(
	rt: &SessionRuntime,
	coordinator_id: &str,
	folder: &Utf8Path,
	session_id: &str,
) -> Vec<WorkerPermission> {
	let mut open = rt.open_cards.lock().map(|open| open.clone()).unwrap_or_default();
	open.retain(|card| is_host_command_card(&card.id));
	if open.is_empty() {
		return Vec::new();
	}
	let session = rt.session.lock().await;
	if session.header.orchestrator_session_id.as_deref() != Some(coordinator_id) {
		return Vec::new();
	}
	open
		.into_iter()
		.map(|card| WorkerPermission {
			folder: folder.to_string(),
			session_id: session_id.to_owned(),
			title: session.header.title.clone(),
			call_id: card.id,
			args: card.args,
			started_at_ms: card.started_at_ms,
		})
		.collect()
}

#[cfg(test)]
mod tests {
	use moon_protocol::assistant::CanopyKind;
	use serde_json::json;
	use tokio_util::sync::CancellationToken;

	use super::*;
	use crate::prompts::QuestionAnswer;
	use crate::runner::host_command::{OwnerAsker, CARD_PREFIX};
	use crate::runner::{CoderModels, FolderEventSink};
	use crate::tools::{AskHostCommand, HostQuestion};

	struct Worker {
		id: String,
		rt: Arc<SessionRuntime>,
		asker: OwnerAsker,
	}

	impl Worker {
		/// The id of the card this session waits on, once it is parked.
		async fn card(&self) -> String {
			loop {
				if let Some(card) = self.rt.prompts.pending_starting_with(CARD_PREFIX).await {
					return card;
				}
				tokio::task::yield_now().await;
			}
		}
	}

	/// A chat and two workers of its own; the folders live as long as the guard.
	async fn two_workers() -> (CoderHandle, String, Worker, Worker, String, tempfile::TempDir) {
		keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
		let root = tempfile::TempDir::new().unwrap();
		let dir = Utf8PathBuf::from_path_buf(moon_gate::canonical(root.path()).unwrap()).unwrap();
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
		let (_, manager, folder) = coder.state.active_visible_runtime().await.unwrap();
		let first = worker(&coder, &folder, &manager).await;
		let second = worker(&coder, &folder, &manager).await;
		(coder, manager, first, second, folder.to_string(), root)
	}

	async fn worker(coder: &CoderHandle, folder: &Utf8Path, manager: &str) -> Worker {
		let id = coder.new_session_in(Some(folder.as_str())).await.unwrap().id;
		let (rt, _) = coder.state.runtime_for_session(&id).await.unwrap();
		rt.session.lock().await.header.orchestrator_session_id = Some(manager.to_owned());
		let sink = FolderEventSink::new(coder.state.events.clone(), folder.to_string(), id.as_str());
		let asker = OwnerAsker::new(&coder.state, &rt, &sink);
		Worker { id, rt, asker }
	}

	fn picked(option: &str) -> PromptResponse {
		PromptResponse {
			answers: vec![QuestionAnswer {
				question_id: "run".to_owned(),
				selected: vec![option.to_owned()],
				free_text: String::new(),
			}],
		}
	}

	#[tokio::test]
	async fn an_answer_reaches_only_the_session_it_names_and_only_once() {
		let (coder, manager, first, second, folder, _root) = two_workers().await;
		let cancel = CancellationToken::new();
		let command = HostQuestion::Command("make");
		let owner = async {
			let card = first.card().await;
			let other = second.card().await;
			let listed = coder.worker_permissions(&manager).await;
			assert_eq!(listed.len(), 2);
			assert!(listed
				.iter()
				.any(|shown| shown.session_id == first.id && shown.call_id == card && shown.folder == folder));
			assert!(coder.worker_permissions("another-chat").await.is_empty());

			let yes = || picked("yes");
			assert!(!coder.respond_to_session_prompt(&folder, &second.id, &card, yes()).await);
			assert!(!coder.respond_to_session_prompt(&folder, &manager, &card, yes()).await);
			assert!(
				!coder
					.respond_to_session_prompt("/elsewhere", &first.id, &card, yes())
					.await
			);
			assert!(coder.respond_to_session_prompt(&folder, &first.id, &card, yes()).await);
			// A second answer, from the phone or the desktop, is refused.
			assert!(!coder.respond_to_session_prompt(&folder, &first.id, &card, yes()).await);
			assert!(!coder.respond_to_prompt(&card, yes()).await);
			assert!(
				coder
					.respond_to_session_prompt(&folder, &second.id, &other, picked("no"))
					.await
			);
		};
		let (yes, no, ()) = tokio::join!(
			first.asker.ask("bash", "c1", command, &cancel),
			second.asker.ask("bash", "c1", command, &cancel),
			owner
		);
		assert!(yes.unwrap());
		assert!(!no.unwrap());
		assert!(coder.worker_permissions(&manager).await.is_empty());
	}

	#[tokio::test]
	async fn a_yes_for_one_workers_chat_covers_no_other_session() {
		let (coder, manager, first, second, folder, _root) = two_workers().await;
		let cancel = CancellationToken::new();
		let command = HostQuestion::Command("make");
		let allow = async {
			let card = first.card().await;
			assert!(
				coder
					.respond_to_session_prompt(&folder, &first.id, &card, picked("chat"))
					.await
			);
		};
		let (asked, ()) = tokio::join!(first.asker.ask("bash", "c1", command, &cancel), allow);
		assert!(asked.unwrap());
		assert!(
			first.asker.ask("bash", "c2", command, &cancel).await.unwrap(),
			"no card"
		);

		let refuse = async {
			let card = second.card().await;
			assert!(
				coder
					.respond_to_session_prompt(&folder, &second.id, &card, picked("no"))
					.await
			);
		};
		let (asked, ()) = tokio::join!(second.asker.ask("bash", "c3", command, &cancel), refuse);
		assert!(!asked.unwrap(), "the other worker still asks");
		let (chat, _) = coder.state.runtime_for_session(&manager).await.unwrap();
		assert_eq!(*chat.host_grants.borrow(), Default::default());
	}

	#[tokio::test]
	async fn a_workers_plain_question_is_not_listed_as_a_permission_card() {
		let (coder, manager, first, _second, folder, _root) = two_workers().await;
		let sink = FolderEventSink::new(coder.state.events.clone(), folder, first.id.as_str());
		first
			.rt
			.show_card(&sink, "call-1", &json!({ "questions": [] }), CanopyKind::Question);
		assert!(coder.worker_permissions(&manager).await.is_empty());
	}
}
