//! Turns delegated to the user's `claude` CLI, for sessions on a Claude
//! plan ([ADR 0135](../../../../specs/decisions/0135-claude-plan-through-installed-claude-code.md)).
//!
//! One `claude -p` process per turn, in streaming JSON mode, resumed
//! by Claude Code's own session id. It runs on the host, as the user.
//! Its commands and file edits are judged by the gate (ADR 0146); what
//! its own permission rules want asked about its other tools shows as a
//! question card. Its output becomes moon-ide events
//! and session records, so the transcript renders like any other; the
//! turn loop around it (diffs, settle events, steers queued after the
//! turn) is the shared one in `spawn_turn_loop`.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::io::AsyncReadExt;

use super::claude_process::{ClaudeProcess, Heard, Setup};
use super::*;
use crate::graph::FileRead;
use crate::inference::{AssistantResponse, FunctionCall, ImageAttachment, ToolCall};
use crate::jobs::JobStatus;
use crate::sessions::ClaudeCodeSession;
use moon_protocol::coder_models::{ChatGptUsage, ChatGptUsageWindow};

/// How long after a `result` the turn waits for Claude Code to pick
/// up a message written while it was busy, before calling it done.
const SETTLE_AFTER_RESULT: Duration = Duration::from_secs(3);
/// How long an interrupted `claude` gets to wind down before it is
/// killed.
const INTERRUPT_GRACE: Duration = Duration::from_secs(5);

/// Settings handed to every `claude` process: its commands and its file
/// edits always ask, so each one comes here to be judged by the gate.
/// This app's own tools don't: they are the same ones other chats have.
const GATE_SETTINGS: &str = r#"{"permissions":{"ask":["Bash","Edit","Write","NotebookEdit"],"allow":["mcp__rook"]},"disableSkillShellExecution":true}"#;

/// A tool of Claude Code's that the gate judges instead of Claude Code's
/// own permission rules (ADR 0146). Claude Code runs on the host, so its
/// writes are host writes. Its commands are put in the app's sandbox (ADR
/// 0148), and one that can't be there is a host command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GatedTool {
	Bash,
	Write,
	Edit,
	NotebookEdit,
}

impl GatedTool {
	/// The gated tool a permission request is for, if it is one.
	fn of(request: &Value) -> Option<GatedTool> {
		match request.get("tool_name").and_then(Value::as_str)? {
			"Bash" => Some(GatedTool::Bash),
			"Write" => Some(GatedTool::Write),
			// The older name of an edit in several places.
			"Edit" | "MultiEdit" => Some(GatedTool::Edit),
			"NotebookEdit" => Some(GatedTool::NotebookEdit),
			_ => None,
		}
	}

	fn name(self) -> &'static str {
		match self {
			GatedTool::Bash => "Bash",
			GatedTool::Write => "Write",
			GatedTool::Edit => "Edit",
			GatedTool::NotebookEdit => "NotebookEdit",
		}
	}

	/// The file a request of this tool would write, as an absolute path.
	/// `None` for a command, and for a request that names no file.
	fn written_path(self, request: &Value, folder: &Utf8Path) -> Option<Utf8PathBuf> {
		let field = match self {
			GatedTool::Bash => return None,
			GatedTool::Write | GatedTool::Edit => "file_path",
			GatedTool::NotebookEdit => "notebook_path",
		};
		let path = request.pointer(&format!("/input/{field}"))?.as_str()?;
		if path.trim().is_empty() {
			return None;
		}
		// Claude Code reads a relative path from the folder it runs in.
		Some(folder.join(path))
	}

	/// Asks the gate, and through it the owner where the gate says so.
	/// Returns Claude Code's permission answer.
	async fn decide(
		self,
		state: &Arc<CoderState>,
		rt: &Arc<SessionRuntime>,
		sink: &FolderEventSink,
		cancel: &CancellationToken,
		folder: &Arc<WorkspaceFolderEntry>,
		request: &Value,
	) -> Value {
		let input = request.get("input").cloned().unwrap_or_else(|| json!({}));
		let cx = ToolContext::new(folder.clone(), CoderMode::Agent).with_host_asker(owner_asker(state, rt, sink));
		let call_id = new_message_id();
		let pass = match self {
			GatedTool::Bash => {
				let Some(command) = input.get("command").and_then(Value::as_str) else {
					return deny("not run: the request names no command.");
				};
				if let Some(line) = sandbox_line(state, rt, folder, &input, command).await {
					let mut input = input;
					input["command"] = json!(line);
					return json!({ "behavior": "allow", "updatedInput": input });
				}
				let place = moon_gate::Place::Host;
				crate::tools::command_pass(self.name(), &cx, place, command, &call_id, cancel).await
			}
			GatedTool::Write | GatedTool::Edit | GatedTool::NotebookEdit => {
				let folder_path = Utf8Path::new(folder.folder.path.as_str());
				let Some(path) = self.written_path(request, folder_path) else {
					return deny("not written: the request names no file.");
				};
				state
					.tools
					.host_write_pass(self.name(), &path, &cx, &call_id, cancel)
					.await
			}
		};
		match pass {
			Ok(_pass) => json!({ "behavior": "allow", "updatedInput": input }),
			Err(CoderError::Aborted) => {
				json!({ "behavior": "deny", "message": "The user stopped the turn.", "interrupt": true })
			}
			Err(refused) => deny(&refused.to_string()),
		}
	}
}

/// The line of shell that runs `command` in the app's sandbox. None where
/// there is no sandbox, the chat is set to run on the host, or Claude says the
/// command needs the user's own machine.
async fn sandbox_line(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	folder: &Arc<WorkspaceFolderEntry>,
	input: &Value,
	command: &str,
) -> Option<String> {
	let wants_host = input.get("dangerouslyDisableSandbox").and_then(Value::as_bool) == Some(true);
	if wants_host || rt.force_host_bash.load(std::sync::atomic::Ordering::Relaxed) {
		return None;
	}
	let bound = state.workspaces.folders().await;
	let line = state
		.tools
		.sandbox
		.shell_line(folder, &bound, &["bash", "-c", command])?;
	line.ok()
}

/// What Claude is told of the sandbox its commands run in.
const SANDBOX_NOTE: &str = "Your Bash commands run in this app's sandbox. The workspace's folders and the network are there; the user's other files, sign-ins and SSH keys are not, and .git/hooks, .git/config and agent files such as AGENTS.md are read-only. Each command starts in the project folder. For a command that needs the user's own machine, such as git push with their key, set dangerouslyDisableSandbox: true, and the user is asked to approve it.";

/// Claude Code's answer for a tool use that may not go ahead.
fn deny(message: &str) -> Value {
	json!({ "behavior": "deny", "message": message })
}

/// The most text of an earlier conversation handed to a new Claude Code
/// session, in characters.
const HISTORY_CHARS: usize = 40_000;

/// What the user allowed for the rest of a session. Each turn is a new
/// process, so it is told again.
#[derive(Debug, Clone, Default)]
pub(super) struct Grants {
	/// Permission rules, such as `Bash(npm test)`.
	rules: Vec<String>,
	directories: Vec<String>,
	accept_edits: bool,
}

impl Grants {
	fn add(&mut self, updates: &[Value]) {
		for update in updates {
			match update.get("type").and_then(Value::as_str) {
				Some("addRules") => self.rules.extend(rules_of(update)),
				Some("addDirectories") => self.directories.extend(
					update
						.get("directories")
						.and_then(Value::as_array)
						.into_iter()
						.flatten()
						.filter_map(Value::as_str)
						.map(str::to_owned),
				),
				Some("setMode") => self.accept_edits = true,
				_ => {}
			}
		}
	}

	fn args(&self) -> Vec<String> {
		let mut args = Vec::new();
		if self.accept_edits {
			args.extend(["--permission-mode".to_owned(), "acceptEdits".to_owned()]);
		}
		for (flag, values) in [("--allowedTools", &self.rules), ("--add-dir", &self.directories)] {
			if !values.is_empty() {
				args.push(flag.to_owned());
				args.extend(values.iter().cloned());
			}
		}
		args
	}
}

/// Which Claude Code session, if any, a turn of `rt` runs in: the one
/// it is pinned to, or a new one when the active provider is a
/// Claude Code one.
pub(super) async fn delegated_provider(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>) -> Option<String> {
	let pick = {
		let session = rt.session.lock().await;
		if let Some(pinned) = &session.header.claude_code {
			return Some(pinned.provider_id.clone());
		}
		session.header.model_override.clone()
	};
	let models = state.models.read().await;
	crate::models::SESSION_MODEL.sync_scope(pick, || models.active_claude_code().map(|p| p.id.clone()))
}

/// One delegated turn. Sends the user messages not yet answered,
/// streams the reply into events and records, and returns when
/// Claude Code reports the turn finished.
pub(super) async fn run_claude_code_turn(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	folder_path: &Utf8Path,
	sink: &FolderEventSink,
	cancel: CancellationToken,
	provider_id: &str,
) -> Result<(), CoderError> {
	let (picked_model, picked_effort) = {
		let session = rt.session.lock().await;
		(
			session.header.model_override.clone().map(|pick| pick.model),
			session.header.reasoning_effort.clone(),
		)
	};
	let (model, program, effort) = {
		let models = state.models.read().await;
		let entry = models
			.provider(provider_id)
			.ok_or_else(|| CoderError::Internal("the Claude provider of this session was removed".into()))?;
		// What the user picked in the chat wins over the provider's own.
		let model = picked_model
			.filter(|model| !model.trim().is_empty())
			.unwrap_or_else(|| entry.standard_model.clone());
		let effort = models.effort_for_override(&model, picked_effort.as_deref());
		(model, entry.base_url.clone(), effort)
	};
	state.inference.cloud().check()?;
	crate::claude_cli::check_signed_in(&program).await?;

	let routing_path = session_routing_path(state, rt, folder_path).await;
	let folder_entry = state
		.folder_entry_for(routing_path.as_str())
		.await
		.ok_or(CoderError::NoActiveFolder)?;
	let cwd = folder_entry.folder.path.clone();

	let (pinned, resuming, mut prompt) = {
		let mut session = rt.session.lock().await;
		let resuming = session.header.claude_code.is_some();
		let pinned = session
			.header
			.claude_code
			.get_or_insert_with(|| ClaudeCodeSession {
				provider_id: provider_id.to_owned(),
				session_id: uuid::Uuid::new_v4().to_string(),
			})
			.clone();
		(pinned, resuming, unanswered_user_messages(&session.messages))
	};
	let setup = Setup {
		session_id: pinned.session_id.clone(),
		cwd: cwd.clone(),
		model: model.trim().to_owned(),
	};
	let kept = kept_process(state, rt, sink, &setup).await;
	if let Some(claude) = kept.as_ref().filter(|claude| claude.goes_on()) {
		// Only what is new to it. Sent again, a message the user stopped would run
		// after all.
		let session = rt.session.lock().await;
		let known = claude.knows.min(session.messages.len());
		prompt = unanswered_user_messages(&session.messages[known..]);
	}
	if prompt.is_empty() && kept.is_none() {
		return Ok(());
	}
	if !resuming {
		persist_header(rt).await;
		let session = rt.session.lock().await;
		if let (Some(history), Some(first)) = (earlier_conversation(&session.messages), prompt.first_mut()) {
			first.0 = format!("{history}\n\n{}", first.0);
		}
	}

	let mut args: Vec<String> = [
		"-p",
		"--input-format",
		"stream-json",
		"--output-format",
		"stream-json",
		"--verbose",
		"--include-partial-messages",
		// Says which messages it took up.
		"--replay-user-messages",
		// Questions the permission rules raise come here instead of
		// being refused (ADR 0135).
		"--permission-prompt-tool",
		"stdio",
		// Every command and every file edit is asked about, whatever the
		// user's or the project's own rules allow, so that the gate
		// judges it (ADR 0146). An ask rule comes before every allow rule
		// and before the permission mode.
		"--settings",
		GATE_SETTINGS,
	]
	.map(str::to_owned)
	.to_vec();
	if resuming {
		args.extend(["--resume".to_owned(), pinned.session_id.clone()]);
	} else {
		args.extend(["--session-id".to_owned(), pinned.session_id.clone()]);
	}
	if !model.trim().is_empty() {
		args.extend(["--model".to_owned(), model.trim().to_owned()]);
	}
	// The skills every agent has, in the form Claude Code reads (ADR 0151).
	if state.tools.skills.is_any_on() {
		let folder = state.tools.skills.root().to_string_lossy().into_owned();
		args.extend(["--plugin-dir".to_owned(), folder]);
	}
	if let Some(effort) = effort.as_deref().and_then(claude_effort) {
		args.extend(["--effort".to_owned(), effort.to_owned()]);
	}
	// All of them in one argument: given twice, only the last counts.
	let mut notes: Vec<String> = Vec::new();
	let is_reviewer = review::is_reviewer(state, &sink.session_id).await;
	if is_reviewer {
		args.extend(["--disallowedTools".to_owned(), "Edit,Write,NotebookEdit".to_owned()]);
		args.extend(claude_tools::reviewer_args());
	} else {
		args.extend(claude_tools::args());
	}
	if claude_tools::manages_workers(state, &sink.session_id).await {
		notes.push(claude_tools::prompt());
	}
	notes.extend(task_flow::of_outside_agent(state, &sink.session_id, &routing_path).await);
	if state.tools.sandbox.takes(&folder_entry) {
		notes.push(SANDBOX_NOTE.to_owned());
	}
	// Claude Code reads the project's rules itself.
	let rules = read_agent_rules(&routing_path).await;
	let base = state.tools.instructions.prompt_section(rules.as_deref());
	if !base.is_empty() {
		notes.push(base);
	}
	let graph_rule = claude_tools::graph_rule_for(&routing_path).await;
	if !graph_rule.is_empty() {
		notes.push(graph_rule);
	}
	let remembered = state.notes_for(&routing_path).await;
	if !remembered.is_empty() {
		notes.push(remembered);
	}
	if !notes.is_empty() {
		args.extend(["--append-system-prompt".to_owned(), notes.join("\n\n")]);
	}

	if let Ok(grants) = state.claude_grants.lock() {
		args.extend(grants.get(&pinned.session_id).map(Grants::args).unwrap_or_default());
	}

	let mut claude = match kept {
		Some(claude) => claude,
		None => {
			let mut command = crate::claude_cli::command(&program);
			if is_reviewer {
				// A call moved to the background would let the turn end under its card.
				command.env("CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS", "0");
			}
			let child = command
				.args(&args)
				.current_dir(&cwd)
				.spawn()
				.map_err(|err| CoderError::Internal(format!("could not start Claude Code: {err}")))?;
			ClaudeProcess::new(child, setup, &rt.claude)?
		}
	};
	let mut turn = TurnTranslator::new(
		state.clone(),
		rt.clone(),
		sink.clone(),
		folder_entry.clone(),
		provider_id.to_owned(),
	);
	let mut talk = Talk {
		state,
		rt,
		sink,
		cancel: &cancel,
		claude_session: &pinned.session_id,
		folder: &folder_entry,
		interrupted: None,
		settles_at: None,
		heard_at: tokio::time::Instant::now(),
		has_answered: false,
	};
	let outcome = talk.hold(&mut claude, &mut turn, model.trim(), &prompt).await;
	turn.finish_assistant().await;
	// A first turn that never got Claude Code to start its session
	// leaves nothing to resume: the next one creates it again.
	if !resuming && !turn.started_session {
		rt.session.lock().await.header.claude_code = None;
		persist_header(rt).await;
	}
	let_go(state, rt, sink, claude, &outcome).await;
	outcome
}

