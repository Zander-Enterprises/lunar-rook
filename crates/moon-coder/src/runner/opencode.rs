//! A turn that OpenCode runs, with a model on one of the user's own computers
//! (ADR 0156). OpenCode lives in the app's sandbox, and the two talk over the
//! Agent Client Protocol: one line of JSON a message, on its stdin and stdout.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use camino::{Utf8Path, Utf8PathBuf};
use moon_core::WorkspaceFolderEntry;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout};
use tokio_util::sync::CancellationToken;

use super::claude_code::{
	collect_stderr, earlier_conversation, persist_header, unanswered_user_messages, TurnTranslator,
};
use super::goals;
use super::graph_mcp::{GraphServer, Served};
use super::silence;
use super::task_flow;
use super::{
	drain_pending_steers, graph_rule_for, read_agent_rules, read_personal_instructions, session_routing_path, CoderState,
	FolderEventSink, SessionRuntime,
};
use crate::error::CoderError;
use crate::graph::Chat;
use crate::inference::ImageAttachment;
use crate::models::SessionModel;
use crate::runner::host_command::owner_asker;
use crate::runner::is_scratch_root;
use crate::sandbox::Extras;
use crate::sessions::OpenCodeSession;
use crate::tools::ToolContext;
use crate::CoderMode;

/// How the config names the user's server. OpenCode's own names would bring
/// models of its makers' choice.
const PROVIDER: &str = "rook";
/// How long OpenCode may take to be ready, and to end after a stop.
const START_LIMIT: Duration = Duration::from_secs(60);
const STOP_GRACE: Duration = Duration::from_secs(5);
/// How often one turn goes on after a call that wasn't made. A model that
/// insists ends it.
const MOST_ROUNDS: usize = 12;

/// Turns off what OpenCode would read or fetch by itself. A project's own
/// settings could name programs to start or another server.
const SWITCHES: [&str; 5] = [
	"OPENCODE_CONFIG_PROJECT_DISABLE",
	"OPENCODE_DISABLE_MODELS_FETCH",
	"OPENCODE_DISABLE_FREE_MODELS",
	"OPENCODE_DISABLE_CLAUDE_CODE",
	"GIT_NO_LAZY_FETCH",
];

/// Where OpenCode keeps its copy of one chat. The settings among it are written
/// by the app and read-only inside.
struct Place {
	root: PathBuf,
}

impl Place {
	fn of(state: &CoderState, session_id: &str) -> Place {
		Place {
			root: folder_of(&state.coder_sessions_dir, session_id).into(),
		}
	}

	fn config(&self) -> PathBuf {
		self.root.join("config")
	}

	/// Data, state, cache and temporary files.
	fn own(&self) -> PathBuf {
		self.root.join("own")
	}

	fn make(&self, config: &Value, instructions: &str) -> std::io::Result<()> {
		let settings = self.config().join("opencode");
		std::fs::create_dir_all(&settings)?;
		for name in ["data", "state", "cache", "tmp"] {
			std::fs::create_dir_all(self.own().join(name))?;
		}
		std::fs::write(settings.join("opencode.json"), config.to_string())?;
		std::fs::write(settings.join("AGENTS.md"), instructions)
	}

	fn variables(&self) -> Vec<(&'static str, PathBuf)> {
		let own = self.own();
		vec![
			("XDG_CONFIG_HOME", self.config()),
			("XDG_DATA_HOME", own.join("data")),
			("XDG_STATE_HOME", own.join("state")),
			("XDG_CACHE_HOME", own.join("cache")),
			("TMPDIR", own.join("tmp")),
		]
	}
}

/// OpenCode's copy of the chat `session_id`, which goes with the chat.
fn folder_of(sessions: &Utf8Path, session_id: &str) -> Utf8PathBuf {
	sessions.with_file_name("opencode").join(session_id)
}

/// Deletes that copy, when its chat is deleted.
pub(super) fn forget(sessions: &Utf8Path, session_id: &str) {
	match std::fs::remove_dir_all(folder_of(sessions, session_id)) {
		Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
			tracing::warn!(%err, "OpenCode's copy of a deleted chat is still there");
		}
		_ => {}
	}
}

