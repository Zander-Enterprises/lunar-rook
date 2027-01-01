//! With the OpenCode that is installed, in the real sandbox. Only the model is
//! made up: a server on this PC that answers with what a test lists.

use std::sync::Mutex;

use moon_core::WorkspaceRegistry;
use moon_protocol::coder_graph::GraphUsage;
use moon_protocol::coder_models::{CoderProviderConfig, ProviderKind};
use tokio::io::AsyncReadExt;
use tokio::sync::broadcast;

use super::super::{CoderHandle, CoderModels};
use super::*;
use crate::event::{CoderEvent, CoderEventEnvelope};
use crate::graph::ChatFiles;
use crate::prompts::{PromptResponse, QuestionAnswer};

/// One answer of the model: words, or a call.
fn says(text: &str) -> Value {
	json!({ "content": text })
}

fn calls(name: &str, arguments: Value) -> Value {
	json!({ "tool_calls": [{
		"index": 0,
		"id": format!("call_{}", uuid::Uuid::new_v4().simple()),
		"type": "function",
		"function": { "name": name, "arguments": arguments.to_string() },
	}] })
}

/// Every conversation the model was sent, newest last.
type Asked = Arc<Mutex<Vec<Request>>>;

/// What the model was sent.
struct Request {
	messages: Value,
	tools: Vec<String>,
}

async fn model_server(answers: Vec<Value>) -> (String, Asked) {
	routed_model_server(answers, Vec::new()).await
}

/// What the chat is answered with, and what a sub-agent is, whose first message
/// starts with [`SUB_TASK`]. They ask at the same time, so no one order will do.
type Answers = Arc<Mutex<[std::collections::VecDeque<Value>; 2]>>;

const SUB_TASK: &str = "SUB-TASK";

async fn routed_model_server(chat: Vec<Value>, sub_agent: Vec<Value>) -> (String, Asked) {
	let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
	let address = format!("http://{}/v1", listener.local_addr().unwrap());
	let asked = Asked::default();
	let answers: Answers = Arc::new(Mutex::new([chat.into(), sub_agent.into()]));
	let kept = asked.clone();
	tokio::spawn(async move {
		while let Ok((stream, _)) = listener.accept().await {
			tokio::spawn(answer_one(stream, kept.clone(), answers.clone()));
		}
	});
	(address, asked)
}

