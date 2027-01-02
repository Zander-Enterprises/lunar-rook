use super::*;
use crate::cloud::Source;
use crate::error::CoderError;
use crate::event::CoderEvent;
use crate::runner::{claude_code, handle_ask_user, host_command, CoderModels, FolderEventSink, SessionRuntime};
use crate::tools::{AskHostCommand, HostQuestion};
use camino::Utf8PathBuf;
use serde_json::json;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

struct Fixture {
	root: tempfile::TempDir,
	coder: CoderHandle,
	runtime: Arc<SessionRuntime>,
	sink: FolderEventSink,
	session: String,
	cancel: CancellationToken,
}

async fn fixture() -> Fixture {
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
	let (runtime, session, _) = coder.state.active_visible_runtime().await.unwrap();
	let sink = FolderEventSink::new(coder.state.events.clone(), dir.to_string(), session.as_str());
	Fixture {
		root,
		coder,
		runtime,
		sink,
		session,
		cancel: CancellationToken::new(),
	}
}

impl Fixture {
	fn asker(&self) -> host_command::OwnerAsker {
		host_command::OwnerAsker::new(&self.coder.state, &self.runtime, &self.sink)
	}

	/// Waits for the one open card to be listed.
	async fn listed(&self) -> CanopyCard {
		loop {
			if let Some(card) = self.coder.canopy_cards().await.pop() {
				return card;
			}
			tokio::task::yield_now().await;
		}
	}

	/// Answers the listed card from Canopy with these (question, options, text).
	async fn answer(&self, picks: &[(&str, &[&str], &str)]) -> (CanopyCard, Result<(), Refusal>) {
		let card = self.listed().await;
		let answers: Vec<_> = picks.iter().map(|pick| answer(pick.0, pick.1, pick.2)).collect();
		let outcome = self
			.coder
			.canopy_decide("local", &card.session, &card.call_id, &answers)
			.await;
		(card, outcome)
	}

	/// Picks one option of the listed card's first question.
	async fn pick(&self, option: &str) -> (CanopyCard, Result<(), Refusal>) {
		let card = self.listed().await;
		let question = card.questions[0].id.clone();
		self.answer(&[(&question, &[option], "")]).await
	}
}

fn answer(question: &str, selected: &[&str], free_text: &str) -> CanopyAnswer {
	CanopyAnswer {
		question_id: question.to_owned(),
		selected: selected.iter().map(|id| (*id).to_owned()).collect(),
		free_text: free_text.to_owned(),
	}
}

fn open_card(kind: CanopyKind, args: Value) -> OpenCard {
	OpenCard {
		kind,
		in_transcript: false,
		id: "call".into(),
		args,
		started_at_ms: 0,
	}
}

fn options(ids: &[&str]) -> Vec<Value> {
	ids
		.iter()
		.map(|id| json!({ "id": id, "label": format!("label {id}") }))
		.collect()
}

fn one_question(options: Vec<Value>) -> Value {
	json!({ "questions": [{ "id": "q", "question": "Which?", "options": options }] })
}

fn option_ids(card: &CanopyCard) -> Vec<&str> {
	card.questions[0]
		.options
		.iter()
		.map(|option| option.id.as_str())
		.collect()
}