/// Which model OpenCode is to use, and where that is.
struct Model {
	name: String,
	base_url: String,
	context: u32,
	sees_images: bool,
}

impl Model {
	/// `pick` is the chat's own choice. Without one for this account it is the
	/// account's model, never that of the account new chats start with.
	async fn of(state: &CoderState, provider_id: &str, pick: Option<SessionModel>) -> Result<Model, CoderError> {
		let models = state.models.read().await;
		let account = models
			.provider(provider_id)
			.ok_or_else(|| CoderError::Internal("the OpenCode account of this chat was removed".into()))?;
		// The sandbox shows OpenCode's settings to the commands it runs, so a key
		// in them would be no secret.
		if account.has_api_key || !crate::cloud::is_own_computer(&account.base_url) {
			return Err(CoderError::Internal(
				"OpenCode runs only with a model server on your own computers that needs no key, such as Ollama".into(),
			));
		}
		let own = pick.filter(|pick| pick.provider.as_deref() == Some(provider_id));
		let own = own.map(|pick| pick.model).filter(|model| !model.trim().is_empty());
		let name = own.unwrap_or_else(|| account.standard_model.clone());
		if name.trim().is_empty() {
			return Err(CoderError::Internal("choose a model for OpenCode first".into()));
		}
		Ok(Model {
			base_url: account.base_url.clone(),
			context: models.context_window(&name),
			sees_images: models.supports_images(&name) == Some(true),
			name,
		})
	}

	fn id(&self) -> String {
		format!("{PROVIDER}/{}", self.name)
	}

	/// OpenCode's settings: this one model, the tools that work in the sandbox,
	/// and a question before every change to a file. What it runs and writes is
	/// held to the project by the sandbox, not by these.
	fn config(&self) -> Value {
		let rule =
			|action: &str, resource: &str, effect: &str| json!({ "action": action, "resource": resource, "effect": effect });
		let input: &[&str] = if self.sees_images {
			&["text", "image"]
		} else {
			&["text"]
		};
		json!({
			"update": "disable",
			"share": "disabled",
			"automations": false,
			"snapshots": false,
			"formatter": false,
			"lsp": false,
			"plugins": [
				"-opencode.tool.*",
				"opencode.tool.read",
				"opencode.tool.write",
				"opencode.tool.edit",
				"opencode.tool.shell",
				"opencode.tool.glob",
				"opencode.tool.grep",
				"-opencode.tools",
				"-opencode.tools.*",
				"-opencode.provider.*",
			],
			"model": self.id(),
			"providers": {
				PROVIDER: {
					"name": "Rook",
					"package": "@opencode/ai/providers/openai-compatible",
					"settings": { "baseURL": self.base_url },
					"models": {
						self.name.as_str(): {
							"capabilities": { "tools": true, "input": input, "output": ["text"] },
							"limit": { "context": self.context, "output": self.context / 4 },
						},
					},
				},
			},
			"policies": [
				rule("provider.use", "*", "deny"),
				rule("provider.use", PROVIDER, "allow"),
				rule("websearch.use", "*", "deny"),
				rule("skill.use", "*", "deny"),
				rule("experimental.server.pair", "*", "deny"),
				rule("experimental.permission.save", "*", "deny"),
			],
			// The last that fits counts.
			"permissions": [
				rule("*", "*", "allow"),
				rule("execute", "*", "deny"),
				rule("edit", "*", "ask"),
			],
		})
	}
}