/// The `claude` that stayed for its jobs, when it can take this turn too.
async fn kept_process(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	setup: &Setup,
) -> Option<ClaudeProcess> {
	let kept = rt.claude.recall().await?;
	if kept.fits(setup) {
		return Some(kept);
	}
	// It works in another folder, where the chat was before.
	let cut_short = rt.jobs.running(JobRunner::Claude);
	jobs::settle_all(state, rt, sink, &cut_short, JobStatus::Lost).await;
	kept.stop(&rt.claude).await;
	jobs::deliver_owed(state, rt, sink.session_id()).await;
	None
}

/// One conversation with a `claude`: a turn's part of its life.
struct Talk<'a> {
	state: &'a Arc<CoderState>,
	rt: &'a Arc<SessionRuntime>,
	sink: &'a FolderEventSink,
	cancel: &'a CancellationToken,
	claude_session: &'a str,
	folder: &'a Arc<WorkspaceFolderEntry>,
	/// Set once the user stopped the turn: how long Claude has to wind down.
	interrupted: Option<tokio::time::Instant>,
	/// When a `claude` that doesn't tell its state counts as done.
	settles_at: Option<tokio::time::Instant>,
	/// When Claude last showed that it is at work.
	heard_at: tokio::time::Instant,
	/// Whether an answer ended and nothing followed it.
	has_answered: bool,
}

impl Talk<'_> {
	/// Sends `prompt` and follows the answer to its end. Without a prompt it
	/// follows what Claude goes on with by itself.
	async fn hold(
		&mut self,
		claude: &mut ClaudeProcess,
		turn: &mut TurnTranslator,
		model: &str,
		prompt: &[(String, Vec<ImageAttachment>)],
	) -> Result<(), CoderError> {
		claude.use_model(model).await?;
		for message in prompt {
			claude.say(user_line(message)).await?;
		}
		let mut answer = Ok(());
		loop {
			if claude.is_done() {
				if self.interrupted.is_some() {
					return Err(CoderError::Aborted);
				}
				if self.pass_on_steers(claude).await? == 0 {
					return answer;
				}
			}
			let patience = self.patience(claude);
			tokio::select! {
				heard = claude.hear() => {
					let (message, is_held_back) = match heard {
						Heard::Message(message) => (message, false),
						Heard::HeldBack(message) => (message, true),
						Heard::StopJob(id) => {
							claude.stop_job(&id).await?;
							continue;
						}
						Heard::Ended => return answer.and(turn.exited(self.interrupted.is_some(), &claude.stderr)),
					};
					let ended = self.take(claude, turn, &message, is_held_back).await?;
					// Only now: the user may have taken hours to answer a card.
					if shows_work(&message) {
						self.heard_at = tokio::time::Instant::now();
					}
					if let Some(result) = ended {
						self.has_answered = true;
						answer = result;
						if !claude.tells_state {
							self.result_of_a_silent_one(&mut answer)?;
						}
					}
				}
				() = at(self.settles_at) => {
					claude.forget_unseen();
					return answer;
				}
				() = self.cancel.cancelled(), if self.interrupted.is_none() => {
					self.interrupted = Some(tokio::time::Instant::now() + INTERRUPT_GRACE);
					// One that can't be written to is about to be heard ending.
					let _ = claude.interrupt().await;
				}
				() = at(self.interrupted) => {
					claude.is_stuck = true;
					return Err(CoderError::Aborted);
				}
				() = tokio::time::sleep_until(self.heard_at + patience), if self.interrupted.is_none() => {
					if self.only_rest_is_missing(claude) {
						return answer;
					}
					claude.is_stuck = true;
					return Err(silence::went_silent("Claude Code", patience));
				}
			}
		}
	}

	/// How long Claude may say nothing where it is now.
	fn patience(&self, claude: &ClaudeProcess) -> Duration {
		let patience = self.state.patience();
		match self.only_rest_is_missing(claude) {
			true => patience.answered,
			false => patience.at_work(claude.runs_a_tool()),
		}
	}

	/// Whether Claude answered all it was sent, and didn't say that it rests.
	fn only_rest_is_missing(&self, claude: &ClaudeProcess) -> bool {
		self.has_answered && !claude.has_unseen()
	}

	/// Acts on one message; `Some` when it ended an answer.
	async fn take(
		&mut self,
		claude: &mut ClaudeProcess,
		turn: &mut TurnTranslator,
		message: &Value,
		is_held_back: bool,
	) -> Result<Option<Result<(), CoderError>>, CoderError> {
		// What was held back was followed when it came.
		if !is_held_back {
			jobs::take_in(self.state, self.rt, self.sink, claude.note(message)).await;
		}
		let kind = message.get("type").and_then(Value::as_str);
		if matches!(kind, Some("control_request" | "assistant" | "user" | "stream_event")) {
			self.settles_at = None;
			self.has_answered = false;
		}
		if claude.is_silent_about_a_message() {
			self.settles_at = Some(tokio::time::Instant::now() + SETTLE_AFTER_RESULT);
		}
		if kind == Some("control_request") {
			let reply = answer_control_request(
				self.state,
				self.rt,
				self.sink,
				self.cancel,
				self.claude_session,
				self.folder,
				message,
			)
			.await;
			claude.write(&reply).await?;
			return Ok(None);
		}
		let result = turn.handle(message).await;
		if takes_messages(message) && self.interrupted.is_none() {
			self.pass_on_steers(claude).await?;
		}
		Ok(result)
	}

	/// An older `claude` says nothing of its state after an answer. It counts
	/// as done unless it soon goes on with a message sent while it was busy.
	fn result_of_a_silent_one(&mut self, answer: &mut Result<(), CoderError>) -> Result<(), CoderError> {
		if self.interrupted.is_some() {
			return Err(CoderError::Aborted);
		}
		std::mem::replace(answer, Ok(()))?;
		self.settles_at = Some(tokio::time::Instant::now() + SETTLE_AFTER_RESULT);
		Ok(())
	}

	/// Hands the queued steers to Claude Code; returns how many.
	async fn pass_on_steers(&self, claude: &mut ClaudeProcess) -> Result<usize, CoderError> {
		let messages = drain_steers(self.rt, self.sink).await;
		for message in &messages {
			claude.say(user_line(message)).await?;
		}
		Ok(messages.len())
	}
}

pub(super) async fn at(time: Option<tokio::time::Instant>) {
	match time {
		Some(time) => tokio::time::sleep_until(time).await,
		None => std::future::pending().await,
	}
}

/// After a turn: `claude` stays while its jobs run, and ends otherwise.
async fn let_go(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	mut claude: ClaudeProcess,
	outcome: &Result<(), CoderError>,
) {
	claude.knows = rt.session.lock().await.messages.len();
	jobs::claude_was_told(rt, claude.untold()).await;
	let running = rt.jobs.running(JobRunner::Claude);
	let has_more_to_say = !running.is_empty() || !claude.untold().is_empty();
	if !claude.is_gone() && has_more_to_say {
		return claude_process::park(state, rt, sink, claude);
	}
	let was_stuck = claude.is_stuck;
	match outcome {
		Ok(()) => claude.close(&rt.claude).await,
		Err(_) => claude.stop(&rt.claude).await,
	}
	jobs::settle_all(state, rt, sink, &running, JobStatus::Lost).await;
	// The user stopped this turn, so it doesn't start again over them. The
	// next one tells of them.
	if !was_stuck {
		jobs::deliver_owed(state, rt, sink.session_id()).await;
	}
}

pub(super) async fn persist_header(rt: &Arc<SessionRuntime>) {
	let (dir, header) = {
		let session = rt.session.lock().await;
		(session.session_dir.clone(), session.header.clone())
	};
	let Some(dir) = dir else {
		return;
	};
	if let Err(err) = sessions::append_header(&dir, &header).await {
		tracing::warn!(error = %err, "could not record the Claude Code session");
	}
}

/// The user messages after the last assistant or tool message: what
/// Claude Code hasn't seen yet. A retry after a failed turn re-sends
/// the same ones.
pub(super) fn unanswered_user_messages(messages: &[ChatMessage]) -> Vec<(String, Vec<ImageAttachment>)> {
	let mut out = Vec::new();
	for message in messages.iter().rev() {
		match message {
			ChatMessage::User { content, images } => out.push((content.clone(), images.clone())),
			ChatMessage::System { .. } => {}
			_ => break,
		}
	}
	out.reverse();
	out
}

/// Whether `message` means that Claude gets on with its work. These two only
/// say that the program is there, also when what it waits for never comes.
fn shows_work(message: &Value) -> bool {
	!matches!(message["type"].as_str(), Some("keep_alive" | "tool_progress"))
}

/// Whether Claude Code is between two steps. It looks at new messages
/// only there, so until then they stay in the queue, where the user can
/// still take them back.
fn takes_messages(message: &Value) -> bool {
	match message.get("type").and_then(Value::as_str) {
		Some("user") => true,
		Some("assistant") => message
			.pointer("/message/content")
			.and_then(Value::as_array)
			.is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_use")),
		_ => false,
	}
}

/// Turns steers queued during the turn into user messages (events and
/// records, as between two rounds of moon-ide's own loop) and returns
/// them for Claude Code's stdin.
async fn drain_steers(rt: &Arc<SessionRuntime>, sink: &FolderEventSink) -> Vec<(String, Vec<ImageAttachment>)> {
	let before = {
		let session = rt.session.lock().await;
		if session.pending_steers.is_empty() {
			return Vec::new();
		}
		session.messages.len()
	};
	drain_pending_steers(rt, sink).await;
	let session = rt.session.lock().await;
	session.messages[before.min(session.messages.len())..]
		.iter()
		.filter_map(|m| match m {
			ChatMessage::User { content, images } => Some((content.clone(), images.clone())),
			_ => None,
		})
		.collect()
}

/// moon-ide's effort levels that Claude Code also has.
fn claude_effort(effort: &str) -> Option<&'static str> {
	match effort {
		"low" => Some("low"),
		"medium" => Some("medium"),
		"high" => Some("high"),
		"xhigh" => Some("xhigh"),
		"max" => Some("max"),
		_ => None,
	}
}

fn user_line((text, images): &(String, Vec<ImageAttachment>)) -> Value {
	let mut content: Vec<Value> = images
		.iter()
		.filter_map(|image| {
			let (_, data) = image.data_url.split_once(";base64,")?;
			Some(json!({
				"type": "image",
				"source": { "type": "base64", "media_type": image.mime, "data": data },
			}))
		})
		.collect();
	content.push(json!({ "type": "text", "text": text }));
	json!({
		"type": "user",
		"message": { "role": "user", "content": content },
		"parent_tool_use_id": null,
	})
}

/// The conversation before the unanswered messages, when it happened
/// on another provider: Claude Code's new session knows none of it.
pub(super) fn earlier_conversation(messages: &[ChatMessage]) -> Option<String> {
	let answered = messages.len() - messages.iter().rev().take_while(|m| !is_reply(m)).count();
	let lines: Vec<String> = messages[..answered]
		.iter()
		.filter_map(|message| match message {
			ChatMessage::User { content, .. } => Some(format!("User: {content}")),
			ChatMessage::Assistant {
				content: Some(content), ..
			} => Some(format!("Assistant: {content}")),
			_ => None,
		})
		.collect();
	if lines.is_empty() {
		return None;
	}
	let text = lines.join("\n\n");
	let start = text.char_indices().rev().nth(HISTORY_CHARS - 1).map_or(0, |(at, _)| at);
	Some(format!(
		"<earlier_conversation>\n{}\n</earlier_conversation>",
		&text[start..]
	))
}

fn is_reply(message: &ChatMessage) -> bool {
	matches!(message, ChatMessage::Assistant { .. } | ChatMessage::Tool { .. })
}

