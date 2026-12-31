//! Asks the owner before a command runs on the host (ADR 0142). The question
//! is shown as an `ask_user` card, so the panel and the phone companion can
//! answer it with what they already have, but it is the gate's own question:
//! the model never sees it, and only the owner's own yes counts.

use std::collections::BTreeSet;
use std::sync::Arc;

use moon_protocol::assistant::CanopyKind;
use tokio::sync::watch;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{new_message_id, publish_needs_input, CoderState, FolderEventSink, SessionRuntime};
use crate::cloud::{project_of, Source};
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
const YES_FOR_CHAT: &str = "chat";
const NO: &str = "no";

/// What the owner allowed for the rest of one chat (ADR 0147). Kept in
/// memory with the chat, so it ends when the app closes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ChatGrants {
	commands: bool,
	writes: bool,
}

impl ChatGrants {
	#[cfg(test)]
	pub(crate) fn for_commands() -> Self {
		Self {
			commands: true,
			writes: false,
		}
	}

	fn covers(self, kind: Kind) -> bool {
		match kind {
			Kind::Command => self.commands,
			Kind::Write => self.writes,
			Kind::AgentFile | Kind::Look | Kind::Cloud | Kind::Folder => false,
		}
	}

	fn add(&mut self, kind: Kind) {
		match kind {
			Kind::Command => self.commands = true,
			Kind::Write => self.writes = true,
			Kind::AgentFile | Kind::Look | Kind::Cloud | Kind::Folder => {}
		}
	}
}

/// What is asked about, without the command or path itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
	Command,
	Write,
	/// Always asked: an agent that may change its own instructions could
	/// lift its other limits.
	AgentFile,
	/// Always asked: a screenshot shows whatever is on screen (ADR 0172).
	Look,
	/// Asked once for a workspace; the yes is kept for it.
	Cloud,
	/// Always asked: a yes to cloud models covers what is in the workspace.
	Folder,
}

impl From<HostQuestion<'_>> for Kind {
	fn from(question: HostQuestion<'_>) -> Self {
		match question {
			HostQuestion::Command(_) => Kind::Command,
			HostQuestion::Write(_) => Kind::Write,
			HostQuestion::AgentFile(_) => Kind::AgentFile,
			HostQuestion::Look(_) => Kind::Look,
			HostQuestion::Cloud { .. } => Kind::Cloud,
			HostQuestion::Folder(_) => Kind::Folder,
		}
	}
}

impl From<Kind> for CanopyKind {
	fn from(kind: Kind) -> Self {
		match kind {
			Kind::Command => CanopyKind::Command,
			Kind::Write => CanopyKind::Write,
			Kind::AgentFile => CanopyKind::AgentFile,
			Kind::Cloud => CanopyKind::Cloud,
			Kind::Folder => CanopyKind::Folder,
			Kind::Look => CanopyKind::Look,
		}
	}
}

/// `true` when a parked prompt is a host-command card.
pub(crate) fn is_host_command_card(call_id: &str) -> bool {
	call_id.starts_with(CARD_PREFIX)
}

/// The asker for one session: its cards go to that session's panel.
pub(crate) fn owner_asker(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink) -> HostAsker {
	HostAsker::new(Arc::new(OwnerAsker::new(state, rt, sink)))
}

/// Asks the owner before the first text of this workspace goes to a cloud
/// model, and keeps a yes for the whole workspace (ADR 0167).
pub(super) async fn allow_cloud(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	source: &Source,
	service: &str,
	cancel: &CancellationToken,
) -> Result<(), CoderError> {
	let cloud = state.inference.cloud();
	let Source::Project(project) = source else {
		return Ok(());
	};
	// What this chat read before goes along with every request. A yes never
	// widens to what is not in the workspace; that is refused, not asked about.
	let stray = rt.shown.list().into_iter().chain([project.clone()]);
	if let Some(project) = stray.into_iter().find(|path| !cloud.is_in_workspace(path)) {
		return Err(CoderError::OtherProjectNotAllowed { project });
	}
	if !cloud.allows_workspace() {
		let mut projects: BTreeSet<String> = BTreeSet::from([project.clone()]);
		let folders = state.workspaces.folders().await;
		projects.extend(folders.iter().map(|entry| project_of(&entry.folder).to_owned()));
		let asker = OwnerAsker::new(state, rt, sink);
		let list = projects.iter().map(String::as_str).collect::<Vec<_>>().join("\n");
		let question = HostQuestion::Cloud {
			folders: &list,
			service,
		};
		if !asker.ask("cloud", "cloud", question, cancel).await? {
			return Err(CoderError::CloudNotAllowed);
		}
	}
	cloud.allow()
}