// Each card below differs from the valid one in a single thing, so each
// condition is shown to decide whether Canopy lists it.
#[test]
fn a_card_is_listed_only_when_it_is_shaped_like_questions() {
	let valid = open_card(CanopyKind::Question, one_question(options(&["a", "b"])));
	let listed = valid.questions().unwrap();
	assert_eq!(listed[0].options[1].label, "label b");
	assert!(!listed[0].allow_multiple);
	let shaped = |question: Value| open_card(CanopyKind::Question, json!({ "questions": [question] })).questions();
	let base = |key: &str, value: Value| {
		let mut question = json!({ "id": "q", "question": "Which?", "options": options(&["a"]) });
		question[key] = value;
		question
	};
	assert!(shaped(base("id", json!("q"))).is_some());
	assert!(shaped(base("id", json!(""))).is_none(), "no id");
	assert!(shaped(base("question", json!("  "))).is_none(), "no text");
	assert!(shaped(base("question", json!(null))).is_none(), "no text at all");
	assert!(shaped(base("options", json!([]))).is_none(), "no options");
	assert!(shaped(base("options", json!(null))).is_none(), "options missing");
	assert!(
		shaped(base("options", json!([{ "label": "x" }]))).is_none(),
		"an option without an id"
	);
	let unlabelled = shaped(base("options", json!([{ "id": "a" }]))).unwrap();
	assert_eq!(unlabelled[0].options[0].label, "a", "the id stands in for a label");
	assert!(shaped(base("allow_multiple", json!(true))).unwrap()[0].allow_multiple);

	let missing = open_card(CanopyKind::Question, json!({}));
	assert!(missing.questions().is_none(), "no questions");
	let empty = open_card(CanopyKind::Question, json!({ "questions": [] }));
	assert!(empty.questions().is_none(), "an empty list");
	let one_bad = json!({ "questions": [
		{ "id": "q", "question": "Which?", "options": options(&["a"]) },
		{ "id": "r", "options": options(&["a"]) },
	] });
	assert!(
		open_card(CanopyKind::Question, one_bad).questions().is_none(),
		"one bad question hides the card"
	);
}

// Each answer differs from an accepted one in a single thing.
#[test]
fn an_answer_is_made_only_of_what_the_card_offers() {
	let args = json!({ "questions": [
		{ "id": "q", "question": "Which?", "options": options(&["a", "b"]) },
		{ "id": "m", "question": "Which of?", "options": options(&["x", "y"]), "allow_multiple": true },
	] });
	let question = open_card(CanopyKind::Question, args);
	let refused = |card: &OpenCard, answers: &[CanopyAnswer]| card.response(answers).unwrap_err();
	let plain = [answer("q", &["a"], "")];
	assert_eq!(question.response(&plain).unwrap().answers[0].selected, ["a"]);

	let nothing = Refusal::NotOffered("nothing was chosen");
	assert_eq!(refused(&question, &[]), nothing);
	assert_eq!(
		refused(&question, &[answer("q", &[], " \n")]),
		nothing,
		"blank text is nothing"
	);
	assert_eq!(
		refused(&question, &[answer("z", &["a"], "")]),
		Refusal::NotOffered("no such question")
	);
	assert_eq!(
		refused(&question, &[answer("q", &["z"], "")]),
		Refusal::NotOffered("no such option")
	);
	assert_eq!(
		refused(&question, &[answer("q", &["a"], ""), answer("q", &["b"], "")]),
		Refusal::NotOffered("a question answered twice")
	);
	assert_eq!(
		refused(&question, &[answer("q", &["a", "b"], "")]),
		Refusal::NotOffered("several choices for one")
	);
	assert_eq!(
		refused(&question, &[answer("m", &["x", "x"], "")]),
		Refusal::NotOffered("an option picked twice")
	);
	let several = question.response(&[answer("m", &["x", "y"], "")]).unwrap();
	assert_eq!(
		several.answers[0].selected,
		["x", "y"],
		"several are fine where allowed"
	);

	let typed = question.response(&[answer("q", &[], "  my own  ")]).unwrap();
	assert_eq!(typed.answers[0].free_text, "my own");
	assert!(typed.answers[0].selected.is_empty());
	let both = question.response(&[answer("q", &["a"], "because")]).unwrap();
	assert_eq!(
		(both.answers[0].selected.len(), both.answers[0].free_text.as_str()),
		(1, "because")
	);
	let two = question.response(&[answer("q", &["a"], ""), answer("m", &["y"], "")]);
	assert_eq!(two.unwrap().answers.len(), 2, "a question can be left for later");

	let permission = open_card(CanopyKind::Command, one_question(options(&["yes", "no"])));
	assert!(permission.response(&[answer("q", &["yes"], "")]).is_ok());
	let typed_permission = Refusal::NotOffered("typed text on a permission");
	assert_eq!(
		refused(&permission, &[answer("q", &["yes"], "but only once")]),
		typed_permission
	);
	assert_eq!(refused(&permission, &[answer("q", &[], "yes")]), typed_permission);

	let broken = open_card(CanopyKind::Question, json!({}));
	assert_eq!(refused(&broken, &plain), Refusal::NotOpen);
}