/// Answers a request from Claude Code. A permission question goes to
/// the user; nothing is allowed without their answer.
async fn answer_control_request(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	cancel: &CancellationToken,
	claude_session: &str,
	folder: &Arc<WorkspaceFolderEntry>,
	message: &Value,
) -> Value {
	let request_id = message.get("request_id").cloned().unwrap_or(Value::Null);
	let request = message.get("request").cloned().unwrap_or(Value::Null);
	if request.get("subtype").and_then(Value::as_str) == Some("mcp_message") {
		if let Some(reply) =
			claude_tools::answer(state, rt, sink, folder, &owner_asker(state, rt, sink), cancel, &request).await
		{
			return json!({
				"type": "control_response",
				"response": { "subtype": "success", "request_id": request_id, "response": { "mcp_response": reply } },
			});
		}
	}
	if request.get("subtype").and_then(Value::as_str) != Some("can_use_tool") {
		return json!({
			"type": "control_response",
			"response": { "subtype": "error", "request_id": request_id, "error": "not supported by Rook IDE" },
		});
	}
	if let Some(gated) = GatedTool::of(&request) {
		let response = gated.decide(state, rt, sink, cancel, folder, &request).await;
		return json!({
			"type": "control_response",
			"response": { "subtype": "success", "request_id": request_id, "response": response },
		});
	}
	let card = permission_card(&request);
	// A permission is the owner's to give: the id keeps a coordinator from
	// answering it for its worker. Claude's own questions stay answerable.
	let id = match own_questions(&request) {
		Some(_) => new_message_id(),
		None => format!("{}{}", host_command::CARD_PREFIX, new_message_id()),
	};
	let kind = match own_questions(&request) {
		Some(_) => CanopyKind::Question,
		None => CanopyKind::ClaudePermission,
	};
	let started = Instant::now();
	rt.show_card(sink, &id, &card, kind);
	let answer = handle_ask_user(state, rt, cancel, &id, &card).await;
	rt.close_card(&id);
	sink.send(CoderEvent::ToolResult {
		id,
		result: match &answer {
			Ok(value) => value.clone(),
			Err(err) => Value::String(err.to_string()),
		},
		is_error: answer.is_err(),
		duration_ms: Some(started.elapsed().as_millis() as u64),
	});
	let response = match &answer {
		Ok(answer) => permission_response(&request, answer),
		Err(_) => json!({ "behavior": "deny", "message": "The user stopped the turn.", "interrupt": true }),
	};
	if let Some(updates) = response.get("updatedPermissions").and_then(Value::as_array) {
		if let Ok(mut grants) = state.claude_grants.lock() {
			grants.entry(claude_session.to_owned()).or_default().add(updates);
		}
	}
	json!({
		"type": "control_response",
		"response": { "subtype": "success", "request_id": request_id, "response": response },
	})
}

/// `ask_user` arguments for a permission request. Claude's own
/// question tool arrives as one too, and keeps its questions.
pub(super) fn permission_card(request: &Value) -> Value {
	if let Some(questions) = own_questions(request) {
		let questions: Vec<Value> = questions
			.iter()
			.enumerate()
			.map(|(index, question)| {
				let options: Vec<Value> = option_labels(question)
					.iter()
					.enumerate()
					.map(|(option, label)| json!({ "id": option.to_string(), "label": label }))
					.collect();
				json!({
					"id": index.to_string(),
					"question": question.get("question").cloned().unwrap_or_default(),
					"options": options,
					"allow_multiple": question.get("multiSelect").and_then(Value::as_bool).unwrap_or(false),
				})
			})
			.collect();
		return json!({ "questions": questions });
	}
	let mut options = vec![json!({ "id": "once", "label": "Allow once" })];
	let updates = session_updates(request);
	if !updates.is_empty() {
		options.push(json!({ "id": "session", "label": grant_label(&updates) }));
	}
	options.push(json!({ "id": "deny", "label": "Deny" }));
	json!({ "questions": [{ "id": "permission", "question": permission_question(request), "options": options }] })
}

/// What Claude wants to do, in full: the user decides on this text.
fn permission_question(request: &Value) -> String {
	let input = request.get("input").cloned().unwrap_or_default();
	let tool = request.get("tool_name").and_then(Value::as_str).unwrap_or("a tool");
	let field = |key: &str| input.get(key).and_then(Value::as_str);
	match (tool, field("command"), field("file_path"), field("url")) {
		("Bash", Some(command), ..) => format!("Claude wants to run: {command}"),
		(_, _, Some(path), _) => format!("Claude wants to use {tool} on {path}"),
		(_, _, _, Some(url)) => format!("Claude wants to use {tool} on {url}"),
		_ => format!("Claude wants to use {tool}: {input}"),
	}
}

/// The permission changes Claude Code suggests, limited to this
/// session: its default writes them into the project's settings file.
fn session_updates(request: &Value) -> Vec<Value> {
	let suggested = request.get("permission_suggestions").and_then(Value::as_array);
	let of_type = |kind: &str| -> Vec<Value> {
		suggested
			.into_iter()
			.flatten()
			.filter(|update| update.get("type").and_then(Value::as_str) == Some(kind))
			.filter(|update| match kind {
				"addRules" => update.get("behavior").and_then(Value::as_str) == Some("allow"),
				"setMode" => update.get("mode").and_then(Value::as_str) == Some("acceptEdits"),
				_ => true,
			})
			.map(|update| {
				let mut update = update.clone();
				update["destination"] = json!("session");
				update
			})
			.collect()
	};
	let mut updates = of_type("addRules");
	// Accepting every edit is broader than a rule, so it is offered only
	// when Claude Code has no rule to suggest.
	if updates.is_empty() {
		updates = of_type("setMode");
	}
	updates.extend(of_type("addDirectories"));
	updates
}

/// Says exactly what "for this session" covers.
fn grant_label(updates: &[Value]) -> String {
	let mut parts: Vec<String> = Vec::new();
	for update in updates {
		match update.get("type").and_then(Value::as_str) {
			Some("addRules") => parts.extend(rules_of(update)),
			Some("setMode") => parts.push("all file edits".to_owned()),
			Some("addDirectories") => parts.extend(
				update
					.get("directories")
					.and_then(Value::as_array)
					.into_iter()
					.flatten()
					.filter_map(Value::as_str)
					.map(|dir| format!("access to {dir}")),
			),
			_ => {}
		}
	}
	format!("Allow for this session: {}", parts.join(", "))
}

fn rules_of(update: &Value) -> Vec<String> {
	update
		.get("rules")
		.and_then(Value::as_array)
		.into_iter()
		.flatten()
		.filter_map(|rule| {
			let tool = rule.get("toolName").and_then(Value::as_str)?;
			Some(match rule.get("ruleContent").and_then(Value::as_str) {
				Some(content) => format!("{tool}({content})"),
				None => tool.to_owned(),
			})
		})
		.collect()
}

fn own_questions(request: &Value) -> Option<&Vec<Value>> {
	if request.get("tool_name").and_then(Value::as_str) != Some("AskUserQuestion") {
		return None;
	}
	let questions = request.pointer("/input/questions")?.as_array()?;
	// The card needs two options per question.
	(!questions.is_empty() && questions.iter().all(|q| option_labels(q).len() >= 2)).then_some(questions)
}

fn option_labels(question: &Value) -> Vec<&str> {
	question
		.get("options")
		.and_then(Value::as_array)
		.into_iter()
		.flatten()
		.filter_map(|option| option.get("label").and_then(Value::as_str))
		.collect()
}

/// The user's answer, in Claude Code's terms. Anything but a clear yes
/// is a no.
pub(super) fn permission_response(request: &Value, answer: &Value) -> Value {
	let answers = answer
		.get("answers")
		.and_then(Value::as_array)
		.cloned()
		.unwrap_or_default();
	let deny = |message: &str| json!({ "behavior": "deny", "message": message });
	if answers.is_empty() {
		return deny("The user did not answer. Read their next message before going on.");
	}
	let input = request.get("input").cloned().unwrap_or_else(|| json!({}));
	if let Some(questions) = own_questions(request) {
		let mut input = input;
		input["answers"] = own_answers(questions, &answers);
		return json!({ "behavior": "allow", "updatedInput": input });
	}
	let first = &answers[0];
	let note = first
		.get("free_text")
		.and_then(Value::as_str)
		.unwrap_or_default()
		.trim();
	match first.pointer("/selected/0").and_then(Value::as_str) {
		Some("once") => json!({ "behavior": "allow", "updatedInput": input }),
		Some("session") => json!({
			"behavior": "allow",
			"updatedInput": input,
			"updatedPermissions": session_updates(request),
		}),
		_ if !note.is_empty() => deny(&format!("The user said no: {note}")),
		_ => deny("The user said no."),
	}
}

/// Question text to chosen labels (or typed answer), as Claude's
/// question tool expects.
fn own_answers(questions: &[Value], answers: &[Value]) -> Value {
	let mut out = serde_json::Map::new();
	for answer in answers {
		let index = answer
			.get("question_id")
			.and_then(Value::as_str)
			.and_then(|id| id.parse::<usize>().ok());
		let Some(question) = index.and_then(|index| questions.get(index)) else {
			continue;
		};
		let labels = option_labels(question);
		let mut chosen: Vec<&str> = answer
			.get("selected")
			.and_then(Value::as_array)
			.into_iter()
			.flatten()
			.filter_map(|id| labels.get(id.as_str()?.parse::<usize>().ok()?).copied())
			.collect();
		chosen.extend(
			answer
				.get("free_text")
				.and_then(Value::as_str)
				.filter(|t| !t.trim().is_empty()),
		);
		let text = question.get("question").and_then(Value::as_str).unwrap_or_default();
		out.insert(text.to_owned(), json!(chosen.join(", ")));
	}
	Value::Object(out)
}

/// Keeps the last few kilobytes of stderr for error messages.
pub(super) fn collect_stderr(stderr: Option<tokio::process::ChildStderr>) -> Arc<std::sync::Mutex<String>> {
	let tail = Arc::new(std::sync::Mutex::new(String::new()));
	let Some(mut stderr) = stderr else {
		return tail;
	};
	let sink = tail.clone();
	tokio::spawn(async move {
		let mut buf = [0u8; 4096];
		while let Ok(n) = stderr.read(&mut buf).await {
			if n == 0 {
				break;
			}
			let Ok(mut tail) = sink.lock() else {
				break;
			};
			tail.push_str(&String::from_utf8_lossy(&buf[..n]));
			if tail.len() > 4000 {
				let cut = tail.len() - 4000;
				let cut = (cut..tail.len()).find(|i| tail.is_char_boundary(*i)).unwrap_or(cut);
				tail.drain(..cut);
			}
		}
	});
	tail
}

/// Claude Code's stream, translated into moon-ide events and records.
pub(super) struct TurnTranslator {
	state: Arc<CoderState>,
	rt: Arc<SessionRuntime>,
	sink: FolderEventSink,
	/// Where the chat's files are.
	folder: Arc<WorkspaceFolderEntry>,
	provider_id: String,
	results: usize,
	/// The plan refused a request of this turn, with the time of its reset when
	/// Claude Code gave one.
	limit: Option<Option<i64>>,
	/// Claude Code announced its session (`system/init`).
	started_session: bool,
	pub(super) model: String,
	/// The assistant message being built, keyed by Claude's message
	/// id: Claude Code sends one `assistant` line per content block.
	current: Option<AssistantRow>,
	/// When each tool call started, for its duration.
	tool_started: HashMap<String, Instant>,
	/// Claude's tool names and inputs, by call id, until the result is in.
	tool_calls: HashMap<String, (String, Value)>,
}

struct AssistantRow {
	claude_id: String,
	id: String,
	started: bool,
	text: String,
	thinking: String,
	/// Text and thinking already shown from partial messages.
	streamed_text: bool,
	streamed_thinking: bool,
	tool_calls: Vec<ToolCall>,
}

impl TurnTranslator {
	pub(super) fn new(
		state: Arc<CoderState>,
		rt: Arc<SessionRuntime>,
		sink: FolderEventSink,
		folder: Arc<WorkspaceFolderEntry>,
		provider_id: String,
	) -> Self {
		Self {
			state,
			rt,
			sink,
			folder,
			provider_id,
			results: 0,
			limit: None,
			started_session: false,
			model: String::new(),
			current: None,
			tool_started: HashMap::new(),
			tool_calls: HashMap::new(),
		}
	}

	/// Handles one output line; `Some` when it was a `result`.
	async fn handle(&mut self, message: &Value) -> Option<Result<(), CoderError>> {
		// Sub-agents' own traffic (Claude Code's `Task`) shows as the
		// tool call that started them, not inline.
		if message.get("parent_tool_use_id").is_some_and(|p| !p.is_null()) {
			self.count_hidden(&message["message"]);
			return None;
		}
		match message.get("type").and_then(Value::as_str)? {
			"system" => {
				if message.get("subtype").and_then(Value::as_str) == Some("init") {
					self.started_session = true;
					if let Some(model) = message.get("model").and_then(Value::as_str) {
						self.model = model.to_owned();
					}
				}
				None
			}
			"stream_event" => {
				self.stream_event(message.get("event")?);
				None
			}
			"assistant" => {
				self.assistant(message.get("message")?).await;
				None
			}
			"user" => {
				self.tool_results(message.get("message")?).await;
				None
			}
			"rate_limit_event" => {
				if let Some(info) = message.get("rate_limit_info") {
					self.state.record_claude_rate_limit(&self.provider_id, info);
					let is_refused = info.get("status").and_then(Value::as_str) == Some("rejected");
					self.limit = is_refused.then(|| info.get("resetsAt").and_then(Value::as_i64));
				}
				None
			}
			"result" => {
				self.finish_assistant().await;
				self.results += 1;
				Some(self.result(message).await)
			}
			_ => None,
		}
	}