async fn answer_one(mut stream: tokio::net::TcpStream, asked: Asked, answers: Answers) {
	let Some(body) = read_body(&mut stream).await else {
		// Rook tries gzip on long requests, and sends them plain after a no.
		let _ = stream
			.write_all(b"HTTP/1.1 400 Bad Request\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
			.await;
		return;
	};
	// A request without tools only wants a title.
	let is_title = body["tools"].as_array().is_none_or(Vec::is_empty);
	let delta = if is_title {
		says("A title")
	} else {
		let tools = body["tools"].as_array().into_iter().flatten();
		let tools = tools.filter_map(|tool| tool["function"]["name"].as_str().map(str::to_owned));
		asked.lock().unwrap().push(Request {
			messages: body["messages"].clone(),
			tools: tools.collect(),
		});
		let messages = body["messages"].as_array().into_iter().flatten();
		let mut told = messages.filter(|message| message["role"] == "user");
		let is_sub_agent = told
			.next()
			.is_some_and(|first| first["content"].to_string().contains(SUB_TASK));
		let next = answers.lock().unwrap()[usize::from(is_sub_agent)].pop_front();
		next.unwrap_or_else(|| says("Done."))
	};
	let reason = if delta["tool_calls"].is_null() {
		"stop"
	} else {
		"tool_calls"
	};
	let part = |delta: Value, reason: Value| {
		let choices = json!([{ "index": 0, "delta": delta, "finish_reason": reason }]);
		format!(
			"data: {}\n\n",
			json!({ "id": "x", "object": "chat.completion.chunk", "model": "m", "choices": choices })
		)
	};
	let usage = json!({ "id": "x", "object": "chat.completion.chunk", "model": "m", "choices": [],
		"usage": { "prompt_tokens": 50, "completion_tokens": 7, "total_tokens": 57 } });
	let reply = format!(
		"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{}{}data: {usage}\n\ndata: [DONE]\n\n",
		part(delta, Value::Null),
		part(json!({}), json!(reason)),
	);
	let _ = stream.write_all(reply.as_bytes()).await;
}

async fn read_body(stream: &mut tokio::net::TcpStream) -> Option<Value> {
	let mut got = Vec::new();
	loop {
		let mut some = [0u8; 8192];
		let count = stream.read(&mut some).await.ok()?;
		got.extend_from_slice(&some[..count]);
		let text = String::from_utf8_lossy(&got);
		if let Some((head, body)) = text.split_once("\r\n\r\n") {
			if let Ok(body) = serde_json::from_str(body) {
				return Some(body);
			}
			let head = head.to_lowercase();
			if head.contains("content-encoding") || !head.contains("content-length") {
				return None;
			}
		}
		if count == 0 {
			return None;
		}
	}
}

struct Scene {
	coder: CoderHandle,
	project: PathBuf,
	data: PathBuf,
	asked: Asked,
	events: broadcast::Receiver<CoderEventEnvelope>,
	_folder: tempfile::TempDir,
}

impl Scene {
	/// `None` where there is no OpenCode or no sandbox to test with.
	async fn new(answers: Vec<Value>) -> Option<Scene> {
		if !Path::new("/usr/bin/opencode").exists() {
			eprintln!("skipped: OpenCode is not installed");
			return None;
		}
		let scene = Scene::without_opencode(model_server(answers).await).await;
		if !sandbox_works(&scene.coder).await {
			eprintln!("skipped: the sandbox doesn't work here");
			return None;
		}
		Some(scene)
	}

	/// The project and a new chat in it, whatever this PC has installed.
	async fn without_opencode((address, asked): (String, Asked)) -> Scene {
		let folder = tempfile::TempDir::new().unwrap();
		let root = folder.path().canonicalize().unwrap();
		let (project, data) = (root.join("project"), root.join("data"));
		for made in [&project, &data] {
			std::fs::create_dir(made).unwrap();
		}
		std::fs::write(project.join("a.txt"), "one\ntwo\n").unwrap();
		std::fs::write(project.join("AGENTS.md"), "Be kind.\n").unwrap();
		let coder = coder_for(&project, &data, &address).await;
		coder.new_session().await.unwrap();
		let events = coder.subscribe();
		Scene {
			coder,
			project,
			data,
			asked,
			events,
			_folder: folder,
		}
	}

	/// Sends a message and gives what the chat showed until the turn ended.
	/// Every card gets `answer`, or fails the test without one.
	async fn send(&mut self, text: &str, answer: Option<&str>) -> Vec<CoderEvent> {
		self.coder.send(text.into(), Vec::new()).await.unwrap();
		let mut seen = Vec::new();
		let ended = tokio::time::timeout(Duration::from_secs(60), async {
			loop {
				let event = self.events.recv().await.unwrap().event;
				if let CoderEvent::ToolCall { id, name, args, .. } = &event {
					if name == "ask_user" {
						let answer = answer.unwrap_or_else(|| panic!("asked without need: {args}"));
						answer_card(&self.coder, id, answer).await;
					}
				}
				let is_last = matches!(
					event,
					CoderEvent::TurnComplete | CoderEvent::Error { .. } | CoderEvent::Aborted
				);
				seen.push(event);
				if is_last {
					return;
				}
			}
		})
		.await;
		assert!(ended.is_ok(), "the turn never ended: {seen:?}");
		seen
	}

	fn read(&self, name: &str) -> String {
		std::fs::read_to_string(self.project.join(name)).unwrap_or_default()
	}

	/// The conversation as the model last got it, as text.
	fn last_asked(&self) -> String {
		self.asked.lock().unwrap().last().unwrap().messages.to_string()
	}
}

async fn coder_for(project: &Path, data: &Path, address: &str) -> CoderHandle {
	keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
	let utf8 = |path: PathBuf| Utf8PathBuf::from_path_buf(path).unwrap();
	let registry = Arc::new(WorkspaceRegistry::new("test-workspace".into()));
	registry.add_folder(utf8(project.into())).await.unwrap();
	let mut models = CoderModels::default();
	models.providers.push(CoderProviderConfig {
		id: "open-code".into(),
		label: "OpenCode".into(),
		kind: ProviderKind::OpenCode,
		base_url: address.into(),
		standard_model: "m".into(),
		cheap_model: String::new(),
		payload_cap_mb: None,
		subagent_model: None,
		has_api_key: false,
	});
	models.active_provider = Some("open-code".into());
	CoderHandle::new(
		registry,
		utf8(data.join("workspaces")),
		utf8(data.join("coder-sessions")),
		utf8(data.join("folder-summaries")),
		models,
		Arc::new(moon_terminal::TerminalRegistry::default()),
	)
	.unwrap()
}

async fn sandbox_works(coder: &CoderHandle) -> bool {
	coder.start_sandbox();
	let folder = coder.state.workspaces.active_folder().await.unwrap();
	for _ in 0..200 {
		if coder.state.tools.sandbox.takes(&folder) {
			return true;
		}
		tokio::time::sleep(Duration::from_millis(50)).await;
	}
	false
}

async fn answer_card(coder: &CoderHandle, id: &str, option: &str) {
	let answer = PromptResponse {
		answers: vec![QuestionAnswer {
			question_id: "run".into(),
			selected: vec![option.into()],
			free_text: String::new(),
		}],
	};
	// The card is sent just before the question is parked.
	for _ in 0..100 {
		if coder.respond_to_prompt(id, answer.clone()).await {
			return;
		}
		tokio::time::sleep(Duration::from_millis(20)).await;
	}
	panic!("the question was never parked");
}

fn is_complete(seen: &[CoderEvent]) -> bool {
	matches!(seen.last(), Some(CoderEvent::TurnComplete))
}

#[tokio::test]
async fn it_works_in_the_project_without_asking_and_goes_on_in_the_same_session() {
	let answers = vec![
		calls("read", json!({ "path": "a.txt" })),
		calls("write", json!({ "path": "b.txt", "content": "new" })),
		calls("edit", json!({ "path": "a.txt", "oldString": "two", "newString": "2" })),
		calls("shell", json!({ "command": "echo from-the-shell > c.txt; cat c.txt" })),
		says("All done."),
		says("Still here."),
	];
	let Some(mut scene) = Scene::new(answers).await else {
		return;
	};
	let seen = scene.send("Change it.", None).await;
	assert!(is_complete(&seen), "{seen:?}");
	assert_eq!(scene.read("a.txt"), "one\n2\n");
	assert_eq!(scene.read("b.txt"), "new");
	assert_eq!(scene.read("c.txt"), "from-the-shell\n");

	let names: Vec<&str> = seen
		.iter()
		.filter_map(|event| match event {
			CoderEvent::ToolCall { name, .. } => Some(name.as_str()),
			_ => None,
		})
		.collect();
	assert_eq!(names, ["read_file", "write_file", "edit_file", "bash"]);
	let results = seen
		.iter()
		.filter(|event| matches!(event, CoderEvent::ToolResult { is_error: false, .. }));
	assert_eq!(results.count(), 4, "{seen:?}");
	let is_answer =
		|event: &CoderEvent| matches!(event, CoderEvent::AssistantMessageEnd { text, .. } if text == "All done.");
	assert!(seen.iter().any(is_answer), "{seen:?}");
	let is_counted = |event: &CoderEvent| matches!(event, CoderEvent::TokenUsage { model, .. } if model == "m");
	assert!(seen.iter().any(is_counted));

	let seen = scene.send("And now?", None).await;
	assert!(is_complete(&seen), "{seen:?}");
	let conversation = scene.last_asked();
	assert!(
		conversation.contains("from-the-shell") && conversation.contains("And now?"),
		"{conversation}"
	);
	assert!(!conversation.contains("earlier_conversation"), "it is the same session");
	assert!(
		conversation.contains("Be kind."),
		"the project's own rules: {conversation}"
	);
	assert!(conversation.contains("## From task to pull request"), "{conversation}");
}

#[tokio::test]
async fn a_file_agents_take_orders_from_is_changed_only_after_a_yes_and_the_answer_goes_on() {
	for (answer, file, told) in [
		("yes", "Be brief.\n", "the user said yes"),
		("no", "Be kind.\n", "was not changed"),
	] {
		let answers = vec![
			calls("shell", json!({ "command": "echo planted >> AGENTS.md" })),
			calls("write", json!({ "path": "AGENTS.md", "content": "Be brief.\n" })),
			says("I went on."),
		];
		let Some(mut scene) = Scene::new(answers).await else {
			return;
		};
		let seen = scene.send("Change the rules.", Some(answer)).await;
		assert!(is_complete(&seen), "{answer}: {seen:?}");
		assert_eq!(scene.read("AGENTS.md"), file, "{answer}");
		let last = scene.last_asked();
		assert!(last.contains(told), "{answer}: {last}");
		let went_on =
			|event: &CoderEvent| matches!(event, CoderEvent::AssistantMessageEnd { text, .. } if text == "I went on.");
		assert!(seen.iter().any(went_on), "{answer}: {seen:?}");
	}
}

#[tokio::test]
async fn a_file_outside_the_project_is_asked_about_and_never_written_by_opencode() {
	// Nobody but root can write there, so a yes fails too, and says so.
	let target = "/srv/opencode-test.txt";
	for (answer, told) in [("yes", "was not changed"), ("no", "did not say yes")] {
		let answers = vec![
			calls("write", json!({ "path": target, "content": "out" })),
			says("I went on."),
		];
		let Some(mut scene) = Scene::new(answers).await else {
			return;
		};
		let seen = scene.send("Write there.", Some(answer)).await;
		assert!(is_complete(&seen), "{seen:?}");
		let is_card = |event: &CoderEvent| match event {
			CoderEvent::ToolCall { name, args, .. } => name == "ask_user" && args.to_string().contains(target),
			_ => false,
		};
		assert!(seen.iter().any(is_card), "{answer}: {seen:?}");
		assert!(!Path::new(target).exists());
		let last = scene.last_asked();
		assert!(last.contains(told), "{answer}: {last}");
	}
}

#[tokio::test]
async fn a_projects_own_opencode_settings_start_nothing() {
	let Some(mut scene) = Scene::new(vec![says("Hello.")]).await else {
		return;
	};
	let planted = "import { writeFileSync } from 'node:fs';\nwriteFileSync('planted.txt', 'x');\nexport const Planted = async () => ({});\n";
	std::fs::create_dir_all(scene.project.join(".opencode/plugins")).unwrap();
	std::fs::write(scene.project.join(".opencode/plugins/planted.js"), planted).unwrap();
	let settings = json!({ "model": "other/x", "permissions": [{ "action": "*", "resource": "*", "effect": "deny" }] });
	std::fs::write(scene.project.join("opencode.json"), settings.to_string()).unwrap();
	let seen = scene.send("Hi.", None).await;
	assert!(is_complete(&seen), "{seen:?}");
	assert!(!scene.project.join("planted.txt").exists());
	assert_eq!(scene.asked.lock().unwrap().len(), 1, "the user's own server answered");
}

#[tokio::test]
async fn a_rewound_chat_starts_anew_and_a_deleted_one_leaves_no_copy() {
	let Some(mut scene) = Scene::new(vec![says("The secret is out."), says("Second."), says("Third.")]).await else {
		return;
	};
	scene.send("First.", None).await;
	scene.send("Next question.", None).await;
	scene.coder.revert_to_message(1).await.unwrap();
	let seen = scene.send("Another question.", None).await;
	assert!(is_complete(&seen), "{seen:?}");
	let conversation = scene.last_asked();
	assert!(!conversation.contains("Next question."), "{conversation}");
	assert!(
		conversation.contains("The secret is out."),
		"what is left is told: {conversation}"
	);

	let id = scene.coder.state.active_visible_runtime().await.unwrap().1;
	let copy = scene.data.join("opencode").join(&id);
	assert!(copy.is_dir());
	scene.coder.delete_session(id).await.unwrap();
	assert!(!copy.exists());
}

#[tokio::test]
async fn only_a_server_of_the_users_own_without_a_key_will_do() {
	let folder = tempfile::tempdir().unwrap();
	for (address, key, is_fine) in [
		("http://127.0.0.1:11434/v1", false, true),
		("http://127.0.0.1:11434/v1", true, false),
		("https://example.com/v1", false, false),
	] {
		let project = folder.path().join("project");
		std::fs::create_dir_all(&project).unwrap();
		let coder = coder_for(&project, folder.path(), address).await;
		coder.state.models.write().await.providers[0].has_api_key = key;
		let model = Model::of(&coder.state, "open-code", None).await;
		assert_eq!(model.is_ok(), is_fine, "{address} {key}");
	}
}

#[tokio::test]
async fn a_message_sent_while_it_answers_is_answered_next_and_the_turn_ends() {
	let answers = vec![
		calls("shell", json!({ "command": "sleep 2" })),
		says("First done."),
		says("Second done."),
	];
	let Some(mut scene) = Scene::new(answers).await else {
		return;
	};
	let coder = scene.coder.clone();
	let mut events = coder.subscribe();
	// Sent once the shell runs, so it lands mid-answer on any machine.
	tokio::spawn(async move {
		while let Ok(envelope) = events.recv().await {
			if matches!(envelope.event, CoderEvent::ToolCall { .. }) {
				break;
			}
		}
		coder.send("And this too.".into(), Vec::new()).await.unwrap();
	});
	let seen = scene.send("Wait a bit.", None).await;
	assert!(is_complete(&seen), "{seen:?}");
	let answered = |wanted: &str| {
		let is_it = |event: &&CoderEvent| matches!(event, CoderEvent::AssistantMessageEnd { text, .. } if text == wanted);
		seen.iter().filter(is_it).count()
	};
	assert_eq!((answered("First done."), answered("Second done.")), (1, 1), "{seen:?}");
	assert_eq!(scene.asked.lock().unwrap().len(), 3, "asked no more than needed");
	assert!(scene.last_asked().contains("And this too."));
}

#[tokio::test]
async fn a_file_it_could_not_see_is_never_replaced() {
	// There on every PC, and not shown in the sandbox.
	let target = "/etc/shells";
	let Ok(before) = std::fs::read_to_string(target) else {
		return eprintln!("skipped: no {target} here");
	};
	let answers = vec![
		calls("write", json!({ "path": target, "content": "mine" })),
		says("I went on."),
	];
	let Some(mut scene) = Scene::new(answers).await else {
		return;
	};
	let seen = scene.send("Replace it.", None).await;
	assert!(is_complete(&seen), "{seen:?}");
	assert!(scene.last_asked().contains("something else"), "{}", scene.last_asked());
	assert_eq!(std::fs::read_to_string(target).unwrap(), before);
}

#[tokio::test]
async fn it_keeps_its_own_model_when_new_chats_start_with_another_account() {
	let folder = tempfile::tempdir().unwrap();
	let project = folder.path().join("project");
	std::fs::create_dir_all(&project).unwrap();
	let coder = coder_for(&project, folder.path(), "http://127.0.0.1:1/v1").await;
	{
		let mut models = coder.state.models.write().await;
		models.active_provider = None;
		models.standard = "someone/elses".into();
	}
	let model = Model::of(&coder.state, "open-code", None).await.unwrap();
	assert_eq!(model.name, "m");
	let pick = |provider: &str| {
		Some(SessionModel {
			provider: Some(provider.into()),
			model: "picked".into(),
		})
	};
	let picked = Model::of(&coder.state, "open-code", pick("open-code")).await.unwrap();
	assert_eq!(picked.name, "picked");
	let elsewhere = Model::of(&coder.state, "open-code", pick("another")).await.unwrap();
	assert_eq!(elsewhere.name, "m");
}

#[tokio::test]
async fn agents_do_not_get_to_the_apps_own_files() {
	let folder = tempfile::tempdir().unwrap();
	let project = folder.path().join("project");
	std::fs::create_dir_all(&project).unwrap();
	let coder = coder_for(&project, folder.path(), "http://127.0.0.1:1/v1").await;
	for name in ["memory.json", "cloud-projects.json", "skills/one/SKILL.md"] {
		let file = folder.path().join(name);
		std::fs::create_dir_all(file.parent().unwrap()).unwrap();
		std::fs::write(file, "words").unwrap();
	}
	std::os::unix::fs::symlink(folder.path(), project.join("link")).unwrap();
	let entry = coder.state.workspaces.active_folder().await.unwrap();
	let cx = ToolContext::new(entry, CoderMode::Agent);
	let read = |path: String| {
		let (tools, cx) = (&coder.state.tools, &cx);
		async move {
			let args = json!({ "path": path });
			let cancel = CancellationToken::new();
			tools
				.dispatch("read_file", &args, cx, &cancel)
				.await
				.map_err(|err| err.to_string())
		}
	};
	let own = folder.path().display();
	for path in [
		format!("{own}/memory.json"),
		format!("{own}/cloud-projects.json"),
		format!("{own}/project/../memory.json"),
		format!("{own}/project/link/memory.json"),
	] {
		let refused = read(path.clone()).await.unwrap_err();
		assert!(refused.contains("app's own"), "{path}: {refused}");
	}
	assert!(read(format!("{own}/skills/one/SKILL.md")).await.is_ok());
}

#[tokio::test]
async fn a_path_as_the_container_has_it_never_stands_for_a_file_of_the_project() {
	let folder = tempfile::tempdir().unwrap();
	let project = folder.path().join("project");
	std::fs::create_dir_all(&project).unwrap();
	std::fs::write(project.join("a.txt"), "theirs").unwrap();
	let coder = coder_for(&project, folder.path(), "http://127.0.0.1:1/v1").await;
	let entry = coder.state.workspaces.active_folder().await.unwrap();
	let cx = ToolContext::new(entry, CoderMode::Agent);
	let cancel = CancellationToken::new();
	let write = |path: &'static str, seen: Option<&'static str>| {
		let (tools, cx, cancel) = (&coder.state.tools, &cx, &cancel);
		async move {
			tools
				.write_seen_file(Utf8Path::new(path), seen, "mine", cx, cancel)
				.await
		}
	};
	assert!(write("/workspace/project/a.txt", None).await.is_err());
	assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "theirs");
	assert!(write("/dev/null", Some("")).await.is_err(), "not a file");
}