#[test]
fn a_session_opened_later_is_shown_only_the_cards_it_lacks() {
	let shown = open_card(CanopyKind::Command, one_question(options(&["a", "b"])));
	let mut in_transcript = open_card(CanopyKind::Question, one_question(options(&["a", "b"])));
	in_transcript.id = "asked".into();
	in_transcript.in_transcript = true;
	let events: Vec<_> = OpenCard::replay(&[shown, in_transcript]).collect();
	assert!(matches!(&events[..], [CoderEvent::ToolCall { id, .. }] if id == "call"));
}

#[tokio::test]
async fn a_command_card_offers_the_ides_options_and_each_has_its_effect() {
	let fixture = fixture().await;
	let asker = fixture.asker();
	let command = HostQuestion::Command("make");
	let ask = |call: &'static str| asker.ask("bash", call, command, &fixture.cancel);

	let (allowed, (card, outcome)) = tokio::join!(ask("c1"), fixture.pick("yes"));
	assert_eq!(card.kind, CanopyKind::Command);
	assert_eq!(option_ids(&card), ["yes", "chat", "no"]);
	assert!(card.questions[0].question.contains("make"));
	assert_eq!(outcome, Ok(()));
	assert!(allowed.unwrap());

	let (denied, (_, outcome)) = tokio::join!(ask("c2"), fixture.pick("no"));
	assert_eq!(outcome, Ok(()));
	assert!(!denied.unwrap());

	// A yes for the chat answers this card, and the next one needs none.
	let (allowed, (_, outcome)) = tokio::join!(ask("c3"), fixture.pick("chat"));
	assert_eq!(outcome, Ok(()));
	assert!(allowed.unwrap());
	assert!(ask("c4").await.unwrap(), "no card is shown any more");
	assert!(fixture.coder.canopy_cards().await.is_empty());

	// It covers commands only: a write still asks.
	let write = HostQuestion::Write("/elsewhere/a.txt");
	let (written, (card, outcome)) = tokio::join!(
		asker.ask("write_file", "w1", write, &fixture.cancel),
		fixture.pick("chat")
	);
	assert_eq!(card.kind, CanopyKind::Write);
	assert_eq!(option_ids(&card), ["yes", "chat", "no"]);
	assert_eq!(outcome, Ok(()));
	assert!(written.unwrap());
}

#[tokio::test]
async fn a_write_card_has_its_own_yes_and_no() {
	let fixture = fixture().await;
	let asker = fixture.asker();
	let write = HostQuestion::Write("/elsewhere/a.txt");
	let ask = |call: &'static str| asker.ask("write_file", call, write, &fixture.cancel);
	let (allowed, (_, outcome)) = tokio::join!(ask("w1"), fixture.pick("yes"));
	assert_eq!(outcome, Ok(()));
	assert!(allowed.unwrap());
	let (denied, (_, outcome)) = tokio::join!(ask("w2"), fixture.pick("no"));
	assert_eq!(outcome, Ok(()));
	assert!(!denied.unwrap());
	// Neither answer covered commands.
	let command = HostQuestion::Command("ls");
	let (asked, (card, _)) = tokio::join!(asker.ask("bash", "c1", command, &fixture.cancel), fixture.pick("no"));
	assert_eq!(card.kind, CanopyKind::Command);
	assert!(!asked.unwrap());
}