pub(super) struct OwnerAsker {
	state: Arc<CoderState>,
	rt: Arc<SessionRuntime>,
	sink: FolderEventSink,
}

impl OwnerAsker {
	pub(super) fn new(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, sink: &FolderEventSink) -> Self {
		Self {
			state: state.clone(),
			rt: rt.clone(),
			sink: sink.clone(),
		}
	}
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
		let kind = Kind::from(question);
		let mut grants = self.rt.host_grants.subscribe();
		if grants.borrow().covers(kind) {
			return Ok(true);
		}
		// Some models number their calls from zero each turn, so a call id
		// alone could be that of a card already answered, and this question
		// would never show.
		let card_id = format!("{CARD_PREFIX}{tool_call_id}:{}", new_message_id());
		let args = card(tool, question);
		self.rt.show_card(&self.sink, &card_id, &args, kind.into());
		let answer = self.rt.prompts.register(&card_id).await;
		publish_needs_input(&self.state, &self.rt, &args).await;
		let outcome = tokio::select! {
			biased;
			() = cancel.cancelled() => {
				// Take the parked sender away, so a late answer finds nothing.
				self.rt.prompts.resolve(&card_id, PromptOutcome::Skipped).await;
				self.settle(&card_id, None);
				return Err(CoderError::Aborted);
			}
			outcome = answer => outcome.ok(),
			// Allowed for the chat on another card, while this one waited.
			() = granted(&mut grants, kind) => {
				self.rt.prompts.resolve(&card_id, PromptOutcome::Skipped).await;
				self.settle(&card_id, Some(YES_FOR_CHAT));
				return Ok(true);
			}
		};
		let answer = owners_answer(outcome.as_ref(), kind);
		if answer == Answer::YesForChat {
			self.rt.host_grants.send_modify(|grants| grants.add(kind));
		}
		self.settle(&card_id, shown_answer(outcome.as_ref(), answer));
		Ok(answer != Answer::No)
	}
}

impl OwnerAsker {
	/// Closes the card in the panel, showing the answer taken; `None` when
	/// nobody answered it.
	fn settle(&self, card_id: &str, picked: Option<&str>) {
		self.rt.close_card(card_id);
		self.sink.send(CoderEvent::ToolResult {
			id: card_id.to_owned(),
			result: settled(picked),
			is_error: false,
			duration_ms: None,
		});
	}
}

/// The answer to show on a settled card. An unclear one counted as a no, so
/// that is what it shows.
fn shown_answer(outcome: Option<&PromptOutcome>, answer: Answer) -> Option<&'static str> {
	match (answer, outcome) {
		(Answer::Yes, _) => Some(YES),
		(Answer::YesForChat, _) => Some(YES_FOR_CHAT),
		(Answer::No, Some(PromptOutcome::Answered(_))) => Some(NO),
		(Answer::No, _) => None,
	}
}

/// A settled card's result, in the shape `ask_user`'s own cards have.
fn settled(picked: Option<&str>) -> Value {
	match picked {
		Some(id) => json!({
			"status": "answered",
			"answers": [{ "question_id": QUESTION, "selected": [id], "free_text": "" }],
		}),
		None => json!({ "status": "skipped" }),
	}
}

/// Waits until the chat's grants cover `kind`.
async fn granted(grants: &mut watch::Receiver<ChatGrants>, kind: Kind) {
	if grants.wait_for(|grants| grants.covers(kind)).await.is_err() {
		// The chat is gone; its cards are settled elsewhere.
		std::future::pending::<()>().await;
	}
}