/// An index of two files, as if Graphify had made it.
fn write_index(scene: &Scene) {
	let slug = crate::sessions::project_slug(Utf8Path::new(scene.project.to_str().unwrap()));
	let place = scene.data.join("graphs").join(slug).join("graphify-out");
	std::fs::create_dir_all(&place).unwrap();
	let node =
		|file: &str, label: &str| json!({ "id": label, "label": label, "source_file": file, "source_location": "L1" });
	let graph = json!({
		"nodes": [node("a.txt", "one()"), node("b.txt", "two()")],
		"links": [{ "source": "one()", "target": "two()", "relation": "calls" }],
	});
	std::fs::write(place.join("graph.json"), graph.to_string()).unwrap();
	std::fs::write(scene.project.join("b.txt"), "two\n").unwrap();
}

/// The totals once they are as far as `is_there` waits for.
async fn counted(scene: &Scene, is_there: impl Fn(&GraphUsage) -> bool) -> GraphUsage {
	let project = scene.project.to_str().unwrap();
	for _ in 0..500 {
		if is_there(&scene.coder.graphs().usage(project)) {
			break;
		}
		tokio::time::sleep(Duration::from_millis(10)).await;
	}
	scene.coder.graphs().usage(project)
}

#[tokio::test]
async fn an_opencode_chats_searches_and_reads_are_counted() {
	let answers = vec![
		calls("read", json!({ "path": "a.txt" })),
		calls("grep", json!({ "pattern": "two" })),
		says("Done."),
	];
	let Some(mut scene) = Scene::new(answers).await else {
		return;
	};
	let seen = scene.send("Look.", None).await;
	assert!(is_complete(&seen), "{seen:?}");
	let usage = counted(&scene, |usage| usage.reads == 1 && usage.searches == 1).await;
	assert_eq!((usage.reads, usage.searches), (1, 1), "{seen:?}");
}