	/// The row in progress (callers close a different message first).
	fn row(&mut self, claude_id: &str) -> &mut AssistantRow {
		self.current.get_or_insert_with(|| AssistantRow {
			claude_id: claude_id.to_owned(),
			id: new_message_id(),
			started: false,
			text: String::new(),
			thinking: String::new(),
			streamed_text: false,
			streamed_thinking: false,
			tool_calls: Vec::new(),
		})
	}

	/// Whether the tool call `id` is shown and has no result yet.
	pub(super) fn knows_call(&self, id: &str) -> bool {
		self.tool_started.contains_key(id)
	}

	pub(super) fn stream_event(&mut self, event: &Value) {
		if event.get("type").and_then(Value::as_str) != Some("content_block_delta") {
			return;
		}
		let Some(delta) = event.get("delta") else {
			return;
		};
		let (is_text, chunk) = match delta.get("type").and_then(Value::as_str) {
			Some("text_delta") => (true, delta.get("text").and_then(Value::as_str)),
			Some("thinking_delta") => (false, delta.get("thinking").and_then(Value::as_str)),
			_ => return,
		};
		let Some(chunk) = chunk else {
			return;
		};
		let sink = self.sink.clone();
		// Partial messages carry no message id; they belong to the row
		// in progress, or open one that the full message then joins.
		let claude_id = self.current.as_ref().map(|r| r.claude_id.clone()).unwrap_or_default();
		let row = self.row(&claude_id);
		if !row.started {
			row.started = true;
			sink.send(CoderEvent::AssistantMessageStart { id: row.id.clone() });
		}
		if is_text {
			row.streamed_text = true;
			sink.send(CoderEvent::AssistantMessageDelta {
				id: row.id.clone(),
				delta: chunk.to_owned(),
			});
		} else {
			row.streamed_thinking = true;
			sink.send(CoderEvent::AssistantThinkingDelta {
				id: row.id.clone(),
				delta: chunk.to_owned(),
			});
		}
	}

	pub(super) async fn assistant(&mut self, message: &Value) {
		let claude_id = message.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
		if let Some(model) = message.get("model").and_then(Value::as_str) {
			if !model.starts_with('<') {
				self.model = model.to_owned();
			}
		}
		// A different message: the previous one is complete.
		let other = self
			.current
			.as_ref()
			.is_some_and(|row| !row.claude_id.is_empty() && row.claude_id != claude_id);
		if other {
			self.finish_assistant().await;
		}
		let sink = self.sink.clone();
		let blocks: Vec<Value> = message
			.get("content")
			.and_then(Value::as_array)
			.cloned()
			.unwrap_or_default();
		let mut new_calls = Vec::new();
		let row = self.row(&claude_id);
		row.claude_id = claude_id;
		for block in &blocks {
			match block.get("type").and_then(Value::as_str) {
				Some("text") => {
					let text = block.get("text").and_then(Value::as_str).unwrap_or_default();
					if !row.streamed_text {
						if !row.started {
							row.started = true;
							sink.send(CoderEvent::AssistantMessageStart { id: row.id.clone() });
						}
						sink.send(CoderEvent::AssistantMessageDelta {
							id: row.id.clone(),
							delta: text.to_owned(),
						});
					}
					row.text.push_str(text);
				}
				Some("thinking") => {
					let thinking = block.get("thinking").and_then(Value::as_str).unwrap_or_default();
					row.thinking.push_str(thinking);
				}
				Some("tool_use") => {
					let id = block.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
					let name = block.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
					let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
					let (moon_name, moon_args) = moon_tool(&name, &input);
					let args = moon_args.to_string();
					row.tool_calls.push(ToolCall {
						id: id.clone(),
						kind: "function".into(),
						function: FunctionCall {
							name: moon_name.clone(),
							arguments: args.clone(),
						},
						extra_content: None,
					});
					new_calls.push((id, name, input, moon_name, args));
				}
				_ => {}
			}
		}
		for (id, claude_name, input, moon_name, args) in new_calls {
			self.tool_started.insert(id.clone(), Instant::now());
			self.tool_calls.insert(id.clone(), (claude_name, input));
			self.sink.send(CoderEvent::ToolCall {
				id,
				name: moon_name,
				args: serde_json::from_str(&args).unwrap_or(Value::Null),
				started_at_ms: Some(current_time_ms()),
			});
		}
	}

	/// Closes the assistant message in progress: final event, record,
	/// and its place in the in-memory transcript.
	pub(super) async fn finish_assistant(&mut self) {
		let Some(row) = self.current.take() else {
			return;
		};
		if row.text.is_empty() && row.thinking.is_empty() && row.tool_calls.is_empty() {
			return;
		}
		let thinking = (!row.thinking.is_empty()).then(|| row.thinking.clone());
		if row.started || !row.text.is_empty() || thinking.is_some() {
			if !row.started {
				self.sink.send(CoderEvent::AssistantMessageStart { id: row.id.clone() });
			}
			if !row.streamed_thinking {
				if let Some(thinking) = &thinking {
					self.sink.send(CoderEvent::AssistantThinkingDelta {
						id: row.id.clone(),
						delta: thinking.clone(),
					});
				}
			}
			self.sink.send(CoderEvent::AssistantMessageEnd {
				id: row.id.clone(),
				text: row.text.clone(),
				thinking: thinking.clone(),
				created_at_ms: Some(current_time_ms()),
			});
		}
		let response = AssistantResponse {
			content: (!row.text.is_empty()).then(|| row.text.clone()),
			thinking,
			thinking_blocks: Vec::new(),
			tool_calls: row.tool_calls.clone(),
			usage: None,
			stop_reason: None,
		};
		persist_assistant_record(&self.rt, &response, Some(self.pi_model())).await;
		self.rt.session.lock().await.messages.push(ChatMessage::Assistant {
			content: response.content.clone(),
			thinking_blocks: Vec::new(),
			tool_calls: row.tool_calls,
		});
	}

	pub(super) async fn tool_results(&mut self, message: &Value) {
		let Some(blocks) = message.get("content").and_then(Value::as_array) else {
			return;
		};
		let results: Vec<&Value> = blocks
			.iter()
			.filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_result"))
			.collect();
		if results.is_empty() {
			return;
		}
		self.finish_assistant().await;
		for block in results {
			let id = block
				.get("tool_use_id")
				.and_then(Value::as_str)
				.unwrap_or_default()
				.to_owned();
			let is_error = block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
			let text = tool_result_text(block.get("content"));
			let duration_ms = self.tool_started.remove(&id).map(|t| t.elapsed().as_millis() as u64);
			let moon_name = self.count_call(&id, is_error, text.len());
			self.sink.send(CoderEvent::ToolResult {
				id: id.clone(),
				result: Value::String(text.clone()),
				is_error,
				duration_ms,
			});
			persist_tool_record(&self.rt, &id, &moon_name, &text, duration_ms, &[]).await;
			self.rt.session.lock().await.messages.push(ChatMessage::Tool {
				tool_call_id: id,
				tool_name: Some(moon_name),
				content: text,
				images: Vec::new(),
			});
		}
	}

	/// A sub-agent's calls aren't shown, but its searches and reads count.
	fn count_hidden(&mut self, message: &Value) {
		let blocks = message.get("content").and_then(Value::as_array);
		for block in blocks.into_iter().flatten() {
			match block["type"].as_str() {
				Some("tool_use") => {
					let id = block["id"].as_str().unwrap_or_default().to_owned();
					let name = block["name"].as_str().unwrap_or_default().to_owned();
					self.tool_calls.insert(id, (name, block["input"].clone()));
				}
				Some("tool_result") => {
					let id = block["tool_use_id"].as_str().unwrap_or_default();
					let shown = tool_result_text(block.get("content")).len();
					self.count_call(id, block["is_error"] == true, shown);
				}
				_ => {}
			}
		}
	}

	/// Counts a call that ended and showed the agent `shown` bytes, and gives the
	/// tool's name in this app.
	fn count_call(&mut self, id: &str, is_error: bool, shown: usize) -> String {
		let (name, input) = self.tool_calls.remove(id).unwrap_or_default();
		let (name, args) = moon_tool(&name, &input);
		if !is_error {
			// Claude Code reads a relative path from the folder it runs in.
			let read = args["path"]
				.as_str()
				.map(|path| Path::new(&self.folder.folder.path).join(path));
			let graphs = &self.state.tools.graphs;
			graphs.count_tool(
				&self.sink.chat(&self.folder, self.rt.graph_files()),
				&name,
				read.as_deref().map(|file| FileRead { file, shown }),
			);
		}
		name
	}

	async fn result(&mut self, message: &Value) -> Result<(), CoderError> {
		if let Some(usage) = message.get("usage") {
			self.usage(usage, message.get("modelUsage")).await;
		}
		let failed = message.get("is_error").and_then(Value::as_bool).unwrap_or(false)
			|| message
				.get("subtype")
				.and_then(Value::as_str)
				.is_some_and(|s| s != "success");
		if !failed {
			return Ok(());
		}
		let text = message
			.get("result")
			.and_then(Value::as_str)
			.filter(|t| !t.trim().is_empty())
			.map(str::to_owned)
			.or_else(|| {
				message
					.get("errors")
					.and_then(Value::as_array)
					.map(|errors| errors.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; "))
			})
			.filter(|t| !t.trim().is_empty())
			.unwrap_or_else(|| {
				format!(
					"Claude Code stopped ({})",
					message
						.get("terminal_reason")
						.or_else(|| message.get("subtype"))
						.and_then(Value::as_str)
						.unwrap_or("error")
				)
			});
		match self.limit {
			Some(resets_at) => Err(CoderError::PlanLimit {
				message: text,
				resets_at,
			}),
			None => Err(CoderError::Internal(text)),
		}
	}

	pub(super) async fn usage(&mut self, usage: &Value, model_usage: Option<&Value>) {
		let n = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0) as u32;
		let cache_read = n("cache_read_input_tokens");
		let cache_creation = n("cache_creation_input_tokens");
		let prompt = n("input_tokens") + cache_read + cache_creation;
		let completion = n("output_tokens");
		let context_window = model_usage
			.and_then(Value::as_object)
			.and_then(|m| m.values().filter_map(|v| v.get("contextWindow")?.as_u64()).max())
			.unwrap_or(200_000) as u32;
		let response = AssistantResponse {
			content: None,
			thinking: None,
			thinking_blocks: Vec::new(),
			tool_calls: Vec::new(),
			stop_reason: None,
			usage: Some(crate::inference::TokenUsage {
				prompt_tokens: prompt,
				completion_tokens: completion,
				total_tokens: prompt + completion,
				cache_read_input_tokens: cache_read,
				cache_creation_input_tokens: cache_creation,
			}),
		};
		persist_usage_record(&self.rt, &response).await;
		self.sink.send(CoderEvent::TokenUsage {
			prompt_tokens: prompt,
			completion_tokens: completion,
			total_tokens: prompt + completion,
			context_window,
			source: TokenUsageSource::Provider,
			session_cache_hits: 0,
			session_requests: 0,
			model: self.model.clone(),
			cache_read_tokens: cache_read,
			cache_creation_tokens: cache_creation,
		});
	}

	fn pi_model(&self) -> String {
		if self.model.is_empty() {
			"claude-code".to_owned()
		} else {
			self.model.clone()
		}
	}

	/// The process ended without the result that ends a turn.
	fn exited(&self, interrupted: bool, stderr: &std::sync::Mutex<String>) -> Result<(), CoderError> {
		if interrupted {
			return Err(CoderError::Aborted);
		}
		if self.results > 0 {
			return Ok(());
		}
		let tail = stderr.lock().map(|s| s.trim().to_owned()).unwrap_or_default();
		Err(CoderError::Internal(if tail.is_empty() {
			"Claude Code exited without answering".to_owned()
		} else {
			format!("Claude Code exited: {tail}")
		}))
	}
}

impl CoderState {
	/// Folds one `rate_limit_event` into the provider's plan usage:
	/// the five-hour window as the short one, the weekly as the long
	/// one, in the ChatGPT plan's shape so the same gauge shows both.
	pub(super) fn record_claude_rate_limit(&self, provider_id: &str, info: &Value) {
		let Ok(mut all) = self.claude_usage.lock() else {
			return;
		};
		let usage = all.entry(provider_id.to_owned()).or_insert(ChatGptUsage {
			plan_type: None,
			primary: None,
			secondary: None,
			limit_reached: false,
			credits_balance: None,
			resets_available: None,
		});
		let rejected = info.get("status").and_then(Value::as_str) == Some("rejected");
		let window = |kind: &str, seconds: u64| {
			// Newer versions report every window at once, older ones the
			// one that changed.
			let unified = info.pointer(&format!("/unifiedWindows/{kind}"));
			let single = (info.get("rateLimitType").and_then(Value::as_str) == Some(kind)).then_some(info);
			let window = unified.or(single)?;
			let used = window.get("utilization").and_then(Value::as_f64);
			Some(ChatGptUsageWindow {
				used_percent: used.map_or(if rejected { 100.0 } else { 0.0 }, |u| (u * 100.0).clamp(0.0, 100.0)),
				window_seconds: Some(seconds),
				resets_at: window.get("resetsAt").and_then(Value::as_i64),
			})
		};
		if let Some(five_hours) = window("five_hour", 5 * 3600) {
			usage.primary = Some(five_hours);
		}
		if let Some(week) = window("seven_day", 7 * 24 * 3600) {
			usage.secondary = Some(week);
		}
		usage.limit_reached = rejected;
		if info.get("isUsingOverage").and_then(Value::as_bool) == Some(true) {
			usage.credits_balance = Some("using extra usage".to_owned());
		}
	}

	pub(super) fn claude_usage(&self, provider_id: &str) -> Option<ChatGptUsage> {
		self.claude_usage.lock().ok()?.get(provider_id).cloned()
	}
}