pub(super) async fn run_opencode_turn(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	folder_path: &Utf8Path,
	sink: &FolderEventSink,
	cancel: CancellationToken,
	provider_id: &str,
) -> Result<(), CoderError> {
	if cancel.is_cancelled() {
		return Err(CoderError::Aborted);
	}
	// What was sent while it answered. Left in the queue, it would start this
	// turn again without end.
	drain_pending_steers(rt, sink).await;
	let pick = rt.session.lock().await.header.model_override.clone();
	let model = Model::of(state, provider_id, pick).await?;
	let routing_path = session_routing_path(state, rt, folder_path).await;
	let folder = state
		.folder_entry_for(routing_path.as_str())
		.await
		.ok_or(CoderError::NoActiveFolder)?;
	let (prompt, history, earlier) = {
		let session = rt.session.lock().await;
		(
			unanswered_user_messages(&session.messages),
			earlier_conversation(&session.messages),
			session.header.open_code.clone(),
		)
	};
	// Nothing new: a turn that broke off is tried again.
	let prompt = match prompt.is_empty() {
		true => vec![("Go on.".to_owned(), Vec::new())],
		false => prompt,
	};

	let place = Place::of(state, &sink.session_id);
	// With a project's settings, OpenCode ignores its AGENTS.md as well.
	let rules = read_agent_rules(&routing_path).await;
	let personal = read_personal_instructions(&routing_path).await;
	let base = state.tools.instructions.prompt_section(rules.as_deref());
	let rules = [rules, personal]
		.into_iter()
		.flatten()
		.map(|rules| format!("\n## Project rules\n\n{rules}\n"));
	let flow = task_flow::of_outside_agent(state, &sink.session_id, &routing_path)
		.await
		.unwrap_or_default();
	let instructions = format!(
		"{SANDBOX_NOTE}\n{base}{flow}{}{}{}{}",
		graph_rule_for(&routing_path).await,
		rules.collect::<String>(),
		state.tools.skills.prompt_section(),
		state.notes_for(&routing_path).await
	);
	place
		.make(&model.config(), &instructions)
		.map_err(|err| CoderError::Internal(format!("no place for OpenCode's files: {err}")))?;
	let graph = graph_server(
		state,
		rt,
		sink,
		&folder,
		&routing_path,
		sink.chat(&folder, rt.graph_files()),
	)
	.await;
	let mut child = start(state, &folder, &place).await?;
	let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
		return Err(CoderError::Internal("opencode: no pipe to it".into()));
	};
	let said = collect_stderr(child.stderr.take());

	let mut turn = TurnTranslator::new(
		state.clone(),
		rt.clone(),
		sink.clone(),
		folder.clone(),
		provider_id.to_owned(),
	);
	turn.model.clone_from(&model.name);
	let cx = ToolContext::new(folder.clone(), CoderMode::Agent).with_host_asker(owner_asker(state, rt, sink));
	let mut open_code = OpenCode {
		state,
		cx,
		cancel: &cancel,
		stdin,
		lines: BufReader::new(stdout).lines(),
		last_id: 0,
		session_id: String::new(),
		turn,
		saying: Saying::default(),
		running: HashSet::new(),
		not_run: Vec::new(),
		servers: graph.as_ref().map_or_else(|| json!([]), GraphServer::listed),
		rt,
		unkept: None,
	};
	let outcome = open_code
		.answer(&folder, provider_id, &model, prompt, history, earlier)
		.await;
	open_code.finish_message(None).await;
	open_code.turn.finish_assistant().await;
	drop(open_code);
	if outcome.is_err() {
		let _ = child.start_kill();
	}
	if tokio::time::timeout(STOP_GRACE, child.wait()).await.is_err() {
		let _ = child.kill().await;
	}
	match outcome {
		Err(CoderError::Internal(why)) if why == ENDED => {
			let said = said.lock().map(|said| said.trim().to_owned()).unwrap_or_default();
			Err(CoderError::Internal(format!(
				"OpenCode ended without an answer. Is it installed? {said}"
			)))
		}
		outcome => outcome,
	}
}

const ENDED: &str = "opencode ended";

/// The server that gives OpenCode Rook's tools; none for a chat that would get
/// no tool from it. Without a project, `code_graph` could only fail.
async fn graph_server(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	folder: &Arc<WorkspaceFolderEntry>,
	routing_path: &Utf8Path,
	chat: Chat,
) -> Option<GraphServer> {
	let has_project = !is_scratch_root(routing_path).await;
	if !has_project && !goals::is_active(rt) {
		return None;
	}
	let served = Served {
		has_project,
		state: state.clone(),
		rt: rt.clone(),
		sink: sink.clone(),
		folder: folder.clone(),
		chat,
	};
	match GraphServer::start(served).await {
		Ok(server) => Some(server),
		Err(err) => {
			tracing::warn!(%err, "OpenCode goes without code_graph: its server did not start");
			None
		}
	}
}