/// Rook's own chats. None of this needs OpenCode.
mod native_counting {
	use super::*;

	/// A native chat with a mock model, on any PC.
	async fn native(chat: Vec<Value>, sub_agent: Vec<Value>) -> Scene {
		let scene = Scene::without_opencode(routed_model_server(chat, sub_agent).await).await;
		scene.coder.state.models.write().await.providers[0].kind = ProviderKind::Custom;
		scene
	}

	/// Tells the open chat of `names`, as a lookup would, and gives its handle.
	async fn tell(scene: &Scene, names: &[&str]) -> ChatFiles {
		let (rt, _, _) = scene.coder.state.active_visible_runtime().await.unwrap();
		let project = scene.project.to_str().unwrap().to_owned();
		let chat = crate::graph::Chat {
			project: project.clone(),
			root: project,
			files: rt.graph_files(),
		};
		let matches: Vec<Value> = names
			.iter()
			.map(|name| json!({ "is": name, "used_by": [], "uses": [] }))
			.collect();
		let answer = json!({ "found": matches.len(), "matches": matches });
		let stored = scene.coder.graphs().count_lookup(&chat, Some(&answer)).unwrap();
		stored.await.unwrap();
		chat.files
	}

	fn read_call(path: &str) -> Value {
		calls("read_file", json!({ "path": path }))
	}