/// The card: one question, the whole command or path, and the answers.
fn card(tool: &str, question: HostQuestion<'_>) -> Value {
	let (asked, yes, for_chat, no) = match question {
		HostQuestion::Command(command) => (
			format!("Run this on your PC, outside the workspace container? ({tool})\n\n{command}"),
			"Run it",
			Some("Allow every command for this chat"),
			"Don't run it",
		),
		HostQuestion::Write(path) => (
			format!("Write this file on your PC, outside the project? ({tool})\n\n{path}"),
			"Write it",
			Some("Allow writing outside the project for this chat"),
			"Don't write it",
		),
		HostQuestion::AgentFile(path) => (
			format!("Let the agent change this file? Agents take their instructions or settings from it. ({tool})\n\n{path}"),
			"Change it",
			None,
			"Don't change it",
		),
		HostQuestion::Look(what) => (
			format!(
				"Let Canopy take one screenshot of {what}? A model on this PC describes it, and nothing is kept. ({tool})"
			),
			"Look",
			None,
			"Don't look",
		),
		HostQuestion::Cloud { folders, service } => (
			format!(
				"May this workspace's text go to {service}? That is its chats and whatever agents read in its folders. A yes counts for every cloud model and every folder in this workspace, also those you add later, until you take it back under Model settings > Accounts.\n\n{folders}"
			),
			"Allow for this workspace",
			None,
			"Don't send anything",
		),
		HostQuestion::Folder(what) => (
			format!("Let the agent add this to your workspace? Every chat in the workspace can then read it. ({tool})\n\n{what}"),
			"Add it",
			None,
			"Don't add it",
		),
	};
	let mut options = vec![json!({ "id": YES, "label": yes })];
	options.extend(for_chat.map(|label| json!({ "id": YES_FOR_CHAT, "label": label })));
	options.push(json!({ "id": NO, "label": no }));
	json!({
		"questions": [{
			"id": QUESTION,
			"question": asked,
			"options": options,
		}],
	})
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
	No,
	Yes,
	YesForChat,
}