/// What the model is told of where it works.
const SANDBOX_NOTE: &str = "You work in the sandbox of the user's app. The project's files and the network are there; the user's other files, sign-ins and SSH keys are not. Agent files such as AGENTS.md, and .git/hooks and .git/config, are read-only for commands. To change one of those, or a file outside the project, use the write or edit tool: the user is asked, and the app then writes the file for you. A command you leave in the background ends with your turn, so run what you need the result of in the foreground.";

/// Starts OpenCode in the app's sandbox, and never outside of it.
async fn start(
	state: &Arc<CoderState>,
	folder: &Arc<WorkspaceFolderEntry>,
	place: &Place,
) -> Result<tokio::process::Child, CoderError> {
	let bound = state.workspaces.folders().await;
	let (config, own, variables) = (place.config(), place.own(), place.variables());
	let mut env: Vec<(&str, &Path)> = variables.iter().map(|(name, path)| (*name, path.as_path())).collect();
	env.extend(SWITCHES.map(|name| (name, Path::new("1"))));
	let extras = Extras {
		readable: &[&config],
		writable: &[&own],
		env: &env,
	};
	let command = state
		.tools
		.sandbox
		.command_with(folder, &bound, &["opencode", "acp"], &extras)
		.ok_or_else(|| {
			CoderError::Internal(
				"OpenCode runs only in the app's sandbox, which doesn't work for this folder on this PC".into(),
			)
		})?
		.map_err(|err| CoderError::Internal(format!("the sandbox: {err}")))?;
	let mut command = tokio::process::Command::from(command);
	command
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.kill_on_drop(true);
	command
		.spawn()
		.map_err(|err| CoderError::Internal(format!("could not start OpenCode: {err}")))
}

/// The message OpenCode is writing.
#[derive(Default)]
struct Saying {
	id: String,
	text: String,
	thinking: String,
}

/// OpenCode while it answers.
struct OpenCode<'a> {
	state: &'a Arc<CoderState>,
	cx: ToolContext,
	cancel: &'a CancellationToken,
	stdin: ChildStdin,
	lines: Lines<BufReader<ChildStdout>>,
	last_id: u64,
	session_id: String,
	turn: TurnTranslator,
	saying: Saying,
	/// The tool calls that run now.
	running: HashSet<String>,
	/// What the model has to know of calls that OpenCode did not make itself.
	not_run: Vec<String>,
	/// The servers of the app that OpenCode may call.
	servers: Value,
	rt: &'a Arc<SessionRuntime>,
	/// The session, until the chat keeps it for its next turn. That is once
	/// OpenCode answers: before, it may not have what was said so far.
	unkept: Option<OpenCodeSession>,
}