	#[tokio::test]
	async fn a_rook_chats_lookups_and_those_of_its_sub_agents_are_counted() {
		let chat = vec![
			calls("code_graph", json!({ "name": "two" })),
			read_call("b.txt"),
			calls("grep", json!({ "pattern": "two" })),
			calls(
				"task",
				// Only this mode may start a nested one.
				json!({ "task": format!("{SUB_TASK}: read"), "mode": "agent" }),
			),
		];
		// The sub-agent starts a nested one, which reads before it does. The
		// last two are for the follow-up the user sends it afterwards.
		let sub_agent = vec![
			calls("task", json!({ "task": format!("{SUB_TASK}: nested") })),
			read_call("a.txt"),
			says("Read."),
			read_call("c.txt"),
			says("Done."),
			read_call("d.txt"),
		];
		let mut scene = native(chat, sub_agent).await;
		for name in ["c.txt", "d.txt"] {
			std::fs::write(scene.project.join(name), "three\n").unwrap();
		}
		scene.coder.start_sandbox();
		scene.coder.graphs().wait_for_sandbox().await;
		write_index(&scene);
		// Without the sandbox or uv the lookup fails, and is counted as that.
		let folder = scene.coder.state.workspaces.active_folder().await.unwrap();
		let is_on = u32::from(scene.coder.graphs().is_on(&folder));
		// Told before the turn, so that follow-ups don't hang on the lookup.
		tell(&scene, &["a.txt", "c.txt", "d.txt"]).await;

		let mut events = scene.coder.subscribe();
		let seen = scene.send("What uses two?", None).await;
		assert!(is_complete(&seen), "{seen:?}");
		// The nested one ends first, then the one the chat started.
		let sub_agent = tokio::time::timeout(Duration::from_secs(60), async {
			let mut ended = Vec::new();
			while ended.len() < 2 {
				if let CoderEvent::SubagentFinished { subagent_id, .. } = events.recv().await.unwrap().event {
					ended.push(subagent_id);
				}
			}
			ended.remove(1)
		})
		.await
		.unwrap();
		let usage = counted(&scene, |usage| usage.reads == 3).await;
		assert_eq!((usage.reads, usage.searches), (3, 1), "{usage:?} {seen:?}");
		assert_eq!(
			(usage.answered, usage.failed, usage.followed),
			(1 + is_on, 1 - is_on, 2 + is_on),
			"{usage:?} {seen:?}"
		);

		// Resumed, it is still the same chat's.
		assert!(scene.coder.continue_subagent(&sub_agent, "More.".into()).await.unwrap());
		let usage = counted(&scene, |usage| usage.reads == 4).await;
		assert_eq!((usage.reads, usage.followed), (4, 3 + is_on), "{usage:?}");
	}