#[tokio::test]
async fn an_agent_file_card_is_asked_every_time_and_has_no_yes_for_the_chat() {
	let fixture = fixture().await;
	let asker = fixture.asker();
	let file = HostQuestion::AgentFile("/p/AGENTS.md");
	let ask = |call: &'static str| asker.ask("edit_file", call, file, &fixture.cancel);
	let review = async {
		let (card, refused) = fixture.answer(&[("run", &["chat"], "")]).await;
		assert_eq!(card.kind, CanopyKind::AgentFile);
		assert_eq!(option_ids(&card), ["yes", "no"]);
		assert_eq!(refused, Err(Refusal::NotOffered("no such option")));
		assert_eq!(fixture.coder.canopy_cards().await.len(), 1, "a refusal leaves it open");
		fixture.pick("yes").await.1
	};
	let (allowed, outcome) = tokio::join!(ask("a1"), review);
	assert_eq!(outcome, Ok(()));
	assert!(allowed.unwrap());
	let (denied, (_, outcome)) = tokio::join!(ask("a2"), fixture.pick("no"));
	assert_eq!(outcome, Ok(()));
	assert!(!denied.unwrap(), "asked again, and the no counts");
}

#[tokio::test]
async fn a_look_card_is_listed_and_has_only_a_one_time_yes_and_a_no() {
	let fixture = fixture().await;
	let asker = fixture.asker();
	let look = HostQuestion::Look("your whole screen");
	let ask = |call: &'static str| asker.ask("look_at_screen", call, look, &fixture.cancel);
	let review = async {
		let (card, refused) = fixture.answer(&[("run", &["chat"], "")]).await;
		assert_eq!(card.kind, CanopyKind::Look);
		assert_eq!(option_ids(&card), ["yes", "no"]);
		assert!(card.questions[0].question.contains("your whole screen"));
		assert_eq!(refused, Err(Refusal::NotOffered("no such option")));
		assert_eq!(fixture.coder.canopy_cards().await.len(), 1, "a refusal leaves it open");
		fixture.pick("yes").await.1
	};
	let (allowed, outcome) = tokio::join!(ask("l1"), review);
	assert_eq!(outcome, Ok(()));
	assert!(allowed.unwrap());
	let (denied, (card, outcome)) = tokio::join!(ask("l2"), fixture.pick("no"));
	assert_eq!(card.kind, CanopyKind::Look, "asked again, nothing was remembered");
	assert_eq!(outcome, Ok(()));
	assert!(!denied.unwrap());
}

#[tokio::test]
async fn a_folder_card_has_a_yes_and_a_no() {
	let fixture = fixture().await;
	let asker = fixture.asker();
	let folder = HostQuestion::Folder("/elsewhere");
	let ask = |call: &'static str| asker.ask("add_folder", call, folder, &fixture.cancel);
	let (added, (card, outcome)) = tokio::join!(ask("f1"), fixture.pick("yes"));
	assert_eq!(card.kind, CanopyKind::Folder);
	assert_eq!(option_ids(&card), ["yes", "no"]);
	assert_eq!(outcome, Ok(()));
	assert!(added.unwrap());
	let (refused, (_, outcome)) = tokio::join!(ask("f2"), fixture.pick("no"));
	assert_eq!(outcome, Ok(()));
	assert!(!refused.unwrap());
}

