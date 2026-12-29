//! With the OpenCode that is installed, in the real sandbox. Only the model is
//! made up: a server on this PC that answers with what a test lists.

use std::sync::Mutex;

use moon_core::WorkspaceRegistry;
use moon_protocol::coder_models::{CoderProviderConfig, ProviderKind};
use tokio::io::AsyncReadExt;
use tokio::sync::broadcast;

use super::super::{CoderHandle, CoderModels};
use super::*;
use crate::event::{CoderEvent, CoderEventEnvelope};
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
type Asked = Arc<Mutex<Vec<Value>>>;

async fn model_server(answers: Vec<Value>) -> (String, Asked) {
	let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
	let address = format!("http://{}/v1", listener.local_addr().unwrap());
	let asked = Asked::default();
	let (kept, answers) = (asked.clone(), Arc::new(Mutex::new(answers.into_iter())));
	tokio::spawn(async move {
		while let Ok((stream, _)) = listener.accept().await {
			tokio::spawn(answer_one(stream, kept.clone(), answers.clone()));
		}
	});
	(address, asked)
}

async fn answer_one(mut stream: tokio::net::TcpStream, asked: Asked, answers: Arc<Mutex<std::vec::IntoIter<Value>>>) {
	let Some(body) = read_body(&mut stream).await else {
		return;
	};
	// A request without tools only wants a title.
	let is_title = body["tools"].as_array().is_none_or(Vec::is_empty);
	let delta = if is_title {
		says("A title")
	} else {
		asked.lock().unwrap().push(body["messages"].clone());
		answers.lock().unwrap().next().unwrap_or_else(|| says("Done."))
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
			if !head.to_lowercase().contains("content-length") {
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
		let (address, asked) = model_server(answers).await;
		let folder = tempfile::TempDir::new().unwrap();
		let root = folder.path().canonicalize().unwrap();
		let (project, data) = (root.join("project"), root.join("data"));
		for made in [&project, &data] {
			std::fs::create_dir(made).unwrap();
		}
		std::fs::write(project.join("a.txt"), "one\ntwo\n").unwrap();
		std::fs::write(project.join("AGENTS.md"), "Be kind.\n").unwrap();
		let coder = coder_for(&project, &data, &address).await;
		if !sandbox_works(&coder).await {
			eprintln!("skipped: the sandbox doesn't work here");
			return None;
		}
		coder.new_session().await.unwrap();
		let events = coder.subscribe();
		Some(Scene {
			coder,
			project,
			data,
			asked,
			events,
			_folder: folder,
		})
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
		self.asked.lock().unwrap().last().unwrap().to_string()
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
}

/// The server OpenCode is given, on its own: it needs no OpenCode to test.
mod graph_server {
	use super::*;
	use crate::runner::graph_mcp::GraphServer;

	async fn post(url: &str, key: Option<&str>, body: Value) -> (u16, Value) {
		let mut request = reqwest::Client::new().post(url).json(&body);
		if let Some(key) = key {
			request = request.header("authorization", format!("Bearer {key}"));
		}
		let response = request.send().await.unwrap();
		let status = response.status().as_u16();
		(status, response.json().await.unwrap_or(Value::Null))
	}

	async fn started() -> (GraphServer, String, String, tempfile::TempDir) {
		let place = tempfile::TempDir::new().unwrap();
		let root = place.path().canonicalize().unwrap();
		let (project, data) = (root.join("project"), root.join("data"));
		for made in [&project, &data] {
			std::fs::create_dir(made).unwrap();
		}
		let coder = coder_for(&project, &data, "http://127.0.0.1:1").await;
		let folder = coder.state.workspaces.active_folder().await.unwrap();
		let server = GraphServer::start(coder.state.clone(), folder).await.unwrap();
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
		let (server, url, key, _place) = started().await;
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
	async fn a_call_is_answered_from_the_projects_graph() {
		let (_server, url, key, _place) = started().await;
		let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "code_graph", "arguments": { "name": "" } } });
		let (_, answer) = post(&url, Some(&key), call).await;
		// The tool itself refused an empty name, so it was reached.
		assert_eq!(answer["result"]["isError"], json!(true));
		assert!(answer["result"]["content"][0]["text"]
			.as_str()
			.unwrap()
			.contains("`name` is missing"));
	}
}