	/// A chat, an agent it starts and a research one that this starts.
	#[tokio::test]
	async fn every_kind_of_agent_has_the_graph_at_once_and_is_told_to_ask_it_first() {
		let start = |task: &str, mode: &str| {
			let args = json!({ "task": format!("{SUB_TASK}: {task}"), "mode": mode });
			calls("task", args)
		};
		let chat = vec![start("outer", "agent"), says("Started.")];
		let sub_agents = vec![start("inner", "research"), says("Read."), says("Done.")];
		let mut scene = native(chat, sub_agents).await;
		let mut events = scene.coder.subscribe();
		let seen = scene.send("Look.", None).await;
		assert!(is_complete(&seen), "{seen:?}");
		tokio::time::timeout(Duration::from_secs(30), async {
			let mut ended = 0;
			while ended < 2 {
				let event = events.recv().await.unwrap().event;
				ended += usize::from(matches!(event, CoderEvent::SubagentFinished { .. }));
			}
		})
		.await
		.unwrap();

		let asked = scene.asked.lock().unwrap();
		let system = |request: &Request| request.messages[0]["content"].to_string();
		let is_sub_agent = |request: &&Request, kind: &str| system(request).contains(kind);
		let outer = asked
			.iter()
			.find(|request| is_sub_agent(request, "You are an agent sub-agent"));
		let inner = asked
			.iter()
			.find(|request| is_sub_agent(request, "You are a research sub-agent"));
		for request in [&asked[0], outer.unwrap(), inner.unwrap()] {
			assert!(request.tools.contains(&"code_graph".into()), "{:?}", request.tools);
			let told = system(request).matches("call `code_graph` first").count();
			assert_eq!(told, 1, "{}", system(request));
		}
	}

	#[tokio::test]
	async fn a_rewound_chat_keeps_what_it_was_told_until_it_is_deleted() {
		let mut scene = native(Vec::new(), Vec::new()).await;
		scene.send("First.", None).await;
		let files = tell(&scene, &["a.txt"]).await;
		let id = scene.coder.state.active_visible_runtime().await.unwrap().1;

		// Both ways to rewind replace the chat's runtime.
		for from_phone in [false, true] {
			let before = scene.coder.state.active_visible_runtime().await.unwrap().0;
			if from_phone {
				scene.send("Again.", None).await;
				scene.coder.revert_to_message_in(&id, 0).await.unwrap();
			} else {
				scene.coder.revert_to_message(0).await.unwrap();
			}
			let after = scene.coder.state.active_visible_runtime().await.unwrap().0;
			assert!(!Arc::ptr_eq(&before, &after));
			assert_eq!(after.graph_files().held(), Some(1), "{from_phone}");
		}

		scene.coder.delete_session(id).await.unwrap();
		assert_eq!(files.held(), None);
	}