#[tokio::test]
async fn a_cloud_card_asks_only_for_chats_without_a_project() {
	let fixture = fixture().await;
	let added = Source::Project(fixture.root.path().canonicalize().unwrap().to_str().unwrap().to_owned());
	let home = Source::Project(crate::cloud::home_folder().unwrap().to_string());
	let send = |source| {
		host_command::allow_cloud(
			&fixture.coder.state,
			&fixture.runtime,
			&fixture.sink,
			source,
			"A service",
			&fixture.cancel,
		)
	};
	assert!(send(&added).await.is_ok(), "a folder of the workspace shows no card");
	assert!(!fixture.coder.state.inference.cloud().allows_workspace());
	let (result, (card, outcome)) = tokio::join!(send(&home), fixture.pick("no"));
	assert_eq!(card.kind, CanopyKind::Cloud);
	assert_eq!(option_ids(&card), ["yes", "no"]);
	assert!(card.questions[0].question.contains("A service"));
	assert_eq!(outcome, Ok(()));
	assert!(matches!(result, Err(CoderError::CloudNotAllowed)));
	assert!(!fixture.coder.state.inference.cloud().allows_workspace());
	let (result, (_, outcome)) = tokio::join!(send(&home), fixture.pick("yes"));
	assert_eq!(outcome, Ok(()));
	assert!(result.is_ok());
	assert!(
		fixture.coder.state.inference.cloud().allows_workspace(),
		"the yes is kept for the workspace"
	);
}

#[tokio::test]
async fn a_claude_permission_has_once_session_and_deny() {
	let fixture = fixture().await;
	let request = json!({
		"tool_name": "Bash",
		"input": { "command": "make" },
		"permission_suggestions": [{
			"type": "addRules", "behavior": "allow", "destination": "projectSettings",
			"rules": [{ "toolName": "Bash", "ruleContent": "make:*" }],
		}],
	});
	let card = claude_code::permission_card(&request);
	let ask = |id: &'static str| async {
		fixture
			.runtime
			.show_card(&fixture.sink, id, &card, CanopyKind::ClaudePermission);
		let answer = handle_ask_user(&fixture.coder.state, &fixture.runtime, &fixture.cancel, id, &card).await;
		fixture.runtime.close_card(id);
		claude_code::permission_response(&request, &answer.unwrap())
	};
	let (once, (shown, outcome)) = tokio::join!(ask("p1"), fixture.pick("once"));
	assert_eq!(shown.kind, CanopyKind::ClaudePermission);
	assert_eq!(option_ids(&shown), ["once", "session", "deny"]);
	assert_eq!(outcome, Ok(()));
	assert_eq!(once["behavior"], "allow");
	assert!(once.get("updatedPermissions").is_none(), "once grants nothing more");
	let (session, (_, outcome)) = tokio::join!(ask("p2"), fixture.pick("session"));
	assert_eq!(outcome, Ok(()));
	assert_eq!(session["behavior"], "allow");
	assert_eq!(session["updatedPermissions"][0]["destination"], "session");
	let (denied, (_, outcome)) = tokio::join!(ask("p3"), fixture.pick("deny"));
	assert_eq!(outcome, Ok(()));
	assert_eq!(denied["behavior"], "deny");
}

#[tokio::test]
async fn a_question_takes_choices_and_free_text_like_the_panel() {
	let fixture = fixture().await;
	let card = json!({ "questions": [
		{ "id": "db", "question": "Which database?", "options": options(&["pg", "lite"]) },
		{ "id": "env", "question": "Which environments?", "options": options(&["dev", "prod"]), "allow_multiple": true },
	] });
	let ask = async {
		fixture.runtime.track_card("q1", &card, CanopyKind::Question);
		let answer = handle_ask_user(&fixture.coder.state, &fixture.runtime, &fixture.cancel, "q1", &card).await;
		fixture.runtime.close_card("q1");
		answer.unwrap()
	};
	let picks: [(&str, &[&str], &str); 2] = [("db", &[], "  something else  "), ("env", &["dev", "prod"], "")];
	let (result, (shown, outcome)) = tokio::join!(ask, fixture.answer(&picks));
	assert_eq!(shown.kind, CanopyKind::Question);
	assert_eq!(shown.questions.len(), 2);
	assert!(shown.questions[1].allow_multiple);
	assert_eq!(outcome, Ok(()));
	assert_eq!(result["status"], "answered");
	assert_eq!(result["answers"][0]["free_text"], "something else");
	assert_eq!(result["answers"][0]["selected"], json!([]));
	assert_eq!(result["answers"][1]["selected"], json!(["dev", "prod"]));
	assert!(fixture.runtime.open_cards.lock().unwrap().is_empty());
}