/// A yes is the card's own question, answered with one of its yeses alone
/// and nothing typed. A skipped card, a lost one, several boxes ticked or
/// any typed text are a no, since none of them is plainly a yes to this
/// question.
fn owners_answer(outcome: Option<&PromptOutcome>, kind: Kind) -> Answer {
	let Some(PromptOutcome::Answered(PromptResponse { answers })) = outcome else {
		return Answer::No;
	};
	let [answer] = answers.as_slice() else {
		return Answer::No;
	};
	if answer.question_id != QUESTION || !answer.free_text.trim().is_empty() {
		return Answer::No;
	}
	match answer.selected.as_slice() {
		[picked] if picked == YES => Answer::Yes,
		// Taken only where it is offered.
		[picked] if picked == YES_FOR_CHAT && matches!(kind, Kind::Command | Kind::Write) => Answer::YesForChat,
		_ => Answer::No,
	}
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

	fn owner_said_yes(outcome: Option<&PromptOutcome>) -> bool {
		owners_answer(outcome, Kind::Command) != Answer::No
	}

	fn answer_to(outcome: &PromptOutcome) -> Answer {
		owners_answer(Some(outcome), Kind::Command)
	}

	#[test]
	fn a_yes_for_the_chat_covers_only_what_was_asked() {
		let for_chat = answered(QUESTION, &[YES_FOR_CHAT], "");
		assert_eq!(answer_to(&for_chat), Answer::YesForChat);
		assert_eq!(owners_answer(Some(&for_chat), Kind::AgentFile), Answer::No);
		assert_eq!(owners_answer(Some(&for_chat), Kind::Cloud), Answer::No);
		assert_eq!(owners_answer(Some(&for_chat), Kind::Folder), Answer::No);
		assert_eq!(
			answer_to(&answered(QUESTION, &[YES_FOR_CHAT, NO], "")),
			Answer::No,
			"both picked"
		);
		assert_eq!(
			answer_to(&answered(QUESTION, &[YES_FOR_CHAT], "just this once")),
			Answer::No,
			"typed text"
		);

		let mut grants = ChatGrants::default();
		assert!(!grants.covers(Kind::Command) && !grants.covers(Kind::Write));
		grants.add(Kind::Command);
		assert!(grants.covers(Kind::Command) && !grants.covers(Kind::Write));
		grants.add(Kind::Write);
		grants.add(Kind::AgentFile);
		assert!(grants.covers(Kind::Write) && !grants.covers(Kind::AgentFile));
	}

	#[test]
	fn a_look_is_asked_every_time_and_never_for_the_chat() {
		let asked = card("look_at_screen", HostQuestion::Look("your whole screen"));
		let options = asked.pointer("/questions/0/options").unwrap().as_array().unwrap();
		let ids: Vec<_> = options.iter().map(|option| option["id"].as_str().unwrap()).collect();
		assert_eq!(ids, [YES, NO]);
		assert_eq!(
			owners_answer(Some(&answered(QUESTION, &[YES], "")), Kind::Look),
			Answer::Yes
		);
		assert_eq!(
			owners_answer(Some(&answered(QUESTION, &[YES_FOR_CHAT], "")), Kind::Look),
			Answer::No
		);
		let mut grants = ChatGrants::default();
		grants.add(Kind::Look);
		assert!(!grants.covers(Kind::Look));
	}

	#[test]
	fn a_settled_card_shows_the_answer_that_counted() {
		let shown = |outcome: Option<&PromptOutcome>| shown_answer(outcome, owners_answer(outcome, Kind::Command));
		assert_eq!(shown(Some(&answered(QUESTION, &[YES], ""))), Some(YES));
		assert_eq!(shown(Some(&answered(QUESTION, &[NO], ""))), Some(NO));
		assert_eq!(shown(Some(&answered(QUESTION, &[YES], "wait"))), Some(NO));
		assert_eq!(shown(Some(&PromptOutcome::Skipped)), None);
		assert_eq!(settled(Some(NO)).pointer("/answers/0/selected/0"), Some(&json!(NO)));
	}

	#[tokio::test]
	async fn a_card_that_waits_goes_with_a_later_yes_for_the_chat() {
		let (sender, mut waiting) = watch::channel(ChatGrants::default());
		let mut writes = sender.subscribe();
		sender.send_modify(|grants| grants.add(Kind::Command));
		granted(&mut waiting, Kind::Command).await;
		let moment = std::time::Duration::from_millis(50);
		let other = tokio::time::timeout(moment, granted(&mut writes, Kind::Write)).await;
		assert!(other.is_err(), "a yes to commands is none to writes");
	}

	/// A yes already given doesn't grow to a folder that isn't in the
	/// workspace, and a chat without a project needs no card of its own.
	#[tokio::test]
	async fn an_allowed_workspace_is_not_widened_by_what_a_chat_read() {
		keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
		let folder_dir = tempfile::TempDir::new().unwrap();
		let folder = camino::Utf8PathBuf::from_path_buf(moon_gate::canonical(folder_dir.path()).unwrap()).unwrap();
		let registry = Arc::new(moon_core::WorkspaceRegistry::new("test-workspace".into()));
		registry.add_folder(folder.clone()).await.unwrap();
		registry.set_active_folder(folder.as_str()).await.unwrap();
		let data_dir = tempfile::TempDir::new().unwrap();
		let data = |name: &str| camino::Utf8PathBuf::from_path_buf(data_dir.path().join(name)).unwrap();
		let coder = super::super::CoderHandle::new(
			registry,
			data("workspaces"),
			data("coder-sessions"),
			data("folder-summaries"),
			super::super::CoderModels::default(),
			Arc::new(moon_terminal::TerminalRegistry::default()),
		)
		.unwrap();
		let (rt, id, _) = coder.state.active_visible_runtime().await.unwrap();
		let sink = FolderEventSink::new(coder.state.events.clone(), folder.to_string(), id.as_str());
		let cloud = coder.state.inference.cloud();
		cloud.allow().unwrap();
		let cancel = CancellationToken::new();
		let run = |from: &str| {
			let (state, rt, sink, cancel) = (&coder.state, &rt, &sink, &cancel);
			let source = Source::Project(from.to_owned());
			async move { allow_cloud(state, rt, sink, &source, "A service", cancel).await }
		};

		let home = crate::cloud::home_folder().unwrap();
		assert!(
			run(home.as_str()).await.is_ok(),
			"no chat in the home folder ran before"
		);
		assert!(run(folder.as_str()).await.is_ok());
		rt.shown.add("/another-workspace");
		let refused = run(folder.as_str()).await;
		assert!(
			matches!(refused, Err(CoderError::OtherProjectNotAllowed { .. })),
			"{refused:?}"
		);
		assert!(!cloud.allows("/another-workspace"));
		assert!(!rt.prompts.has_pending().await, "no card for it");
	}

	/// The real asker of a new chat; the folders live as long as the guards.
	async fn asker_in_a_new_chat() -> (
		super::super::CoderHandle,
		Arc<SessionRuntime>,
		OwnerAsker,
		[tempfile::TempDir; 2],
	) {
		keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
		let folder_dir = tempfile::TempDir::new().unwrap();
		let folder = camino::Utf8PathBuf::from_path_buf(moon_gate::canonical(folder_dir.path()).unwrap()).unwrap();
		let registry = Arc::new(moon_core::WorkspaceRegistry::new("test-workspace".into()));
		registry.add_folder(folder.clone()).await.unwrap();
		registry.set_active_folder(folder.as_str()).await.unwrap();
		let data_dir = tempfile::TempDir::new().unwrap();
		let data = |name: &str| camino::Utf8PathBuf::from_path_buf(data_dir.path().join(name)).unwrap();
		let coder = super::super::CoderHandle::new(
			registry,
			data("workspaces"),
			data("coder-sessions"),
			data("folder-summaries"),
			super::super::CoderModels::default(),
			Arc::new(moon_terminal::TerminalRegistry::default()),
		)
		.unwrap();
		let (rt, id, _) = coder.state.active_visible_runtime().await.unwrap();
		let sink = FolderEventSink::new(coder.state.events.clone(), folder.to_string(), id.as_str());
		let asker = OwnerAsker {
			state: coder.state.clone(),
			rt: rt.clone(),
			sink,
		};
		(coder, rt, asker, [folder_dir, data_dir])
	}

	/// The id of the card `call` waits on, once it is parked.
	async fn pending_card(rt: &SessionRuntime, call: &str) -> String {
		let start = format!("{CARD_PREFIX}{call}:");
		loop {
			if let Some(card) = rt.prompts.pending_starting_with(&start).await {
				return card;
			}
			tokio::task::yield_now().await;
		}
	}

	/// The real asker, in a real session: the card, the answer, and what a
	/// yes for the chat changes for the next question.
	#[tokio::test]
	async fn a_yes_for_the_chat_is_asked_for_once() {
		let (coder, rt, asker, _dirs) = asker_in_a_new_chat().await;
		let cancel = CancellationToken::new();
		let answer = |call: &'static str, picked: &'static str| {
			let rt = rt.clone();
			async move {
				let card = pending_card(&rt, call).await;
				rt.prompts.resolve(&card, answered(QUESTION, &[picked], "")).await;
			}
		};

		let command = HostQuestion::Command("make");
		let mut events = coder.subscribe();
		let (no, ()) = tokio::join!(asker.ask("bash", "c1", command, &cancel), answer("c1", NO));
		assert!(!no.unwrap());
		let Ok(CoderEvent::ToolCall { id: first_card, .. }) = events.try_recv().map(|envelope| envelope.event) else {
			panic!("the card is the first event");
		};
		// The same call id again is a new card, not the one answered above.
		let mut events = coder.subscribe();
		let (no, ()) = tokio::join!(asker.ask("bash", "c1", command, &cancel), answer("c1", NO));
		assert!(!no.unwrap());
		let mut cards = std::collections::HashSet::new();
		cards.insert(first_card);
		while let Ok(envelope) = events.try_recv() {
			if let CoderEvent::ToolCall { id, .. } = envelope.event {
				assert!(cards.insert(id), "each question has its own card");
			}
		}
		assert_eq!(cards.len(), 2);
		// Two cards at once: a yes for the chat on one settles the other.
		let (waiting, for_chat, ()) = tokio::join!(
			asker.ask("bash", "c2", command, &cancel),
			asker.ask("bash", "c3", command, &cancel),
			answer("c3", YES_FOR_CHAT)
		);
		assert!(waiting.unwrap() && for_chat.unwrap());
		assert!(!rt.prompts.has_pending().await);
		// From now on commands go ahead without a card; a write still asks.
		assert!(asker.ask("bash", "c4", command, &cancel).await.unwrap());
		let write = HostQuestion::Write("/elsewhere/a.txt");
		// Opened while it waits, the session shows the card too.
		let opened = async {
			while !rt.prompts.has_pending().await {
				tokio::task::yield_now().await;
			}
			let shown = rt.open_cards.lock().unwrap().clone();
			answer("c5", NO).await;
			shown
		};
		let (no, shown) = tokio::join!(asker.ask("write_file", "c5", write, &cancel), opened);
		assert!(shown.len() == 1 && shown[0].args.to_string().contains("/elsewhere/a.txt"));
		assert!(rt.open_cards.lock().unwrap().is_empty(), "and no longer once answered");
		assert!(!no.unwrap());
	}

	// The panel keeps an open card past a stopped turn, so a cancelled one
	// must be settled by name.
	#[tokio::test]
	async fn a_cancelled_card_is_settled_and_takes_no_answer() {
		let (coder, rt, asker, _dirs) = asker_in_a_new_chat().await;
		let mut events = coder.subscribe();
		let cancel = CancellationToken::new();
		let stop = async {
			let card = pending_card(&rt, "c1").await;
			cancel.cancel();
			card
		};
		let command = HostQuestion::Command("make");
		let (asked, card) = tokio::join!(asker.ask("bash", "c1", command, &cancel), stop);
		assert!(matches!(asked, Err(CoderError::Aborted)));

		let results = std::iter::from_fn(|| events.try_recv().ok()).filter_map(|envelope| match envelope.event {
			CoderEvent::ToolResult { id, result, .. } => Some((id, result)),
			_ => None,
		});
		assert_eq!(results.collect::<Vec<_>>(), [(card.clone(), settled(None))]);
		assert!(rt.open_cards.lock().unwrap().is_empty());
		assert!(!rt.prompts.resolve(&card, answered(QUESTION, &[YES], "")).await);
	}

	#[test]
	fn a_plain_yes_is_a_yes() {
		assert_eq!(answer_to(&answered(QUESTION, &[YES], "")), Answer::Yes);
		assert_eq!(answer_to(&answered(QUESTION, &[YES], "  ")), Answer::Yes);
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
	fn the_card_shows_the_whole_command_and_its_answers() {
		let command = "x".repeat(5000);
		let card = card("bash", HostQuestion::Command(&command));
		let question = card.pointer("/questions/0/question").and_then(Value::as_str).unwrap();
		assert!(question.contains(&command));
		assert_eq!(card.pointer("/questions/0/options/0/id"), Some(&json!(YES)));
		assert_eq!(card.pointer("/questions/0/options/1/id"), Some(&json!(YES_FOR_CHAT)));
		assert_eq!(card.pointer("/questions/0/options/2/id"), Some(&json!(NO)));
	}

	#[test]
	fn a_write_card_shows_the_whole_path_and_asks_about_writing() {
		let card = card("write_file", HostQuestion::Write("/home/someone/notes/a.txt"));
		let question = card.pointer("/questions/0/question").and_then(Value::as_str).unwrap();
		assert!(question.contains("/home/someone/notes/a.txt"));
		assert!(question.starts_with("Write this file"));
		assert_eq!(card.pointer("/questions/0/options/0/id"), Some(&json!(YES)));
		assert_eq!(card.pointer("/questions/0/options/1/id"), Some(&json!(YES_FOR_CHAT)));
	}

	#[test]
	fn an_agent_file_card_says_what_the_file_is() {
		let card = card("edit_file", HostQuestion::AgentFile("/p/AGENTS.md"));
		let question = card.pointer("/questions/0/question").and_then(Value::as_str).unwrap();
		assert!(question.contains("/p/AGENTS.md"));
		assert!(question.contains("instructions or settings"));
		assert_eq!(card.pointer("/questions/0/options/0/id"), Some(&json!(YES)));
		assert_eq!(
			card.pointer("/questions/0/options/1/id"),
			Some(&json!(NO)),
			"asked every time"
		);
	}

	#[test]
	fn only_ids_with_the_prefix_are_host_command_cards() {
		assert!(is_host_command_card("host-command:call_1"));
		assert!(!is_host_command_card("call_1"));
	}
}