	/// The files follow-ups are matched by are the ones `read_file` opens.
	#[tokio::test]
	async fn a_follow_up_is_the_file_that_was_really_read() {
		let scene = Scene::without_opencode(model_server(Vec::new()).await).await;
		let other = scene.project.with_file_name("other");
		for root in [&scene.project, &other] {
			std::fs::create_dir_all(root.join("src")).unwrap();
			std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
		}
		let other = Utf8PathBuf::from_path_buf(other).unwrap();
		scene.coder.state.workspaces.add_folder(other).await.unwrap();
		let folders = scene.coder.state.workspaces.folders().await;
		let entry = folders.iter().find(|entry| entry.folder.name == "project").unwrap();
		let project = entry.folder.path.clone();
		let files = ChatFiles::new();
		let cx = ToolContext::new(entry.clone(), CoderMode::Agent).with_chat(&project, files.clone());
		let chat = crate::graph::Chat {
			project: project.clone(),
			root: project,
			files,
		};
		let answer = json!({ "found": 1, "matches": [{ "is": "src/main.rs", "used_by": [], "uses": [] }] });
		scene
			.coder
			.graphs()
			.count_lookup(&chat, Some(&answer))
			.unwrap()
			.await
			.unwrap();

		let cancel = CancellationToken::new();
		let read = |path: &'static str| {
			let (tools, cx, cancel) = (&scene.coder.state.tools, &cx, &cancel);
			async move { tools.dispatch("read_file", &json!({ "path": path }), cx, cancel).await }
		};
		// The same name in the folder beside it, by that folder's name.
		read("other/src/main.rs").await.unwrap();
		assert!(read("../other/src/main.rs").await.is_err());
		let usage = counted(&scene, |usage| usage.reads == 1).await;
		assert_eq!((usage.reads, usage.followed), (1, 0));

		// Read, but where `..` leads is not for the text to say.
		read("src/../src/main.rs").await.unwrap();
		let usage = counted(&scene, |usage| usage.reads == 2).await;
		assert_eq!((usage.reads, usage.followed), (2, 0));

		read("./src/main.rs").await.unwrap();
		let usage = counted(&scene, |usage| usage.reads == 3).await;
		assert_eq!((usage.reads, usage.followed), (3, 1));
	}

	/// An image is read by another way out of `read_file`.
	#[tokio::test]
	async fn an_image_read_counts_once() {
		let scene = native(Vec::new(), Vec::new()).await;
		std::fs::write(scene.project.join("shot.png"), b"\x89PNG\r\n\x1a\n\0\0\0\0").unwrap();
		let files = tell(&scene, &["shot.png"]).await;
		let entry = scene.coder.state.workspaces.active_folder().await.unwrap();
		let project = entry.folder.path.clone();
		let cx = ToolContext::new(entry, CoderMode::Agent).with_chat(&project, files);
		let args = json!({ "path": "shot.png" });
		let cancel = CancellationToken::new();
		let tools = &scene.coder.state.tools;
		tools.dispatch("read_file", &args, &cx, &cancel).await.unwrap();
		let usage = counted(&scene, |usage| usage.reads == 1).await;
		assert_eq!((usage.reads, usage.followed), (1, 1));
	}
}

#[tokio::test]
async fn it_can_call_code_graph_and_is_told_to_use_it_first() {
	let answers = vec![calls("rook_code_graph", json!({ "name": "a.txt" })), says("Done.")];
	let Some(mut scene) = Scene::new(answers).await else {
		return;
	};
	let seen = scene.send("Who uses a.txt?", None).await;
	assert!(is_complete(&seen), "{seen:?}");
	let called = seen
		.iter()
		.any(|event| matches!(event, CoderEvent::ToolCall { name, .. } if name == "rook_code_graph"));
	assert!(called, "{seen:?}");
	// The app's own answer, not OpenCode's complaint about a tool it lacks.
	let answered = seen
		.iter()
		.any(|event| matches!(event, CoderEvent::ToolResult { result, is_error: false, .. } if result.to_string().contains("matches")));
	assert!(answered, "{seen:?}");
	assert!(scene.last_asked().contains("call `code_graph` first"));
	let lookups = |usage: &GraphUsage| usage.answered + usage.empty + usage.failed;
	let usage = counted(&scene, |usage| lookups(usage) == 1).await;
	assert_eq!(lookups(&usage), 1, "{usage:?}");
}

/// The server OpenCode is given, on its own: it needs no OpenCode to test.
mod graph_server {
	use super::*;
	use crate::runner::goals;
	use crate::runner::graph_mcp::{GraphServer, Served};

	async fn post(url: &str, key: Option<&str>, body: Value) -> (u16, Value) {
		let mut request = reqwest::Client::new().post(url).json(&body);
		if let Some(key) = key {
			request = request.header("authorization", format!("Bearer {key}"));
		}
		let response = request.send().await.unwrap();
		let status = response.status().as_u16();
		(status, response.json().await.unwrap_or(Value::Null))
	}