// Every refusal starts from an answer that is accepted at the end, and
// changes a single thing about where or when it is given.
#[tokio::test]
async fn an_answer_is_bound_to_its_workspace_session_call_and_open_prompt() {
	let fixture = fixture().await;
	let other = fixture.coder.new_session_in(None).await.unwrap().id;
	let (other_runtime, _) = fixture.coder.state.runtime_for_session(&other).await.unwrap();
	let args = one_question(options(&["yes", "no"]));
	fixture
		.runtime
		.show_card(&fixture.sink, "mine", &args, CanopyKind::Command);
	let mine = fixture.runtime.prompts.register("mine").await;
	other_runtime.show_card(&fixture.sink, "theirs", &args, CanopyKind::Command);
	let _theirs = other_runtime.prompts.register("theirs").await;
	fixture
		.runtime
		.show_card(&fixture.sink, "closed", &args, CanopyKind::Command);

	let cards = fixture.coder.canopy_cards().await;
	let mut listed: Vec<_> = cards
		.iter()
		.map(|card| (card.session.as_str(), card.call_id.as_str()))
		.collect();
	listed.sort_unstable();
	let mut expected = [(fixture.session.as_str(), "mine"), (other.as_str(), "theirs")];
	expected.sort_unstable();
	assert_eq!(
		listed, expected,
		"a card without a parked prompt is not listed; a second session's is"
	);

	let yes = [answer("q", &["yes"], "")];
	let decide = |workspace: &str, session: &str, call: &str| {
		let (workspace, session, call) = (workspace.to_owned(), session.to_owned(), call.to_owned());
		let coder = &fixture.coder;
		let yes = &yes;
		async move { coder.canopy_decide(&workspace, &session, &call, yes).await }
	};
	let mine_here = fixture.session.as_str();
	assert_eq!(
		decide("remote", mine_here, "mine").await,
		Err(Refusal::NotOpen),
		"workspace"
	);
	assert_eq!(
		decide("local", "nobody", "mine").await,
		Err(Refusal::NotOpen),
		"session"
	);
	assert_eq!(
		decide("local", &other, "mine").await,
		Err(Refusal::NotOpen),
		"another session's"
	);
	assert_eq!(
		decide("local", mine_here, "nothing").await,
		Err(Refusal::NotOpen),
		"call"
	);
	assert_eq!(
		decide("local", mine_here, "theirs").await,
		Err(Refusal::NotOpen),
		"another session's call"
	);
	assert_eq!(
		decide("local", mine_here, "closed").await,
		Err(Refusal::NotOpen),
		"no prompt parked"
	);
	let wrong = [answer("q", &["maybe"], "")];
	assert_eq!(
		fixture.coder.canopy_decide("local", mine_here, "mine", &wrong).await,
		Err(Refusal::NotOffered("no such option"))
	);
	assert!(
		fixture.runtime.prompts.holds("mine").await,
		"a refused answer takes nothing"
	);

	assert_eq!(decide("local", mine_here, "mine").await, Ok(()));
	assert_eq!(
		decide("local", mine_here, "mine").await,
		Err(Refusal::NotOpen),
		"a second answer"
	);
	let PromptOutcome::Answered(response) = mine.await.unwrap() else {
		panic!("missing answer")
	};
	assert_eq!(response.answers[0].selected, ["yes"]);
	assert!(
		other_runtime.prompts.holds("theirs").await,
		"the other card was not touched"
	);
}

