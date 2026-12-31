//! The user's own `claude` command, for providers on a Claude plan
//! ([ADR 0135](../../../specs/decisions/0135-claude-plan-through-installed-claude-code.md)).
//!
//! moon-ide never sees the sign-in: it runs the installed, unmodified
//! CLI and asks it whether it is signed in. Whole turns live in
//! `runner/claude_code.rs`; this holds what other callers need too.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use moon_protocol::coder_models::{CoderProviderConfig, ProviderModelSummary};
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::error::CoderError;
use crate::inference::{AssistantResponse, ChatMessage};

/// Model for one-shot calls when the provider names no cheap model.
const ONE_SHOT_MODEL: &str = "haiku";
const ONE_SHOT_TIMEOUT: Duration = Duration::from_secs(90);
const STATUS_TIMEOUT: Duration = Duration::from_secs(15);
/// The panel asks for the status often; signing in should still show
/// up soon, so a "no" is kept for less time than a "yes".
const SIGNED_IN_TTL: Duration = Duration::from_secs(60);
const SIGNED_OUT_TTL: Duration = Duration::from_secs(3);

/// Variables that would switch `claude` from the plan to API billing,
/// or make it think it runs inside another Claude Code.
const DROPPED_ENV: [&str; 4] = [
	"ANTHROPIC_API_KEY",
	"ANTHROPIC_AUTH_TOKEN",
	"CLAUDECODE",
	"CLAUDE_CODE_ENTRYPOINT",
];

static STATUS: Mutex<Option<HashMap<String, (Instant, bool)>>> = Mutex::new(None);

/// The names Claude Code resolves to its current versions.
pub(crate) const NEWEST: [&str; 4] = ["fable", "opus", "sonnet", "haiku"];

/// The models to choose from on a Claude plan. First the newest, then single
/// versions, for who wants to stay on one. Claude Code has no list to ask for.
pub(crate) fn models() -> Vec<ProviderModelSummary> {
	[
		("fable", None),
		("opus", None),
		("sonnet", None),
		("haiku", None),
		("claude-fable-5-2", Some("Claude Fable 5.2")),
		("claude-opus-5-6", Some("Claude Opus 5.6")),
		("claude-opus-5-5", Some("Claude Opus 5.5")),
		("claude-opus-5", Some("Claude Opus 5")),
		("claude-sonnet-5-6", Some("Claude Sonnet 5.6")),
		("claude-haiku-5-5", Some("Claude Haiku 5.5")),
	]
	.map(|(id, name)| ProviderModelSummary {
		id: id.to_owned(),
		owned_by: None,
		name: name.map(str::to_owned),
		context_length: None,
		pricing_in_per_million: None,
		pricing_out_per_million: None,
		supports_image_input: Some(true),
		description: None,
		reasoning_levels: None,
		default_reasoning_level: None,
	})
	.to_vec()
}

/// `program` with every pipe open, killed when dropped.
pub(crate) fn command(program: &str) -> Command {
	let mut command = Command::new(program);
	for name in DROPPED_ENV {
		command.env_remove(name);
	}
	// It looks at the project with Git on the PC, outside the sandbox.
	command.envs(moon_core::git::settings());
	// It says when it is at work and when it is done.
	command.env("CLAUDE_CODE_EMIT_SESSION_STATE_EVENTS", "1");
	command
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.kill_on_drop(true);
	command
}

/// Whether `claude` is installed and signed in.
pub(crate) async fn signed_in(program: &str) -> bool {
	if let Some(known) = remembered(program) {
		return known;
	}
	let signed_in = ask_status(program).await;
	if let Ok(mut status) = STATUS.lock() {
		status
			.get_or_insert_with(HashMap::new)
			.insert(program.to_owned(), (Instant::now(), signed_in));
	}
	signed_in
}

/// [`signed_in`], as an error that says what to do about it.
pub(crate) async fn check_signed_in(program: &str) -> Result<(), CoderError> {
	if signed_in(program).await {
		return Ok(());
	}
	Err(CoderError::Internal(
		"Claude Code isn't ready. Install it if needed, run `claude` in a terminal and sign in, then try again.".into(),
	))
}

fn remembered(program: &str) -> Option<bool> {
	let status = STATUS.lock().ok()?;
	let (at, signed_in) = *status.as_ref()?.get(program)?;
	let ttl = if signed_in { SIGNED_IN_TTL } else { SIGNED_OUT_TTL };
	(at.elapsed() < ttl).then_some(signed_in)
}

async fn ask_status(program: &str) -> bool {
	let mut command = command(program);
	command.args(["auth", "status"]).stdin(Stdio::null());
	let Ok(Ok(output)) = tokio::time::timeout(STATUS_TIMEOUT, command.output()).await else {
		return false;
	};
	serde_json::from_slice::<Value>(&output.stdout)
		.ok()
		.and_then(|status| status.get("loggedIn").and_then(Value::as_bool))
		.unwrap_or(false)
}