impl OpenCode<'_> {
	#[allow(clippy::too_many_arguments)]
	async fn answer(
		&mut self,
		folder: &WorkspaceFolderEntry,
		provider_id: &str,
		model: &Model,
		prompt: Vec<(String, Vec<ImageAttachment>)>,
		history: Option<String>,
		earlier: Option<OpenCodeSession>,
	) -> Result<(), CoderError> {
		let begun = self.begin(&folder.folder.path, model, earlier);
		let goes_on = tokio::time::timeout(START_LIMIT, begun)
			.await
			.map_err(|_| CoderError::Internal("OpenCode wasn't ready in time".into()))??;
		self.unkept = Some(OpenCodeSession {
			provider_id: provider_id.to_owned(),
			session_id: self.session_id.clone(),
		});

		let mut blocks = content_blocks(&prompt, model.sees_images);
		if let (false, Some(history)) = (goes_on, history) {
			blocks.insert(0, json!({ "type": "text", "text": history }));
		}
		for _ in 0..MOST_ROUNDS {
			let params = json!({ "sessionId": self.session_id, "prompt": blocks });
			let ended = self.request("session/prompt", params).await?;
			self.finish_message(None).await;
			self.turn.finish_assistant().await;
			self.count(&ended, model).await;
			// OpenCode stops the whole answer at a call it was told not to make.
			let not_run = std::mem::take(&mut self.not_run);
			if !not_run.is_empty() {
				blocks = vec![json!({ "type": "text", "text": going_on(&not_run) })];
				continue;
			}
			return match ended["stopReason"].as_str() {
				Some("refusal") => Err(CoderError::Internal("the model refused to answer".into())),
				Some("cancelled") => Err(CoderError::Aborted),
				_ => Ok(()),
			};
		}
		Err(CoderError::Internal(
			"the model kept asking for what it may not do, so the turn ended".into(),
		))
	}

	/// Opens the chat's session in OpenCode. True if it was there already, so
	/// that OpenCode knows what was said before.
	async fn begin(&mut self, cwd: &str, model: &Model, earlier: Option<OpenCodeSession>) -> Result<bool, CoderError> {
		let hello = json!({
			"protocolVersion": 1,
			"clientInfo": { "name": "rook", "version": env!("CARGO_PKG_VERSION") },
			"clientCapabilities": {},
		});
		self.request("initialize", hello).await?;
		if let Some(earlier) = earlier {
			let params = json!({ "sessionId": earlier.session_id, "cwd": cwd, "mcpServers": self.servers });
			match self.request("session/resume", params).await {
				Ok(_) => {
					self.session_id = earlier.session_id;
					let choose = json!({ "sessionId": self.session_id, "configId": "model", "value": model.id() });
					self.request("session/set_config_option", choose).await?;
					return Ok(true);
				}
				Err(CoderError::Aborted) => return Err(CoderError::Aborted),
				Err(err) => tracing::info!(%err, "OpenCode no longer has this chat, so it starts anew"),
			}
		}
		let made = self
			.request("session/new", json!({ "cwd": cwd, "mcpServers": self.servers }))
			.await?;
		self.session_id = made["sessionId"].as_str().unwrap_or_default().to_owned();
		Ok(false)
	}

	/// Sends a request and does what OpenCode asks until its answer comes.
	async fn request(&mut self, method: &str, params: Value) -> Result<Value, CoderError> {
		self.last_id += 1;
		let id = self.last_id;
		self
			.write(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
			.await?;
		loop {
			let message = self.next_message().await?;
			match message["method"].as_str() {
				Some("session/update") => self.update(&message["params"]["update"]).await,
				Some("session/request_permission") => {
					let outcome = self.decide(&message["params"]).await?;
					self
						.write(json!({ "jsonrpc": "2.0", "id": message["id"], "result": { "outcome": outcome } }))
						.await?;
				}
				Some(_) if !message["id"].is_null() => {
					let error = json!({ "code": -32601, "message": "not supported by Rook" });
					self
						.write(json!({ "jsonrpc": "2.0", "id": message["id"], "error": error }))
						.await?;
				}
				Some(_) => {}
				None if message["id"] == json!(id) => {
					if let Some(error) = message.get("error") {
						let why = error["message"].as_str().unwrap_or("it failed");
						let more = error["data"].as_object().map(|_| format!(" ({})", error["data"]));
						return Err(CoderError::Internal(format!(
							"OpenCode: {why}{}",
							more.unwrap_or_default()
						)));
					}
					return Ok(message["result"].clone());
				}
				None => {}
			}
		}
	}

	async fn next_message(&mut self) -> Result<Value, CoderError> {
		let patience = self.state.patience().at_work(!self.running.is_empty());
		let stuck_at = tokio::time::Instant::now() + patience;
		loop {
			let line = tokio::select! {
				biased;
				() = self.cancel.cancelled() => {
					let stop = json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": self.session_id } });
					let _ = self.write(stop).await;
					return Err(CoderError::Aborted);
				}
				line = self.lines.next_line() => line,
				() = tokio::time::sleep_until(stuck_at) => return Err(silence::went_silent("OpenCode", patience)),
			};
			let line = line
				.map_err(|err| CoderError::Internal(format!("opencode: reading its output failed: {err}")))?
				.ok_or_else(|| CoderError::Internal(ENDED.into()))?;
			if let Ok(message) = serde_json::from_str(&line) {
				return Ok(message);
			}
		}
	}

	async fn write(&mut self, message: Value) -> Result<(), CoderError> {
		let line = format!("{message}\n");
		let written = self.stdin.write_all(line.as_bytes()).await;
		written.map_err(|_| CoderError::Internal(ENDED.into()))
	}

	/// Shows one piece of the answer in the chat.
	async fn update(&mut self, update: &Value) {
		let text = update["content"]["text"].as_str().unwrap_or_default();
		let kind = update["sessionUpdate"].as_str();
		if matches!(kind, Some("agent_message_chunk" | "agent_thought_chunk" | "tool_call")) {
			self.keep_session().await;
		}
		match kind {
			Some("agent_message_chunk") => self.hear(update, "text", text).await,
			Some("agent_thought_chunk") => self.hear(update, "thinking", text).await,
			Some("tool_call_update") => self.tool(update).await,
			_ => {}
		}
	}

	async fn keep_session(&mut self) {
		if let Some(session) = self.unkept.take() {
			self.rt.session.lock().await.header.open_code = Some(session);
			persist_header(self.rt).await;
		}
	}

	/// A few words or thoughts more. `TurnTranslator` takes them as Claude
	/// Code's stream has them.
	async fn hear(&mut self, update: &Value, kind: &str, words: &str) {
		// Thoughts have their number behind the message's id.
		let id = update["messageId"].as_str().unwrap_or_default();
		let id = id.split(':').next().unwrap_or_default();
		if self.saying.id != id {
			self.finish_message(None).await;
			self.turn.finish_assistant().await;
			id.clone_into(&mut self.saying.id);
		}
		match kind {
			"text" => self.saying.text.push_str(words),
			_ => self.saying.thinking.push_str(words),
		}
		self.turn.stream_event(&json!({
			"type": "content_block_delta",
			"delta": { "type": format!("{kind}_delta"), kind: words },
		}));
	}

	/// Closes the text so far, with the tool call that follows it.
	async fn finish_message(&mut self, call: Option<Value>) {
		let said = std::mem::take(&mut self.saying);
		let mut content = Vec::new();
		if !said.thinking.is_empty() {
			content.push(json!({ "type": "thinking", "thinking": said.thinking }));
		}
		if !said.text.is_empty() {
			content.push(json!({ "type": "text", "text": said.text }));
		}
		content.extend(call);
		if !content.is_empty() {
			let message = json!({ "id": said.id, "content": content });
			self.turn.assistant(&message).await;
		}
	}

	/// A tool call that starts, with its whole input, or that ended.
	async fn tool(&mut self, update: &Value) {
		let id = update["toolCallId"].as_str().unwrap_or_default();
		match update["status"].as_str() {
			Some("in_progress") => self.running.insert(id.to_owned()),
			Some("completed" | "failed") => self.running.remove(id),
			_ => false,
		};
		match update["status"].as_str() {
			Some("in_progress") if !self.turn.knows_call(id) => {
				let (name, input) = shown_tool(update);
				let call = json!({ "type": "tool_use", "id": id, "name": name, "input": input });
				self.finish_message(Some(call)).await;
			}
			Some(status @ ("completed" | "failed")) => {
				let texts = update["content"].as_array().into_iter().flatten();
				let texts: Vec<Value> = texts
					.filter(|part| part["type"] == "content")
					.map(|part| part["content"].clone())
					.collect();
				let result =
					json!({ "type": "tool_result", "tool_use_id": id, "content": texts, "is_error": status == "failed" });
				self.turn.tool_results(&json!({ "content": [result] })).await;
			}
			_ => {}
		}
	}

	/// Answers a question about a change to a file. One the app allows by itself
	/// OpenCode makes, in the sandbox. For any other the user is asked, and the
	/// app writes the text that OpenCode showed, since the sandbox can't.
	async fn decide(&mut self, params: &Value) -> Result<Value, CoderError> {
		let call = &params["toolCall"];
		let pick = |kind: &str| {
			let options = params["options"].as_array().into_iter().flatten();
			let mut fitting = options.filter(|option| option["kind"] == kind);
			fitting
				.next()
				.map(|option| json!({ "outcome": "selected", "optionId": option["optionId"] }))
		};
		let refuse = pick("reject_once").unwrap_or_else(|| json!({ "outcome": "cancelled" }));
		let change = call["content"]
			.as_array()
			.into_iter()
			.flatten()
			.find(|part| part["type"] == "diff");
		let parts = change.and_then(|part| {
			Some((
				part["path"].as_str()?,
				part["oldText"].as_str(),
				part["newText"].as_str()?,
			))
		});
		let Some((path, seen, text)) = parts else {
			self
				.not_run
				.push("A call was not made: it is not one that this app allows.".into());
			return Ok(refuse);
		};
		let path = Utf8Path::new(path);
		if self.state.tools.sandbox_writes_freely(path).await {
			return Ok(pick("allow_once").unwrap_or(refuse));
		}
		let written = self
			.state
			.tools
			.write_seen_file(path, seen, text, &self.cx, self.cancel)
			.await;
		self.not_run.push(match written {
			Ok(()) => format!("{path} was changed: the user said yes, and the app wrote it. Do not write it again."),
			Err(CoderError::Aborted) => return Err(CoderError::Aborted),
			Err(why) => format!("{path} was not changed: {why}"),
		});
		Ok(refuse)
	}

	async fn count(&mut self, ended: &Value, model: &Model) {
		let usage = &ended["usage"];
		if usage.is_object() {
			let counted = json!({ "input_tokens": usage["inputTokens"], "output_tokens": usage["outputTokens"] });
			let window = json!({ model.name.as_str(): { "contextWindow": model.context } });
			self.turn.usage(&counted, Some(&window)).await;
		}
	}
}