#[tokio::test]
async fn an_answer_from_the_ide_wins_over_canopy() {
	let fixture = fixture().await;
	let args = one_question(options(&["yes", "no"]));
	fixture
		.runtime
		.show_card(&fixture.sink, "card", &args, CanopyKind::Command);
	let parked = fixture.runtime.prompts.register("card").await;
	let ide = PromptResponse {
		answers: vec![QuestionAnswer {
			question_id: "q".into(),
			selected: vec!["no".into()],
			free_text: String::new(),
		}],
	};
	assert!(fixture.coder.respond_to_prompt("card", ide).await);
	let late = fixture
		.coder
		.canopy_decide("local", &fixture.session, "card", &[answer("q", &["yes"], "")])
		.await;
	assert_eq!(late, Err(Refusal::NotOpen));
	let PromptOutcome::Answered(response) = parked.await.unwrap() else {
		panic!("missing answer")
	};
	assert_eq!(response.answers[0].selected, ["no"]);
}

#[tokio::test]
async fn an_open_card_is_what_its_session_needs_and_says_nothing_of_it() {
	let fixture = fixture().await;
	let header = fixture.runtime.session.lock().await.header.clone();
	let dir = fixture.coder.sessions_dir_of(None).await.unwrap();
	let asked = crate::sessions::SessionRecord::User {
		text: "go".into(),
		images: Vec::new(),
		from_coordinator: false,
	};
	crate::sessions::append_record(&dir, &header, &asked).await.unwrap();
	let args = one_question(options(&["yes", "no"]));
	fixture
		.runtime
		.show_card(&fixture.sink, "host-command:1", &args, CanopyKind::Command);
	let _parked = fixture.runtime.prompts.register("host-command:1").await;

	let card = fixture.listed().await;
	let facts = fixture.coder.session_facts_in(None).await.unwrap();
	let found = facts.iter().find(|facts| facts.id == fixture.session).unwrap();
	let need = found.need.as_ref().unwrap();
	assert_eq!(need.kind, moon_protocol::assistant::RookNeedKind::Permission);
	// The page tells by this time that it has the session's card.
	assert_eq!(need.since_ms, card.started_at_ms);
	assert_eq!(need.why, "");
}

#[tokio::test]
async fn only_a_reviews_merge_card_names_its_pull_request() {
	let fixture = fixture().await;
	let url = "https://host/o/r/pulls/7";
	fixture.runtime.session.lock().await.header.review = Some(crate::sessions::ReviewOf {
		url: url.into(),
		head: "head".into(),
		author: "author".into(),
	});
	let args = json!({ "questions": [{ "id": "q", "question": "?", "options": [{ "id": "a" }] }] });
	let mut parked = Vec::new();
	for id in ["review-merge:1", "host-command:1"] {
		fixture
			.runtime
			.show_card(&fixture.sink, id, &args, CanopyKind::Question);
		parked.push(fixture.runtime.prompts.register(id).await);
	}

	let cards = fixture.coder.canopy_cards().await;

	let of = |id: &str| cards.iter().find(|card| card.call_id == id).unwrap();
	// Without an `origin` to match it, the address stays as recorded.
	assert_eq!(of("review-merge:1").pull_request.as_deref(), Some(url));
	assert_eq!(of("host-command:1").pull_request, None);

	let git = fixture.root.path().join(".git");
	std::fs::create_dir(&git).unwrap();
	let config = "[remote \"origin\"]\n\turl = git@github.com:team/app.git\n";
	std::fs::write(git.join("config"), config).unwrap();
	let mut chat = fixture.runtime.session.lock().await;
	chat.header.review.as_mut().unwrap().url = "https://GitHub.com/Team/App/pull/007".into();
	drop(chat);

	let cards = fixture.coder.canopy_cards().await;

	let merge = cards.iter().find(|card| card.call_id == "review-merge:1").unwrap();
	assert_eq!(
		merge.pull_request.as_deref(),
		Some("https://github.com/team/app/pull/7")
	);
}