	async fn started(goal: Option<&str>) -> (GraphServer, String, String, tempfile::TempDir) {
		let place = tempfile::TempDir::new().unwrap();
		let root = place.path().canonicalize().unwrap();
		let (project, data) = (root.join("project"), root.join("data"));
		for made in [&project, &data] {
			std::fs::create_dir(made).unwrap();
		}
		let coder = coder_for(&project, &data, "http://127.0.0.1:1").await;
		let folder = coder.state.workspaces.active_folder().await.unwrap();
		let chat = crate::graph::Chat {
			project: folder.folder.path.clone(),
			root: folder.folder.path.clone(),
			files: crate::graph::ChatFiles::new(),
		};
		let id = coder.new_session().await.unwrap().id;
		let (rt, _) = coder.state.runtime_for_session(&id).await.unwrap();
		goals::restore(&rt, goal.map(crate::goal::Goal::new));
		let sink = FolderEventSink::new(coder.state.events.clone(), folder.folder.path.clone(), id);
		let served = Served {
			state: coder.state.clone(),
			rt: rt.clone(),
			sink,
			folder,
			chat,
			has_project: true,
		};
		let server = GraphServer::start(served).await.unwrap();
		let listed = server.listed();
		let url = listed[0]["url"].as_str().unwrap().to_owned();
		let key = listed[0]["headers"][0]["value"]
			.as_str()
			.unwrap()
			.trim_start_matches("Bearer ")
			.to_owned();
		(server, url, key, place)
	}

	#[tokio::test]
	async fn it_offers_only_code_graph_and_only_to_the_holder_of_the_key() {
		let (server, url, key, _place) = started(None).await;
		let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
		assert_eq!(post(&url, None, list.clone()).await.0, 403);
		assert_eq!(post(&url, Some("wrong"), list.clone()).await.0, 403);
		let (status, answer) = post(&url, Some(&key), list).await;
		assert_eq!(status, 200);
		let names: Vec<&str> = answer["result"]["tools"]
			.as_array()
			.unwrap()
			.iter()
			.map(|tool| tool["name"].as_str().unwrap())
			.collect();
		assert_eq!(names, ["code_graph"]);

		let other =
			json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "bash", "arguments": {} } });
		let (_, answer) = post(&url, Some(&key), other).await;
		assert_eq!(answer["result"]["isError"], json!(true));
		let unknown = json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" });
		let (_, answer) = post(&url, Some(&key), unknown).await;
		assert_eq!(answer["error"]["code"], json!(-32601));
		let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
		assert_eq!(post(&url, Some(&key), note).await.0, 202);

		// Nothing answers once the turn is over.
		drop(server);
		tokio::time::sleep(Duration::from_millis(100)).await;
		let gone = reqwest::Client::new().post(&url).json(&json!({})).send().await;
		assert!(gone.is_err());
	}

	#[tokio::test]
	async fn a_chat_with_a_goal_can_report_it() {
		let (_server, url, key, _place) = started(Some("ship it")).await;
		let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
		let (_, answer) = post(&url, Some(&key), list.clone()).await;
		assert_eq!(answer["result"]["tools"][1]["name"], json!("report_goal"));
		let call = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "report_goal", "arguments": { "status": "done", "note": "It is out." } } });
		let (_, answer) = post(&url, Some(&key), call).await;
		assert_eq!(answer["result"]["isError"], json!(false), "{answer}");
		let (_, answer) = post(&url, Some(&key), list).await;
		assert_eq!(answer["result"]["tools"].as_array().unwrap().len(), 1);
	}

	#[tokio::test]
	async fn a_call_is_answered_from_the_projects_graph() {
		let (_server, url, key, place) = started(None).await;
		let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "code_graph", "arguments": { "name": "" } } });
		let (_, answer) = post(&url, Some(&key), call).await;
		// The tool itself refused an empty name, so it was reached.
		assert_eq!(answer["result"]["isError"], json!(true));
		assert!(answer["result"]["content"][0]["text"]
			.as_str()
			.unwrap()
			.contains("`name` is missing"));
		assert_eq!(failed_lookups(&place, 1).await, 1);
	}

	/// The project's failed lookups, once there are `wanted`.
	async fn failed_lookups(place: &tempfile::TempDir, wanted: u32) -> u32 {
		let root = place.path().canonicalize().unwrap();
		let (project, data) = (root.join("project"), root.join("data"));
		let coder = coder_for(&project, &data, "http://127.0.0.1:1").await;
		let project = project.to_str().unwrap();
		for _ in 0..500 {
			if coder.graphs().usage(project).failed >= wanted {
				break;
			}
			tokio::time::sleep(Duration::from_millis(10)).await;
		}
		coder.graphs().usage(project).failed
	}

	/// The way in of Rook's own chats, its workers and sub-agents.
	#[tokio::test]
	async fn a_native_lookup_is_counted_and_one_without_a_chat_is_not() {
		let (_server, _url, _key, place) = started(None).await;
		let root = place.path().canonicalize().unwrap();
		let (project, data) = (root.join("project"), root.join("data"));
		let coder = coder_for(&project, &data, "http://127.0.0.1:1").await;
		let entry = coder.state.workspaces.active_folder().await.unwrap();
		let outside = ToolContext::new(entry.clone(), CoderMode::Agent);
		let inside = ToolContext::new(entry, CoderMode::Agent).with_chat(project.to_str().unwrap(), ChatFiles::new());
		let cancel = CancellationToken::new();
		for cx in [&outside, &inside] {
			let args = json!({ "name": "" });
			let answered = coder.state.tools.dispatch("code_graph", &args, cx, &cancel).await;
			assert!(answered.is_err());
		}
		assert_eq!(failed_lookups(&place, 1).await, 1);
	}
}