/// moon-ide's name and argument shape for Claude Code's common tools,
/// so they render like the native ones; others keep their own.
fn moon_tool(name: &str, input: &Value) -> (String, Value) {
	let s = |key: &str| input.get(key).cloned().unwrap_or(Value::Null);
	match name {
		"Bash" => ("bash".into(), json!({ "cmd": s("command") })),
		"Read" => {
			let mut args = json!({ "path": s("file_path") });
			if let Some(offset) = input.get("offset").and_then(Value::as_u64) {
				args["start_line"] = json!(offset);
				if let Some(limit) = input.get("limit").and_then(Value::as_u64) {
					args["end_line"] = json!(offset + limit.saturating_sub(1));
				}
			}
			("read_file".into(), args)
		}
		"Write" => (
			"write_file".into(),
			json!({ "path": s("file_path"), "content": s("content") }),
		),
		"Edit" => (
			"edit_file".into(),
			json!({ "path": s("file_path"), "find": s("old_string"), "replace": s("new_string") }),
		),
		"Grep" => ("grep".into(), json!({ "pattern": s("pattern"), "path": s("path") })),
		"WebSearch" => ("web_search".into(), json!({ "query": s("query") })),
		"WebFetch" => ("web_fetch".into(), json!({ "url": s("url") })),
		_ => (claude_tools::own_name(name).unwrap_or(name).to_owned(), input.clone()),
	}
}

pub(super) fn tool_result_text(content: Option<&Value>) -> String {
	match content {
		Some(Value::String(text)) => text.clone(),
		Some(Value::Array(blocks)) => blocks
			.iter()
			.filter_map(|b| b.get("text").and_then(Value::as_str))
			.collect::<Vec<_>>()
			.join("\n"),
		Some(other) => other.to_string(),
		None => String::new(),
	}
}

#[cfg(test)]
pub(super) mod tests {
	use super::*;

	/// A stand-in `claude` that logs how it was started and replays
	/// one recorded turn: streamed text, a tool call and its result,
	/// a final answer, a rate-limit report and the result.
	#[cfg(unix)]
	const FAKE_CLAUDE: &str = r#"#!/bin/sh
echo "$*" | tr '\n' ' ' >> "$(dirname "$0")/args.log"
echo >> "$(dirname "$0")/args.log"
echo "key:$ANTHROPIC_API_KEY" >> "$(dirname "$0")/env.log"
read -r line
printf '%s\n' "$line" >> "$(dirname "$0")/stdin.log"
cat <<'END'
{"type":"system","subtype":"init","session_id":"s","model":"claude-opus-5-5","tools":[]}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Let me "}}}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"look."}}}
{"type":"assistant","message":{"id":"msg_1","model":"claude-opus-5-5","content":[{"type":"text","text":"Let me look."}]},"parent_tool_use_id":null}
{"type":"assistant","message":{"id":"msg_1","model":"claude-opus-5-5","content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"ls"}}]},"parent_tool_use_id":null}
{"type":"assistant","message":{"id":"msg_sub","content":[{"type":"text","text":"sub-agent chatter"}]},"parent_tool_use_id":"toolu_9"}
{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"a.txt\nb.txt","is_error":false}]},"parent_tool_use_id":null}
{"type":"assistant","message":{"id":"msg_2","model":"claude-opus-5-5","content":[{"type":"text","text":"Two files."}]},"parent_tool_use_id":null}
{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"five_hour","utilization":0.42,"resetsAt":1800000000}}
{"type":"result","subtype":"success","is_error":false,"result":"Two files.","usage":{"input_tokens":10,"output_tokens":20,"cache_read_input_tokens":1000,"cache_creation_input_tokens":5},"modelUsage":{"claude-opus-5-5":{"contextWindow":1000000}}}
END
cat > /dev/null
"#;

	#[cfg(unix)]
	#[tokio::test]
	async fn a_turn_runs_in_claude_code_and_reads_like_any_other() {
		let (coder, claude_home, _dirs, session) = claude_workspace(FAKE_CLAUDE).await;
		let mut events = coder.subscribe();

		coder.send("what is here?".into(), Vec::new()).await.unwrap();
		let mut seen = Vec::new();
		let settled = tokio::time::timeout(Duration::from_secs(20), async {
			loop {
				let envelope = events.recv().await.unwrap();
				let done = matches!(
					envelope.event,
					CoderEvent::TurnComplete | CoderEvent::Error { .. } | CoderEvent::Aborted
				);
				seen.push(envelope.event);
				if done {
					return;
				}
			}
		})
		.await;
		assert!(settled.is_ok(), "the turn settles: {seen:?}");
		assert!(
			matches!(seen.last(), Some(CoderEvent::TurnComplete)),
			"events: {seen:?}"
		);

		let tool_call = seen.iter().find_map(|e| match e {
			CoderEvent::ToolCall { name, args, .. } => Some((name.clone(), args.clone())),
			_ => None,
		});
		assert_eq!(tool_call, Some(("bash".into(), json!({ "cmd": "ls" }))));
		let ends: Vec<String> = seen
			.iter()
			.filter_map(|e| match e {
				CoderEvent::AssistantMessageEnd { text, .. } => Some(text.clone()),
				_ => None,
			})
			.collect();
		assert_eq!(ends, ["Let me look.", "Two files."], "sub-agent text stays out");
		assert!(seen.iter().any(|e| matches!(
			e,
			CoderEvent::TokenUsage {
				prompt_tokens: 1015,
				context_window: 1_000_000,
				..
			}
		)));

		let usage = coder.chatgpt_usage("prov-claude").await.unwrap();
		assert_eq!(usage.primary.map(|w| w.used_percent.round()), Some(42.0));

		let read = |name: &str| std::fs::read_to_string(claude_home.join(name)).unwrap_or_default();
		assert!(
			read("args.log").contains("--session-id"),
			"first turn creates: {}",
			read("args.log")
		);
		assert!(read("args.log").contains("--model opus"));
		assert_eq!(read("env.log").trim(), "key:", "the plan pays, not an API key");
		assert!(!read("args.log").contains("bypassPermissions"));
		assert!(read("args.log").contains("--permission-prompt-tool stdio"));
		assert!(read("stdin.log").contains("what is here?"));

		// The second turn resumes the session the first one created,
		// sending only the new message.
		coder.send("and now?".into(), Vec::new()).await.unwrap();
		let second = tokio::time::timeout(Duration::from_secs(20), async {
			loop {
				if matches!(events.recv().await.unwrap().event, CoderEvent::TurnComplete) {
					break;
				}
			}
		})
		.await;
		assert!(second.is_ok(), "the second turn settles");
		let args = read("args.log");
		let second_args = args.lines().nth(1).unwrap_or_default();
		assert!(second_args.contains("--resume"), "second turn resumes: {second_args}");
		let stdin = read("stdin.log");
		let second_input = stdin.lines().nth(1).unwrap_or_default();
		assert!(second_input.contains("and now?") && !second_input.contains("what is here?"));

		// Rewinding is refused rather than silently diverging.
		let err = coder.revert_to_message_in(&session.id, 0).await.unwrap_err();
		assert!(err.to_string().contains("Claude Code"), "{err}");

		// The chat says it is on Claude, also once the workspace isn't.
		coder.state.models.write().await.active_provider = None;
		let on_claude = Some(CoderProviderLock::User {
			id: "prov-claude".into(),
		});
		assert_eq!(coder.status().await.unwrap().session_provider, on_claude);

		// It can leave with its whole conversation, and come back to a new
		// Claude session that is handed it.
		coder.set_session_provider(Some(CoderProviderLock::Hf)).await.unwrap();
		let (rt, _, _) = coder.state.active_visible_runtime().await.unwrap();
		{
			let session = rt.session.lock().await;
			assert!(session.header.claude_code.is_none());
			let answers = session.messages.iter().filter(|m| is_reply(m)).count();
			assert!(answers >= 4, "both turns stay: {answers}");
		}
		coder.set_session_provider(on_claude).await.unwrap();
		coder.send("back again".into(), Vec::new()).await.unwrap();
		wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
		let args = read("args.log");
		assert!(
			args.lines().nth(2).unwrap_or_default().contains("--session-id"),
			"{args}"
		);
		let stdin = read("stdin.log");
		let third = stdin.lines().nth(2).unwrap_or_default();
		assert!(
			third.contains("back again") && third.contains("what is here?"),
			"{third}"
		);
	}

	/// Sets up a workspace whose active provider is a Claude plan, with
	/// `script` standing in for `claude`.
	#[cfg(unix)]
	pub(in crate::runner) async fn claude_workspace(
		script: &str,
	) -> (CoderHandle, Utf8PathBuf, Vec<tempfile::TempDir>, SessionSummary) {
		let made = new_claude_workspace(script).await;
		made.0.state.inference.cloud().allow().unwrap();
		made
	}

	/// The same without a yes for chats without a project.
	async fn new_claude_workspace(script: &str) -> (CoderHandle, Utf8PathBuf, Vec<tempfile::TempDir>, SessionSummary) {
		// Every stand-in is signed in, and names chats without logging it.
		let script = script.replacen(
			"#!/bin/sh\n",
			"#!/bin/sh\n[ \"$1\" = auth ] && { echo '{\"loggedIn\":true}'; exit 0; }\n[ \"$2\" = --restricted ] && { echo '{\"result\":\"A title\"}'; exit 0; }\n",
			1,
		);
		keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
		let folder_dir = tempfile::TempDir::new().unwrap();
		let folder = Utf8PathBuf::from_path_buf(moon_gate::canonical(folder_dir.path()).unwrap()).unwrap();
		let registry = Arc::new(WorkspaceRegistry::new("test-workspace".into()));
		registry.add_folder(folder.clone()).await.unwrap();
		let data_dir = tempfile::TempDir::new().unwrap();
		let data = Utf8PathBuf::from_path_buf(data_dir.path().to_path_buf()).unwrap();
		let claude_home = data.join("claude");
		std::fs::create_dir_all(&claude_home).unwrap();
		let program = claude_home.join("claude");
		std::fs::write(&program, script).unwrap();
		{
			use std::os::unix::fs::PermissionsExt;
			std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
		}
		let mut models = CoderModels::default();
		models.providers.push(moon_protocol::coder_models::CoderProviderConfig {
			id: "prov-claude".into(),
			label: "Claude".into(),
			kind: moon_protocol::coder_models::ProviderKind::ClaudeCode,
			base_url: program.to_string(),
			standard_model: "opus".into(),
			cheap_model: String::new(),
			payload_cap_mb: None,
			subagent_model: None,
			has_api_key: false,
		});
		models.active_provider = Some("prov-claude".into());
		let coder = CoderHandle::new(
			registry,
			data.join("workspaces"),
			data.join("coder-sessions"),
			data.join("folder-summaries"),
			models,
			Arc::new(moon_terminal::TerminalRegistry::default()),
		)
		.unwrap();
		let session = coder.new_session().await.unwrap();
		(coder, claude_home, vec![folder_dir, data_dir], session)
	}

	#[cfg(unix)]
	pub(in crate::runner) async fn wait_for(
		events: &mut broadcast::Receiver<CoderEventEnvelope>,
		pred: impl Fn(&CoderEvent) -> bool,
	) -> Vec<CoderEvent> {
		let mut seen = Vec::new();
		let found = tokio::time::timeout(Duration::from_secs(20), async {
			loop {
				let event = events.recv().await.unwrap().event;
				let hit = pred(&event);
				seen.push(event);
				if hit {
					return;
				}
			}
		})
		.await;
		assert!(found.is_ok(), "never saw the awaited event: {seen:?}");
		seen
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn the_chats_own_model_and_effort_win() {
		let (coder, claude_home, _dirs, session) = claude_workspace(FAKE_CLAUDE).await;
		{
			let rt = coder.state.active_visible_runtime().await.unwrap().0;
			let mut open = rt.session.lock().await;
			assert_eq!(open.header.id, session.id);
			open.header.model_override = Some(crate::models::SessionModel {
				provider: Some("prov-claude".into()),
				model: "haiku".into(),
			});
			open.header.reasoning_effort = Some("high".into());
		}
		let mut events = coder.subscribe();
		coder.send("hi".into(), Vec::new()).await.unwrap();
		wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
		let args = std::fs::read_to_string(claude_home.join("args.log")).unwrap();
		assert!(
			args.contains("--model haiku") && args.contains("--effort high"),
			"{args}"
		);
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn a_claude_chats_lookups_searches_and_reads_are_counted() {
		// Asks the graph, then opens a file it was told of, as does a
		// sub-agent with another one; a read that fails counts for nothing.
		let script = r#"#!/bin/sh
case "$*" in *mcp-config*) ;; *) cat > /dev/null; exit 0;; esac
read -r line
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
echo '{"type":"control_request","request_id":"r","request":{"subtype":"mcp_message","server_name":"rook","message":{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"code_graph","arguments":{"name":"two"}}}}}'
read -r reply
call() {
	echo '{"type":"assistant","message":{"id":"m'"$1"'","content":[{"type":"tool_use","id":"'"$1"'","name":"'"$2"'","input":'"$3"'}]},"parent_tool_use_id":'"$4"'}'
	echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"'"$1"'","content":"x","is_error":'"$5"'}]},"parent_tool_use_id":'"$4"'}'
}
call t1 Read '{"file_path":"'"$PWD"'/b.py"}' null false
call t2 Read '{"file_path":"'"$PWD"'/a.py"}' '"task"' false
call t3 Read '{"file_path":"'"$PWD"'/gone.py"}' null true
call t4 Grep '{"pattern":"two"}' null false
call t5 Glob '{"pattern":"*.py"}' '"task"' false
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
cat > /dev/null
"#;
		let (coder, claude_home, dirs, _) = claude_workspace(script).await;
		coder.start_sandbox();
		coder.graphs().wait_for_sandbox().await;
		if !coder
			.graphs()
			.is_on(&coder.state.workspaces.active_folder().await.unwrap())
		{
			eprintln!("skipped: the built-in sandbox or uv isn't there");
			return;
		}
		let path = dirs[0].path().canonicalize().unwrap();
		let path = path.to_str().unwrap();
		let node =
			|file: &str, label: &str| json!({ "id": label, "label": label, "source_file": file, "source_location": "L1" });
		let graph = json!({
			"nodes": [node("a.py", "one()"), node("b.py", "two()")],
			"links": [{ "source": "one()", "target": "two()", "relation": "calls" }],
		});
		place_index(&claude_home, path, &graph);

		let mut events = coder.subscribe();
		coder.send("what uses two?".into(), Vec::new()).await.unwrap();
		wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;

		let mut usage = coder.graphs().usage(path);
		for _ in 0..200 {
			if usage.searches == 2 && usage.reads == 2 && usage.answered == 1 {
				break;
			}
			tokio::time::sleep(Duration::from_millis(10)).await;
			usage = coder.graphs().usage(path);
		}
		assert_eq!(
			(usage.answered, usage.followed, usage.reads, usage.searches),
			(1, 2, 2, 2),
			"{usage:?}"
		);
	}

	/// Puts a ready-made index where the app looks for the one of `folder`.
	#[cfg(unix)]
	fn place_index(claude_home: &Utf8Path, folder: &str, graph: &Value) {
		let slug = crate::sessions::project_slug(folder.into());
		let index = claude_home.with_file_name("graphs").join(slug).join("graphify-out");
		std::fs::create_dir_all(&index).unwrap();
		std::fs::write(index.join("graph.json"), graph.to_string()).unwrap();
	}

	/// A stand-in `claude` that runs `first`, asks the graph for a function of
	/// the branch and one of the main checkout, and reads the branch's file.
	#[cfg(unix)]
	fn worktree_claude(first: &str) -> String {
		r#"#!/bin/sh
case "$*" in *mcp-config*) ;; *) cat > /dev/null; exit 0;; esac
read -r line
FIRST
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
for name in branch_only main_only; do
	echo '{"type":"control_request","request_id":"r","request":{"subtype":"mcp_message","server_name":"rook","message":{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"code_graph","arguments":{"name":"'"$name"'"}}}}}'
	read -r reply
	printf '%s\n' "$reply" >> "$(dirname "$0")/replies.log"