/// What the model reads after calls OpenCode did not make itself.
fn going_on(not_run: &[String]) -> String {
	format!(
		"<app_note>\n{}\nAny other call you made at the same moment was not run. If you still need it, make it again. Go on with the task.\n</app_note>",
		not_run.join("\n")
	)
}

fn content_blocks(prompt: &[(String, Vec<ImageAttachment>)], sees_images: bool) -> Vec<Value> {
	let mut blocks = Vec::new();
	for (text, images) in prompt {
		blocks.push(json!({ "type": "text", "text": text }));
		for image in images {
			let data = image.data_url.split_once(";base64,").map(|(_, data)| data);
			blocks.push(match data.filter(|_| sees_images) {
				Some(data) => json!({ "type": "image", "mimeType": image.mime, "data": data }),
				None => json!({ "type": "text", "text": "[The user attached a picture, which this model can't see.]" }),
			});
		}
	}
	blocks
}

/// OpenCode's tool under the name and with the input that Claude Code's has,
/// which the chat already knows how to show.
fn shown_tool(call: &Value) -> (String, Value) {
	let input = &call["rawInput"];
	let name = match call["name"].as_str().or_else(|| call["title"].as_str()) {
		_ if input["command"].is_string() => "Bash",
		Some("read") => "Read",
		Some("write") => "Write",
		Some("edit") => "Edit",
		Some("grep") => "Grep",
		other => return (other.unwrap_or("tool").to_owned(), input.clone()),
	};
	let input = match name {
		"Bash" | "Grep" => input.clone(),
		_ => json!({
			"file_path": input["path"],
			"content": input["content"],
			"old_string": input["oldString"],
			"new_string": input["newString"],
			"offset": input["offset"],
			"limit": input["limit"],
		}),
	};
	(name.to_owned(), input)
}

/// The account whose server answers this chat through OpenCode, if one does.
pub(super) async fn provider_of(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>) -> Option<String> {
	let session = rt.session.lock().await;
	if let Some(pinned) = &session.header.open_code {
		return Some(pinned.provider_id.clone());
	}
	if session.header.claude_code.is_some() {
		return None;
	}
	let pick = session.header.model_override.clone();
	drop(session);
	let models = state.models.read().await;
	crate::models::SESSION_MODEL.sync_scope(pick, || models.active_open_code().map(|p| p.id.clone()))
}

/// Has the chat's next turn begin a new session in OpenCode, handed what is
/// left of the conversation. For a chat that is taken back to an earlier point:
/// OpenCode would remember the rest.
pub(super) async fn start_anew(rt: &Arc<SessionRuntime>) {
	if rt.session.lock().await.header.open_code.take().is_some() {
		persist_header(rt).await;
	}
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