/// One tool-less answer, for moon-ide's own small calls (commit
/// messages, titles). `--restricted` skips the user's settings, hooks
/// and plugins, which have no part in these.
pub(crate) async fn one_shot(
	provider: &CoderProviderConfig,
	messages: &[ChatMessage],
	cancel: &CancellationToken,
) -> Result<AssistantResponse, CoderError> {
	let (system, prompt) = flatten(messages);
	let model = match provider.cheap_model.trim() {
		"" => ONE_SHOT_MODEL,
		model => model,
	};
	let mut command = command(&provider.base_url);
	command
		.args(["-p", "--restricted", "--strict-mcp-config", "--no-session-persistence"])
		.args(["--output-format", "json", "--tools", "", "--model", model])
		.args(["--system-prompt", &system])
		.current_dir(std::env::temp_dir());
	let failed = |err: std::io::Error| CoderError::Internal(format!("could not run Claude Code: {err}"));
	let mut child = command.spawn().map_err(failed)?;
	if let Some(mut stdin) = child.stdin.take() {
		stdin.write_all(prompt.as_bytes()).await.map_err(failed)?;
	}
	let output = tokio::select! {
		output = tokio::time::timeout(ONE_SHOT_TIMEOUT, child.wait_with_output()) => output
			.map_err(|_| CoderError::Internal("Claude Code took too long to answer".into()))?
			.map_err(failed)?,
		() = cancel.cancelled() => return Err(CoderError::Aborted),
	};
	let answer: Value = serde_json::from_slice(&output.stdout).map_err(|_| {
		CoderError::Internal(format!(
			"Claude Code gave no answer: {}",
			String::from_utf8_lossy(&output.stderr).trim()
		))
	})?;
	let text = answer
		.get("result")
		.and_then(Value::as_str)
		.unwrap_or_default()
		.to_owned();
	if answer.get("is_error").and_then(Value::as_bool).unwrap_or(false) {
		return Err(CoderError::Internal(format!("Claude Code: {text}")));
	}
	Ok(AssistantResponse {
		content: Some(text),
		thinking: None,
		thinking_blocks: Vec::new(),
		tool_calls: Vec::new(),
		usage: None,
		stop_reason: None,
	})
}

/// The system text, and the rest as one prompt.
fn flatten(messages: &[ChatMessage]) -> (String, String) {
	let mut system = Vec::new();
	let mut prompt = Vec::new();
	for message in messages {
		match message {
			ChatMessage::System { content } => system.push(content.as_str()),
			ChatMessage::User { content, .. } => prompt.push(content.as_str()),
			ChatMessage::Assistant {
				content: Some(content), ..
			} => prompt.push(content.as_str()),
			ChatMessage::Assistant { content: None, .. } | ChatMessage::Tool { .. } => {}
		}
	}
	(system.join("\n\n"), prompt.join("\n\n"))
}

#[cfg(all(test, unix))]
mod tests {
	use super::*;
	use std::os::unix::fs::PermissionsExt;

	fn script(dir: &tempfile::TempDir, body: &str) -> String {
		let path = dir.path().join("claude");
		std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
		std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
		path.to_str().unwrap().to_owned()
	}

	#[tokio::test]
	async fn only_a_signed_in_claude_is_ready() {
		let dir = tempfile::TempDir::new().unwrap();
		assert!(signed_in(&script(&dir, r#"echo '{"loggedIn": true}'"#)).await);
		let out = tempfile::TempDir::new().unwrap();
		assert!(!signed_in(&script(&out, r#"echo '{"loggedIn": false}'; exit 1"#)).await);
		assert!(!signed_in("/nowhere/claude").await);
	}

	#[tokio::test]
	async fn a_one_shot_gets_no_tools_and_returns_the_text() {
		let dir = tempfile::TempDir::new().unwrap();
		let args = dir.path().join("args");
		let stdin = dir.path().join("stdin");
		let program = script(
			&dir,
			&format!(
				"printf '%s|' \"$@\" > {}\ncat > {}\necho '{{\"is_error\":false,\"result\":\"Fix it\"}}'",
				args.display(),
				stdin.display()
			),
		);
		let provider = CoderProviderConfig {
			id: "c".into(),
			label: "Claude".into(),
			kind: moon_protocol::coder_models::ProviderKind::ClaudeCode,
			base_url: program,
			standard_model: "opus".into(),
			cheap_model: String::new(),
			payload_cap_mb: None,
			subagent_model: None,
			has_api_key: false,
		};
		let messages = [
			ChatMessage::System {
				content: "Be brief".into(),
			},
			ChatMessage::user("the diff"),
		];
		let answer = one_shot(&provider, &messages, &CancellationToken::new()).await.unwrap();
		assert_eq!(answer.content.as_deref(), Some("Fix it"));
		assert_eq!(std::fs::read_to_string(stdin).unwrap(), "the diff");
		let args = std::fs::read_to_string(args).unwrap();
		assert!(args.contains("--tools||"), "{args}");
		assert!(args.contains("--model|haiku|"), "{args}");
		assert!(args.contains("--system-prompt|Be brief|"), "{args}");
	}
}