done
echo '{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"'"$PWD"'/branch.py"}}]},"parent_tool_use_id":null}'
echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"x","is_error":false}]},"parent_tool_use_id":null}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
cat > /dev/null
"#
		.replace("FIRST", first)
	}

	/// A project and a worktree of it, each with its own function and index.
	/// The chat works in the worktree, which is bound only when `is_bound`.
	#[cfg(unix)]
	struct WorktreeChat {
		coder: CoderHandle,
		claude_home: Utf8PathBuf,
		project: Utf8PathBuf,
		worktree: Utf8PathBuf,
		_dirs: Vec<tempfile::TempDir>,
	}

	#[cfg(unix)]
	impl WorktreeChat {
		async fn new(script: &str, is_bound: bool) -> WorktreeChat {
			let (coder, claude_home, dirs, _) = claude_workspace(script).await;
			let project = Utf8PathBuf::from_path_buf(dirs[0].path().canonicalize().unwrap()).unwrap();
			let worktree = project.join(".worktrees/branch");
			std::fs::create_dir_all(&worktree).unwrap();
			for (folder, name) in [(&project, "main"), (&worktree, "branch")] {
				let label = format!("{name}_only()");
				let file = format!("{name}.py");
				let node = json!({ "id": label, "label": label, "source_file": file, "source_location": "L1" });
				place_index(&claude_home, folder.as_str(), &json!({ "nodes": [node], "links": [] }));
			}
			std::fs::write(project.join("main.py"), "def main_only(): pass\n").unwrap();
			if is_bound {
				std::fs::write(worktree.join("branch.py"), "def branch_only(): pass\n").unwrap();
				let registry = &coder.state.workspaces;
				registry
					.add_worktree_folder(worktree.clone(), project.to_string(), "branch".into())
					.await
					.unwrap();
			}
			let rt = coder.state.active_visible_runtime().await.unwrap().0;
			rt.session.lock().await.header.worktree_root = Some(worktree.to_string());
			coder.start_sandbox();
			coder.graphs().wait_for_sandbox().await;
			WorktreeChat {
				coder,
				claude_home,
				project,
				worktree,
				_dirs: dirs,
			}
		}

		/// Runs one turn and gives what each lookup was told, and whether it failed.
		async fn ask(&self) -> Vec<(String, bool)> {
			let mut events = self.coder.subscribe();
			self.coder.send("where is it?".into(), Vec::new()).await.unwrap();
			wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
			let replies = std::fs::read_to_string(self.claude_home.join("replies.log")).unwrap();
			replies
				.lines()
				.map(|line| {
					let reply: Value = serde_json::from_str(line).unwrap();
					let result = &reply["response"]["response"]["mcp_response"]["result"];
					let text = result["content"][0]["text"].as_str().unwrap().to_owned();
					(text, result["isError"] == true)
				})
				.collect()
		}
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn a_claude_chat_in_a_worktree_is_answered_from_the_worktree() {
		let chat = WorktreeChat::new(&worktree_claude(""), true).await;
		let graphs = chat.coder.graphs();
		if !graphs.is_on(&chat.coder.state.workspaces.active_folder().await.unwrap()) {
			eprintln!("skipped: the built-in sandbox or uv isn't there");
			return;
		}

		let replies = chat.ask().await;
		let found: Vec<Value> = replies
			.iter()
			.map(|(text, is_error)| {
				assert!(!is_error, "{text}");
				serde_json::from_str::<Value>(text).unwrap()["found"].clone()
			})
			.collect();
		assert_eq!(found, [json!(1), json!(0)], "{replies:?}");

		// Counted for the project; the read is of the worktree's own file.
		let mut usage = graphs.usage(chat.project.as_str());
		for _ in 0..200 {
			if usage.answered == 1 && usage.empty == 1 && usage.reads == 1 {
				break;
			}
			tokio::time::sleep(Duration::from_millis(10)).await;
			usage = graphs.usage(chat.project.as_str());
		}
		assert_eq!(
			(usage.answered, usage.empty, usage.reads, usage.followed),
			(1, 1, 1, 1),
			"{usage:?}"
		);
		assert_eq!(graphs.usage(chat.worktree.as_str()).answered, 0);
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn a_claude_chat_whose_worktree_is_gone_is_answered_by_no_other_checkout() {
		// Not bound when the turn starts, and removed while it runs. Both fail
		// before anything is looked up, so neither needs the sandbox.
		for (first, is_bound) in [("", false), (r#"rm -r "$PWD""#, true)] {
			let chat = WorktreeChat::new(&worktree_claude(first), is_bound).await;
			let replies = chat.ask().await;
			assert_eq!(replies.len(), 2);
			for (text, is_error) in replies {
				assert!(is_error && text.contains("worktree"), "bound {is_bound}: {text}");
				assert!(text.contains(chat.worktree.as_str()), "{text}");
			}
		}
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn stop_interrupts_claude_code() {
		// Answers nothing until told to stop, then reports the
		// interrupted turn the way Claude Code does.
		let script = r#"#!/bin/sh
read -r line
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
echo '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"working"}}}'
while read -r line; do
	case "$line" in
		*interrupt*)
			echo "$line" >> "$(dirname "$0")/interrupts.log"
			echo '{"type":"result","subtype":"error_during_execution","is_error":true,"result":""}'
			exit 0;;
	esac
done
"#;
		let (coder, claude_home, _dirs, _) = claude_workspace(script).await;
		let mut events = coder.subscribe();
		coder.send("long job".into(), Vec::new()).await.unwrap();
		wait_for(&mut events, |e| matches!(e, CoderEvent::AssistantMessageDelta { .. })).await;
		coder.abort().await;
		let seen = wait_for(&mut events, |e| {
			matches!(
				e,
				CoderEvent::Aborted | CoderEvent::TurnComplete | CoderEvent::Error { .. }
			)
		})
		.await;
		assert!(matches!(seen.last(), Some(CoderEvent::Aborted)), "{seen:?}");
		let interrupts = std::fs::read_to_string(claude_home.join("interrupts.log")).unwrap_or_default();
		assert!(interrupts.contains("\"subtype\":\"interrupt\""), "{interrupts}");
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn a_message_sent_mid_turn_reaches_claude_code_in_the_same_turn() {
		// Works a while, then uses a tool; the message goes in there.
		let script = r#"#!/bin/sh
read -r first
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
sleep 2
echo '{"type":"assistant","message":{"id":"msg_0","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}]},"parent_tool_use_id":null}'
read -r second
printf '%s\n' "$second" >> "$(dirname "$0")/stdin.log"
echo '{"type":"assistant","message":{"id":"msg_1","content":[{"type":"text","text":"both seen"}]},"parent_tool_use_id":null}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"both seen"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"both seen"}'
cat > /dev/null
"#;
		let (coder, claude_home, _dirs, _) = claude_workspace(script).await;
		let mut events = coder.subscribe();
		coder.send("first".into(), Vec::new()).await.unwrap();
		// Let the turn start before steering it.
		tokio::time::sleep(Duration::from_millis(500)).await;
		coder.send("not this".into(), Vec::new()).await.unwrap();
		coder.send("also this".into(), Vec::new()).await.unwrap();
		// Until Claude Code's next step the user can take one back.
		tokio::time::sleep(Duration::from_millis(800)).await;
		let mut queued = Vec::new();
		while let Ok(envelope) = events.try_recv() {
			if let CoderEvent::UserMessage {
				id, text, queued: true, ..
			} = envelope.event
			{
				queued.push((id, text));
			}
		}
		assert_eq!(queued.len(), 2, "{queued:?}");
		let taken = coder.unqueue_steer(&queued[0].0).await.map(|steer| steer.text);
		assert_eq!(taken.as_deref(), Some("not this"));
		let seen = wait_for(&mut events, |e| {
			matches!(
				e,
				CoderEvent::TurnComplete | CoderEvent::Error { .. } | CoderEvent::Aborted
			)
		})
		.await;
		assert!(matches!(seen.last(), Some(CoderEvent::TurnComplete)), "{seen:?}");
		assert!(seen.iter().any(|e| matches!(e, CoderEvent::SteerDrained { .. })));
		let stdin = std::fs::read_to_string(claude_home.join("stdin.log")).unwrap_or_default();
		assert!(stdin.contains("also this") && !stdin.contains("not this"), "{stdin}");
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn claude_starts_a_session_in_the_app_with_the_model_asked_for() {
		// Greets the app's tools, starts a session with one, then ends.
		let script = r#"#!/bin/sh
echo "$*" | tr '\n' ' ' >> "$(dirname "$0")/args.log"
echo >> "$(dirname "$0")/args.log"
case "$*" in *mcp-config*) ;; *) cat > /dev/null; exit 0;; esac
read -r line
ask() {
	echo '{"type":"control_request","request_id":"r","request":{"subtype":"mcp_message","server_name":"rook","message":'"$1"'}}'
	read -r reply
	printf '%s\n' "$reply" >> "$(dirname "$0")/reply.log"
}
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
ask '{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}'
ask '{"jsonrpc":"2.0","method":"notifications/initialized"}'
ask '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
ask '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"spawn_worker","arguments":{"task":"make models","name":"models","worktree":false,"model":"astra"},"_meta":{"claudecode/toolUseId":"toolu_7"}}}'
ask '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"spawn_worker","arguments":{"task":"x","name":"y","worktree":false,"model":"nope"}}}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
cat > /dev/null
"#;
		let (coder, claude_home, _dirs, session) = claude_workspace(script).await;
		coder
			.state
			.models
			.write()
			.await
			.providers
			.push(moon_protocol::coder_models::CoderProviderConfig {
				id: "prov-gpt".into(),
				label: "ChatGPT".into(),
				kind: moon_protocol::coder_models::ProviderKind::Custom,
				// Refuses at once: the worker's own turn isn't what this tests.
				base_url: "http://127.0.0.1:9/v1".into(),
				standard_model: "gpt-6-astra".into(),
				cheap_model: String::new(),
				payload_cap_mb: None,
				subagent_model: None,
				has_api_key: false,
			});
		// What the user allowed in the chat goes along.
		let (rt, _) = coder.state.runtime_for_session(&session.id).await.unwrap();
		rt.host_grants
			.send_modify(|grants| *grants = host_command::ChatGrants::for_commands());

		let mut events = coder.subscribe();
		coder.send("use astra".into(), Vec::new()).await.unwrap();
		let seen = wait_for(&mut events, |e| matches!(e, CoderEvent::SubagentSpawned { .. })).await;
		let Some(CoderEvent::SubagentSpawned {
			tool_call_id,
			subagent_id,
			worker,
			..
		}) = seen.last()
		else {
			panic!("no session: {seen:?}");
		};
		assert!(
			*worker && tool_call_id == "toolu_7",
			"its card belongs to Claude's call"
		);
		let (worker_rt, _) = coder.state.runtime_for_session(subagent_id).await.unwrap();
		let header = worker_rt.session.lock().await.header.clone();
		assert_eq!(
			header.orchestrator_session_id.as_deref(),
			Some(session.id.as_str()),
			"nested under the chat"
		);
		let picked = header.model_override.unwrap();
		assert_eq!(
			(picked.provider.as_deref(), picked.model.as_str()),
			(Some("prov-gpt"), "gpt-6-astra")
		);
		assert_eq!(
			*worker_rt.host_grants.borrow(),
			host_command::ChatGrants::for_commands()
		);

		wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
		let read = |name: &str| std::fs::read_to_string(claude_home.join(name)).unwrap_or_default();
		let replies = read("reply.log");
		let replies: Vec<&str> = replies.lines().collect();
		assert!(
			replies[0].contains("mcp_response") && replies[0].contains("2025-11-25"),
			"{}",
			replies[0]
		);
		assert!(replies[2].contains("spawn_worker") && replies[2].contains("gpt-6-astra (ChatGPT)"));
		assert!(
			replies[3].contains(subagent_id.as_str()) && replies[3].contains("\"isError\":false"),
			"{}",
			replies[3]
		);
		assert!(
			replies[4].contains("\"isError\":true") && replies[4].contains("not an available model"),
			"{}",
			replies[4]
		);
		let args = read("args.log");
		assert_eq!(
			args
				.lines()
				.next()
				.unwrap_or_default()
				.matches("--append-system-prompt")
				.count(),
			1
		);
		// The chat itself is told to plan and open a PR.
		assert!(args.contains("## From task to pull request"));
	}

	/// Over real session files and a real index on disk: one chat in the
	/// project, one in a worktree of it.
	#[cfg(unix)]
	#[tokio::test]
	async fn the_work_map_joins_what_chats_changed_through_the_graph() {
		use moon_protocol::work_map::WorkMap;
		let (coder, claude_home, dirs, first) = claude_workspace("#!/bin/sh\n").await;
		let project = Utf8PathBuf::from_path_buf(dirs[0].path().canonicalize().unwrap()).unwrap();
		let worktree = project.join(".worktrees/page");
		std::fs::create_dir_all(&worktree).unwrap();
		let second = coder.new_session().await.unwrap();
		let gone = coder.new_session().await.unwrap();
		let changes = [
			(&first, None, "store.py"),
			(&second, Some(worktree.clone()), "page.py"),
			(&gone, Some(project.join(".worktrees/landed")), "store.py"),
		];
		// A chat without a message has no file yet.
		let dir = coder.sessions_dir_of(None).await.unwrap();
		for (chat, root, file) in changes {
			let (rt, _) = coder.state.runtime_for_session(&chat.id).await.unwrap();
			let mut session = rt.session.lock().await;
			session.header.worktree_root = root.map(String::from);
			let header = session.header.clone();
			let record = SessionRecord::TurnDiff {
				files: vec![file.into()],
				diff: String::new(),
			};
			sessions::append_record(&dir, &header, &record).await.unwrap();
		}
		let map = coder.work_map_in(None).await.unwrap();
		let row = |map: &WorkMap, chat: &SessionSummary| {
			let rows = map.sessions.iter();
			rows.clone().find(|row| row.session == chat.id).cloned()
		};
		assert_eq!(row(&map, &first).unwrap().changed, ["store.py"], "{map:?}");
		assert!(row(&map, &gone).is_none(), "its worktree is gone: {map:?}");
		assert!(!map.has_graph, "nothing is indexed yet: {map:?}");

		let node =
			|file: &str, label: &str| json!({ "id": label, "label": label, "source_file": file, "source_location": "L1" });
		let graph = json!({
			"nodes": [node("page.py", "page()"), node("store.py", "store()")],
			"links": [{ "source": "page()", "target": "store()", "relation": "calls" }],
		});
		place_index(&claude_home, project.as_str(), &graph);
		let map = coder.work_map_in(None).await.unwrap();
		assert!(map.has_graph);
		assert_eq!(row(&map, &first).unwrap().affects, ["page.py"], "{map:?}");
		// The worktree has no index of its own, so the project's answers.
		let met = &row(&map, &second).unwrap().uses_changes_of[0];
		assert_eq!(
			(&met.session, met.files.as_slice()),
			(&first.id, &["page.py".to_owned()][..])
		);
	}

	/// What a stand-in `claude` was started with, and its list of tools.
	#[cfg(unix)]
	async fn told_and_offered(is_worker: bool) -> (String, String) {
		let script = r#"#!/bin/sh
echo "$*" > "$(dirname "$0")/args.log"
read -r line
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
for ask in '"method":"tools/list"' '"method":"tools/call","params":{"name":"list_workers","arguments":{}}'; do
	echo '{"type":"control_request","request_id":"r","request":{"subtype":"mcp_message","server_name":"rook","message":{"jsonrpc":"2.0","id":1,'"$ask"'}}}'
	read -r reply
	printf '%s\n' "$reply" >> "$(dirname "$0")/reply.log"
done
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
cat > /dev/null
"#;
		let (coder, claude_home, _dirs, session) = claude_workspace(script).await;
		coder.state.tools.instructions.set(Some("Be brief.")).unwrap();
		if is_worker {
			let mut workers = coder.state.coordinator_workers.write().await;
			workers.register("the-coordinator", &session.id);
		}
		let mut events = coder.subscribe();
		coder.send("hi".into(), Vec::new()).await.unwrap();
		wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
		let read = |name: &str| std::fs::read_to_string(claude_home.join(name)).unwrap();
		(read("args.log"), read("reply.log"))
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn claude_is_told_the_graph_rule_whatever_the_user_wrote() {
		let (told, offered) = told_and_offered(false).await;
		assert!(told.contains("Be brief."), "{told}");
		assert_eq!(told.matches("call `mcp__rook__code_graph` first").count(), 1, "{told}");
		assert!(offered.contains("code_graph") && offered.contains("spawn_worker"));
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn a_worker_in_claude_gets_the_graph_but_no_workers_of_its_own() {
		let (told, offered) = told_and_offered(true).await;
		assert_eq!(told.matches("call `mcp__rook__code_graph` first").count(), 1, "{told}");
		assert!(!told.contains("mcp__rook__spawn_worker"), "{told}");
		let replies: Vec<&str> = offered.lines().collect();
		assert!(replies[0].contains("code_graph") && !replies[0].contains("spawn_worker"));
		// Its task is its goal (ADR 0188), which it has to report on.
		assert!(replies[0].contains(crate::goal::TOOL), "{}", replies[0]);
		// Not only unlisted: calling one by name is refused.
		assert!(replies[1].contains("there is no tool `list_workers`"), "{}", replies[1]);
	}

	#[test]
	fn a_sign_of_life_is_not_work() {
		for kind in ["keep_alive", "tool_progress"] {
			assert!(!shows_work(&json!({ "type": kind })), "{kind}");
		}
		for kind in [
			"assistant",
			"user",
			"stream_event",
			"control_request",
			"result",
			"system",
		] {
			assert!(shows_work(&json!({ "type": kind })), "{kind}");
		}
	}

	#[test]
	fn common_tools_render_as_moon_tools() {
		let (name, args) = moon_tool(
			"Edit",
			&json!({ "file_path": "/w/a.rs", "old_string": "a", "new_string": "b" }),
		);
		assert_eq!(name, "edit_file");
		assert_eq!(args, json!({ "path": "/w/a.rs", "find": "a", "replace": "b" }));

		let (name, args) = moon_tool("Read", &json!({ "file_path": "/w/a.rs", "offset": 10, "limit": 5 }));
		assert_eq!(name, "read_file");
		assert_eq!(args, json!({ "path": "/w/a.rs", "start_line": 10, "end_line": 14 }));

		let (name, args) = moon_tool("TodoWrite", &json!({ "todos": [] }));
		assert_eq!((name.as_str(), args), ("TodoWrite", json!({ "todos": [] })));
	}

	#[test]
	fn only_unanswered_user_messages_are_sent() {
		let messages = vec![
			ChatMessage::user("first"),
			ChatMessage::Assistant {
				content: Some("ok".into()),
				thinking_blocks: Vec::new(),
				tool_calls: Vec::new(),
			},
			ChatMessage::user("second"),
			ChatMessage::user("third"),
		];
		let texts: Vec<String> = unanswered_user_messages(&messages)
			.into_iter()
			.map(|(t, _)| t)
			.collect();
		assert_eq!(texts, ["second", "third"]);
	}

	#[test]
	fn images_go_before_the_text() {
		let line = user_line(&(
			"look".into(),
			vec![ImageAttachment {
				data_url: "data:image/png;base64,AAAA".into(),
				mime: "image/png".into(),
			}],
		));
		let content = &line["message"]["content"];
		assert_eq!(content[0]["source"]["data"], "AAAA");
		assert_eq!(content[1], json!({ "type": "text", "text": "look" }));
	}

	/// A Bash request as Claude Code 2.1 sends it.
	fn bash_request() -> Value {
		json!({
			"subtype": "can_use_tool",
			"tool_name": "Bash",
			"input": { "command": "touch made.txt" },
			"permission_suggestions": [
				{ "type": "addRules", "behavior": "allow", "destination": "localSettings",
					"rules": [{ "toolName": "Bash", "ruleContent": "touch made.txt" }] },
				{ "type": "addDirectories", "directories": ["/w"], "destination": "session" },
				{ "type": "setMode", "mode": "acceptEdits", "destination": "session" },
			],
		})
	}

	fn answered(selected: &[&str], free_text: &str) -> Value {
		json!({
			"status": "answered",
			"answers": [{ "question_id": "permission", "selected": selected, "free_text": free_text }],
		})
	}

	#[test]
	fn the_card_says_what_would_run_and_what_a_grant_covers() {
		let card = permission_card(&bash_request());
		let question = &card["questions"][0];
		assert_eq!(question["question"], "Claude wants to run: touch made.txt");
		assert_eq!(
			option_labels(question),
			[
				"Allow once",
				"Allow for this session: Bash(touch made.txt), access to /w",
				"Deny"
			]
		);
	}

	#[test]
	fn only_a_clear_yes_allows() {
		let request = bash_request();
		let behavior = |answer: &Value| permission_response(&request, answer)["behavior"].clone();
		assert_eq!(behavior(&answered(&["once"], "")), "allow");
		assert_eq!(behavior(&answered(&["session"], "")), "allow");
		assert_eq!(behavior(&answered(&["deny"], "")), "deny");
		assert_eq!(behavior(&answered(&[], "use another name")), "deny");
		assert_eq!(behavior(&answered(&["unknown"], "")), "deny");
		assert_eq!(behavior(&json!({ "status": "skipped" })), "deny");
		assert_eq!(behavior(&json!({ "status": "answered", "answers": [] })), "deny");
		let note = permission_response(&request, &answered(&["deny"], "use another name"));
		assert_eq!(note["message"], "The user said no: use another name");
	}

	#[test]
	fn a_grant_stays_in_the_session_and_reaches_the_next_turn() {
		let request = bash_request();
		assert!(permission_response(&request, &answered(&["once"], ""))
			.get("updatedPermissions")
			.is_none());
		let response = permission_response(&request, &answered(&["session"], ""));
		let updates = response["updatedPermissions"].as_array().unwrap();
		assert!(updates.iter().all(|u| u["destination"] == "session"), "{updates:?}");
		assert!(
			updates.iter().all(|u| u["type"] != "setMode"),
			"a rule was enough: {updates:?}"
		);

		let mut grants = Grants::default();
		grants.add(updates);
		assert_eq!(
			grants.args(),
			["--allowedTools", "Bash(touch made.txt)", "--add-dir", "/w"]
		);
		assert!(Grants::default().args().is_empty());
	}

	#[test]
	fn claudes_own_questions_keep_their_answers() {
		let request = json!({
			"subtype": "can_use_tool",
			"tool_name": "AskUserQuestion",
			"input": { "questions": [
				{ "question": "Which?", "multiSelect": false, "options": [{ "label": "Red" }, { "label": "Blue" }] },
			] },
		});
		let card = permission_card(&request);
		assert_eq!(
			card["questions"][0]["options"][1],
			json!({ "id": "1", "label": "Blue" })
		);
		let answer =
			json!({ "status": "answered", "answers": [{ "question_id": "0", "selected": ["1"], "free_text": "" }] });
		let response = permission_response(&request, &answer);
		assert_eq!(response["updatedInput"]["answers"], json!({ "Which?": "Blue" }));
	}

	#[test]
	fn an_earlier_conversation_is_handed_over_once_answered() {
		assert!(earlier_conversation(&[ChatMessage::user("first")]).is_none());
		let messages = [
			ChatMessage::user("name it Bob"),
			ChatMessage::Assistant {
				content: Some("done".into()),
				thinking_blocks: Vec::new(),
				tool_calls: Vec::new(),
			},
			ChatMessage::user("and now?"),
		];
		let history = earlier_conversation(&messages).unwrap();
		assert!(history.contains("User: name it Bob") && history.contains("Assistant: done"));
		assert!(!history.contains("and now?"));
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn a_denied_tool_is_refused_and_the_turn_goes_on() {
		let script = r#"#!/bin/sh
read -r line
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
echo '{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"rm x"}}}'
read -r reply
printf '%s\n' "$reply" >> "$(dirname "$0")/reply.log"
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
cat > /dev/null
"#;
		let (coder, claude_home, _dirs, _) = claude_workspace(script).await;
		let mut events = coder.subscribe();
		coder.send("clean up".into(), Vec::new()).await.unwrap();
		let seen = wait_for(
			&mut events,
			|e| matches!(e, CoderEvent::ToolCall { name, .. } if name == "ask_user"),
		)
		.await;
		let Some(CoderEvent::ToolCall { id, .. }) = seen.last() else {
			panic!("no card: {seen:?}");
		};
		assert!(
			!claude_home.join("reply.log").exists(),
			"nothing is answered before the user"
		);
		let id = id.clone();
		let answer = PromptResponse {
			answers: vec![QuestionAnswer {
				question_id: "run".into(),
				selected: vec!["no".into()],
				free_text: String::new(),
			}],
		};
		// The card is sent just before the question is parked.
		let mut resolved = false;
		for _ in 0..100 {
			resolved = coder.respond_to_prompt(&id, answer.clone()).await;
			if resolved {
				break;
			}
			tokio::time::sleep(Duration::from_millis(20)).await;
		}
		assert!(resolved, "the question was parked");
		wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
		let reply = std::fs::read_to_string(claude_home.join("reply.log")).unwrap();
		assert!(
			reply.contains("\"behavior\":\"deny\"") && reply.contains("\"request_id\":\"r1\""),
			"{reply}"
		);
	}

	/// Answers the one card that is waiting, with one option of its question.
	#[cfg(unix)]
	async fn answer_card(coder: &CoderHandle, id: &str, question: &str, option: &str) {
		let answer = PromptResponse {
			answers: vec![QuestionAnswer {
				question_id: question.into(),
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

	#[cfg(unix)]
	fn is_card(event: &CoderEvent) -> bool {
		matches!(event, CoderEvent::ToolCall { name, .. } if name == "ask_user")
	}

	#[test]
	fn commands_and_file_edits_are_the_gated_tools() {
		let tool = |name: &str| GatedTool::of(&json!({ "tool_name": name }));
		assert_eq!(tool("Bash"), Some(GatedTool::Bash));
		assert_eq!(tool("Write"), Some(GatedTool::Write));
		assert_eq!(tool("Edit"), Some(GatedTool::Edit));
		assert_eq!(tool("MultiEdit"), Some(GatedTool::Edit));
		assert_eq!(tool("NotebookEdit"), Some(GatedTool::NotebookEdit));
		assert_eq!(tool("WebFetch"), None);
		assert_eq!(tool("AskUserQuestion"), None);
		assert_eq!(GatedTool::of(&json!({})), None);
		// The settings ask about each of them, by Claude Code's own names.
		let settings: Value = serde_json::from_str(GATE_SETTINGS).unwrap();
		assert_eq!(
			settings.pointer("/permissions/ask"),
			Some(&json!(["Bash", "Edit", "Write", "NotebookEdit"]))
		);
		assert_eq!(settings.pointer("/permissions/allow"), Some(&json!(["mcp__rook"])));
		// Shell in a skill's text would run on the PC as the skill is read.
		assert_eq!(settings["disableSkillShellExecution"], true);
	}

	#[test]
	fn a_written_path_is_read_from_the_folder_claude_runs_in() {
		let folder = Utf8Path::new("/p");
		let request = |tool: &str, field: &str, path: &str| json!({ "tool_name": tool, "input": { field: path } });
		let written = |tool: GatedTool, request: Value| tool.written_path(&request, folder);
		assert_eq!(
			written(GatedTool::Write, request("Write", "file_path", "src/a.txt")),
			Some("/p/src/a.txt".into())
		);
		assert_eq!(
			written(GatedTool::Edit, request("Edit", "file_path", "/etc/hosts")),
			Some("/etc/hosts".into())
		);
		assert_eq!(
			written(
				GatedTool::NotebookEdit,
				request("NotebookEdit", "notebook_path", "n.ipynb")
			),
			Some("/p/n.ipynb".into())
		);
		// The wrong field, an empty path and a command name no file.
		assert_eq!(written(GatedTool::Write, request("Write", "notebook_path", "a")), None);
		assert_eq!(written(GatedTool::Write, request("Write", "file_path", " ")), None);
		assert_eq!(written(GatedTool::Bash, request("Bash", "file_path", "a")), None);
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn a_command_runs_after_the_owners_yes_on_a_card_only_they_can_answer() {
		let script = r#"#!/bin/sh
read -r line
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
echo '{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls -la"}}}'
read -r reply
printf '%s\n' "$reply" >> "$(dirname "$0")/reply.log"
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
cat > /dev/null
"#;
		let (coder, claude_home, _dirs, _) = claude_workspace(script).await;
		let mut events = coder.subscribe();
		coder.send("list it".into(), Vec::new()).await.unwrap();
		let seen = wait_for(&mut events, is_card).await;
		let Some(CoderEvent::ToolCall { id, args, .. }) = seen.last() else {
			panic!("no card: {seen:?}");
		};
		assert!(host_command::is_host_command_card(id), "{id}");
		let question = args.pointer("/questions/0/question").and_then(Value::as_str).unwrap();
		assert!(
			question.contains("ls -la") && question.starts_with("Run this on your PC"),
			"{question}"
		);
		assert!(
			!claude_home.join("reply.log").exists(),
			"nothing is answered before the owner"
		);
		answer_card(&coder, id, "run", "yes").await;
		wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
		let reply = std::fs::read_to_string(claude_home.join("reply.log")).unwrap();
		assert!(
			reply.contains("\"behavior\":\"allow\"") && reply.contains("ls -la"),
			"{reply}"
		);
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn a_folder_of_the_workspace_goes_to_claude_without_a_card() {
		// Answers each message, as Claude Code does.
		let script = r#"#!/bin/sh
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
while read -r line; do
	printf '%s\n' "$line" >> "$(dirname "$0")/stdin.log"
	echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
done
"#;
		let (coder, claude_home, _dirs, session) = new_claude_workspace(script).await;
		let mut events = coder.subscribe();
		coder
			.send_to(&session.id, "what is here?".into(), Vec::new())
			.await
			.unwrap();
		let seen = wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
		assert!(!seen.iter().any(is_card), "the owner added the folder");

		// One added later is no different, in a chat of its own.
		let later = tempfile::TempDir::new().unwrap();
		let later_path = Utf8PathBuf::from_path_buf(later.path().to_path_buf()).unwrap();
		coder.state.workspaces.add_folder(later_path).await.unwrap();
		let session = coder.new_session().await.unwrap();
		coder
			.send_to(&session.id, "and in this folder?".into(), Vec::new())
			.await
			.unwrap();
		let seen = wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
		assert!(!seen.iter().any(is_card), "nor for this one");
		let sent = std::fs::read_to_string(claude_home.join("stdin.log")).unwrap();
		assert!(
			sent.contains("what is here?") && sent.contains("and in this folder?"),
			"{sent}"
		);
		assert!(coder.cloud_workspaces().is_empty(), "no yes was needed");
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn an_agent_adds_a_folder_only_after_the_owners_yes() {
		// Asks for the folder next to its own, once for each message.
		let script = r#"#!/bin/sh
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
while read -r line; do
	printf '%s\n' "$line" >> "$(dirname "$0")/reply.log"
	case "$line" in
		*'"type":"user"'*) ;;
		*control_response*) echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'; continue ;;
		*) continue ;;
	esac
	echo '{"type":"control_request","request_id":"r1","request":{"subtype":"mcp_message","server_name":"rook","message":{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"add_folder","arguments":{"name":"NAME"}}}}}'
done
"#;
		let sibling = tempfile::Builder::new().prefix("sibling").tempdir().unwrap();
		let name = sibling.path().file_name().unwrap().to_str().unwrap();
		let (coder, claude_home, _dirs, _) = claude_workspace(&script.replace("NAME", name)).await;
		let path = moon_gate::canonical(sibling.path()).unwrap();
		let path = path.to_str().unwrap();
		let mut events = coder.subscribe();
		for (answer, is_added) in [("no", false), ("yes", true)] {
			coder.send("look next door".into(), Vec::new()).await.unwrap();
			let seen = wait_for(&mut events, is_card).await;
			let Some(CoderEvent::ToolCall { id, args, .. }) = seen.last() else {
				panic!("no card: {seen:?}");
			};
			assert!(host_command::is_host_command_card(id), "only the owner can answer it");
			let question = args.pointer("/questions/0/question").and_then(Value::as_str).unwrap();
			assert!(question.contains(path), "{question}");
			assert!(!coder.state.workspaces.is_bound(path), "not before the answer");
			answer_card(&coder, id, "run", answer).await;
			wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
			assert_eq!(coder.state.workspaces.is_bound(path), is_added, "{answer}");
		}
		let replies = std::fs::read_to_string(claude_home.join("reply.log")).unwrap();
		assert!(replies.contains("the user said no"), "{replies}");
	}

	#[tokio::test]
	async fn only_the_users_own_words_are_remembered_and_later_chats_are_told() {
		let (coder, claude_home, _dirs, session) = claude_workspace(FAKE_CLAUDE).await;
		let mut events = coder.subscribe();
		let is_done = |e: &CoderEvent| matches!(e, CoderEvent::TurnComplete);
		let words = "remember that I use pnpm";
		coder.send_to(&session.id, words.into(), Vec::new()).await.unwrap();
		wait_for(&mut events, is_done).await;
		assert!(coder.notes().is_empty(), "a message the app sent");

		coder
			.send_to_as_user(&session.id, words.into(), Vec::new())
			.await
			.unwrap();
		let seen = wait_for(&mut events, is_done).await;
		let is_told =
			|e: &CoderEvent| matches!(e, CoderEvent::Remembered { saved: Some(text), .. } if text == "I use pnpm");
		assert!(seen.iter().any(is_told), "{seen:?}");
		let project = coder.active_folder().await;
		assert_eq!(coder.notes()[0].project, project);

		coder
			.send("remember: tabs, not spaces".into(), Vec::new())
			.await
			.unwrap();
		wait_for(&mut events, is_done).await;
		let args = std::fs::read_to_string(claude_home.join("args.log")).unwrap();
		let last = args.lines().last().unwrap();
		assert!(last.contains(r#"["tabs, not spaces","I use pnpm"]"#), "{last}");
		assert!(!args.lines().next().unwrap().contains("asked to have remembered"));
	}

	#[tokio::test]
	async fn claudes_commands_run_in_the_sandbox_unless_it_asks_for_the_pc() {
		let (coder, _home, dirs, _) = claude_workspace("#!/bin/sh\n").await;
		let state = &coder.state;
		state.tools.sandbox.set_up(&dirs[1].path().join("sandbox"));
		let folder = state.workspaces.folders().await[0].clone();
		let (rt, _) = {
			let id = coder.new_session().await.unwrap().id;
			state.runtime_for_session(&id).await.unwrap()
		};
		let command = "echo \"it's $(pwd)\"";
		let line = sandbox_line(state, &rt, &folder, &json!({}), command).await.unwrap();
		let output = std::process::Command::new("sh").args(["-c", &line]).output().unwrap();
		let said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
		assert_eq!(said, format!("it's {}", folder.folder.path));

		let on_the_pc = json!({ "dangerouslyDisableSandbox": true });
		assert_eq!(sandbox_line(state, &rt, &folder, &on_the_pc, command).await, None);
		rt.force_host_bash.store(true, std::sync::atomic::Ordering::Relaxed);
		assert_eq!(sandbox_line(state, &rt, &folder, &json!({}), command).await, None);
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn writes_are_judged_by_the_gate_without_a_card_where_it_needs_none() {
		// In the project: allowed. A login file's folder, and no file at all: refused.
		let script = r#"#!/bin/sh
read -r line
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
echo '{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"src/a.txt","content":"a"}}}'
read -r reply
printf '%s\n' "$reply" >> "$(dirname "$0")/reply.log"
echo '{"type":"control_request","request_id":"r2","request":{"subtype":"can_use_tool","tool_name":"Edit","input":{"file_path":"/etc/hosts","old_string":"a","new_string":"b"}}}'
read -r reply
printf '%s\n' "$reply" >> "$(dirname "$0")/reply.log"
echo '{"type":"control_request","request_id":"r3","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"content":"a"}}}'
read -r reply
printf '%s\n' "$reply" >> "$(dirname "$0")/reply.log"
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
cat > /dev/null
"#;
		let (coder, claude_home, _dirs, _) = claude_workspace(script).await;
		let mut events = coder.subscribe();
		coder.send("write".into(), Vec::new()).await.unwrap();
		let seen = wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
		assert!(!seen.iter().any(is_card), "no card was needed: {seen:?}");
		let reply = std::fs::read_to_string(claude_home.join("reply.log")).unwrap();
		let replies: Vec<&str> = reply.lines().collect();
		assert_eq!(replies.len(), 3, "{reply}");
		assert!(
			replies[0].contains("\"behavior\":\"allow\"") && replies[0].contains("\"r1\""),
			"{reply}"
		);
		assert!(
			replies[1].contains("\"behavior\":\"deny\"") && replies[1].contains("not written"),
			"{reply}"
		);
		assert!(
			replies[2].contains("\"behavior\":\"deny\"") && replies[2].contains("names no file"),
			"{reply}"
		);
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn an_edit_of_an_agent_file_asks_and_a_no_denies_it() {
		let script = r#"#!/bin/sh
read -r line
echo '{"type":"system","subtype":"init","session_id":"s","model":"m","tools":[]}'
echo '{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Edit","input":{"file_path":"AGENTS.md","old_string":"a","new_string":"b"}}}'
read -r reply
printf '%s\n' "$reply" >> "$(dirname "$0")/reply.log"
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
cat > /dev/null
"#;
		let (coder, claude_home, _dirs, _) = claude_workspace(script).await;
		let mut events = coder.subscribe();
		coder.send("edit it".into(), Vec::new()).await.unwrap();
		let seen = wait_for(&mut events, is_card).await;
		let Some(CoderEvent::ToolCall { id, args, .. }) = seen.last() else {
			panic!("no card: {seen:?}");
		};
		let question = args.pointer("/questions/0/question").and_then(Value::as_str).unwrap();
		assert!(
			question.contains("instructions or settings") && question.contains("AGENTS.md"),
			"{question}"
		);
		answer_card(&coder, id, "run", "no").await;
		wait_for(&mut events, |e| matches!(e, CoderEvent::TurnComplete)).await;
		let reply = std::fs::read_to_string(claude_home.join("reply.log")).unwrap();
		assert!(
			reply.contains("\"behavior\":\"deny\"") && reply.contains("did not say yes"),
			"{reply}"
		);
	}
}
