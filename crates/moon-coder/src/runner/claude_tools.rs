//! Rook's own tools for a chat that runs in Claude Code (ADR 0149): starting
//! sessions beside it, with any of the user's models, and managing them.
//!
//! Claude Code calls them as an MCP server that lives in this process: its
//! messages arrive as control requests on the turn's own pipe, so there is
//! no port and no program to start.

use std::path::Path;
use std::sync::Arc;

use camino::Utf8Path;
use moon_core::WorkspaceFolderEntry;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{
	dispatch_worker_tool, goals, new_message_id, review, review_card, CoderHandle, CoderState, FolderEventSink,
	SessionRuntime,
};
use crate::coordinator::{worker_tool_definitions, WORKERS_PROMPT_SECTION};
use crate::error::CoderError;
use crate::graph::Chat;
use crate::tools::HostAsker;

/// The server's name; Claude sees its tools as `mcp__rook__<name>`.
const SERVER: &str = "rook";
const TOOL_PREFIX: &str = "mcp__rook__";

/// What Claude always has in view. It finds the others when it needs them,
/// so that a chat that never starts a session doesn't pay for all of them.
const IN_VIEW: [&str; 7] = [
	review_card::TOOL,
	"code_graph",
	crate::goal::TOOL,
	"spawn_worker",
	"list_workers",
	"observe_worker",
	"steer_worker",
];

/// Arguments that give `claude` the tools.
pub(super) fn args() -> [String; 2] {
	let config = json!({ "mcpServers": { SERVER: { "type": "sdk", "name": SERVER, "alwaysLoad": true } } });
	["--mcp-config".to_owned(), config.to_string()]
}

/// A review card waits for the owner as long as it takes. Claude Code gives a
/// call up after about 28 hours; this is the most its timer holds, 24 days.
const WAITS_MS: u64 = 2_147_000_000;

/// The same for a reviewer.
pub(super) fn reviewer_args() -> [String; 2] {
	let server = json!({ "type": "sdk", "name": SERVER, "alwaysLoad": true, "timeout": WAITS_MS });
	let config = json!({ "mcpServers": { SERVER: server } });
	["--mcp-config".to_owned(), config.to_string()]
}

/// What Claude is told about them.
pub(super) fn prompt() -> String {
	format!(
		"You are running inside Rook IDE, a desktop app the user is looking at. Its tools for sessions are named `{TOOL_PREFIX}<name>` here, so `spawn_worker` below is `{TOOL_PREFIX}spawn_worker`; `task` is your own tool for sub-agents. A worker is a full session in the app, shown under this one.\n\n{WORKERS_PROMPT_SECTION}"
	)
}

/// The rule to ask the graph first, with the name Claude sees.
pub(super) async fn graph_rule_for(path: &Utf8Path) -> String {
	let own_name = format!("`{TOOL_PREFIX}code_graph`");
	super::graph_rule_for(path).await.replace("`code_graph`", &own_name)
}

/// One level, as for every chat: a worker starts none of its own, nor does a
/// reviewer.
pub(super) async fn manages_workers(state: &Arc<CoderState>, session_id: &str) -> bool {
	let coder = CoderHandle { state: state.clone() };
	coder.attached_coordinator_of(session_id).await.is_none() && !review::is_reviewer(state, session_id).await
}

/// The tool's name in this app, when `name` is one of these.
pub(super) fn own_name(name: &str) -> Option<&str> {
	name.strip_prefix(TOOL_PREFIX)
}

/// Answers one message of Claude Code's to the server. `None` when it is
/// for another server. `folder` is the one the turn runs in.
pub(super) async fn answer(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	folder: &Arc<WorkspaceFolderEntry>,
	asker: &HostAsker,
	cancel: &CancellationToken,
	request: &Value,
) -> Option<Value> {
	if request.get("server_name").and_then(Value::as_str) != Some(SERVER) {
		return None;
	}
	let message = request.get("message")?;
	let id = message.get("id").cloned().unwrap_or(json!(0));
	let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
	let result = match method {
		"tools/list" => {
			let mut tools = match manages_workers(state, &sink.session_id).await {
				true => worker_tool_definitions(&state.models.read().await.offered()),
				// A reviewer ends with its verdict instead.
				false if review::is_reviewer(state, &sink.session_id).await => vec![review_card::definition()],
				false => Vec::new(),
			};
			tools.extend(super::graph_definition_for(Utf8Path::new(&folder.folder.path)).await);
			// Always there: `claude` may outlive the turn, and a goal can come
			// at any time.
			tools.push(crate::goal::tool_definition());
			json!({ "tools": tools.iter().map(listed).collect::<Vec<_>>() })
		}
		"tools/call" => {
			let params = message.get("params").unwrap_or(&Value::Null);
			call(state, rt, sink, folder, asker, cancel, params).await
		}
		method => match common_result(method, message) {
			Some(result) => result,
			None => return Some(not_supported(&id, method)),
		},
	};
	Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// What every MCP server of ours answers the same way: the handshake, a ping
/// and notifications. `None` for a method that is not one of those.
pub(super) fn common_result(method: &str, message: &Value) -> Option<Value> {
	match method {
		"initialize" => Some(json!({
			"protocolVersion": message.pointer("/params/protocolVersion").cloned().unwrap_or(json!("2025-06-18")),
			"capabilities": { "tools": {} },
			"serverInfo": { "name": SERVER, "version": env!("CARGO_PKG_VERSION") },
		})),
		"ping" => Some(json!({})),
		// Notifications want no answer, but the request they came in does.
		method if method.starts_with("notifications/") => Some(json!({})),
		_ => None,
	}
}

pub(super) fn not_supported(id: &Value, method: &str) -> Value {
	let error = json!({ "code": -32601, "message": format!("`{method}` is not supported") });
	json!({ "jsonrpc": "2.0", "id": id, "error": error })
}

pub(super) fn listed(tool: &crate::inference::ToolDefinition) -> Value {
	json!({
		"name": tool.function.name,
		"description": tool.function.description,
		"inputSchema": tool.function.parameters,
		"_meta": { "anthropic/alwaysLoad": IN_VIEW.contains(&tool.function.name.as_str()) },
	})
}

async fn call(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	sink: &FolderEventSink,
	folder: &Arc<WorkspaceFolderEntry>,
	asker: &HostAsker,
	cancel: &CancellationToken,
	params: &Value,
) -> Value {
	let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
	let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
	// Ties the session's card to the call the user sees in the chat.
	let call_id = params
		.pointer("/_meta/claudecode~1toolUseId")
		.and_then(Value::as_str)
		.map_or_else(new_message_id, str::to_owned);
	let answer = match name {
		"code_graph" => {
			let chat = sink.chat(folder, rt.graph_files());
			Some(code_graph(state, rt, folder, &chat, &args).await)
		}
		crate::goal::TOOL => Some(goals::report(state, rt, sink, &args).await),
		review_card::TOOL => Some(review_card::finish(state, rt, sink, cancel, &call_id, &args).await),
		_ if manages_workers(state, &sink.session_id).await => {
			dispatch_worker_tool(state, sink, name, &call_id, &args, asker, cancel).await
		}
		_ => None,
	};
	tool_result(answer, name)
}

/// What an MCP server returns for a call that ended as `answer`.
pub(super) fn tool_result(answer: Option<Result<Value, CoderError>>, name: &str) -> Value {
	let (text, is_error) = match answer {
		Some(Ok(value)) => (value.to_string(), false),
		Some(Err(err)) => (err.to_string(), true),
		None => (format!("there is no tool `{name}`"), true),
	};
	json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

async fn code_graph(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	folder: &Arc<WorkspaceFolderEntry>,
	chat: &Chat,
	args: &Value,
) -> Result<Value, CoderError> {
	if let Err(err) = check_worktree(state, rt, folder).await {
		state.tools.graphs.count_lookup(chat, None);
		return Err(err);
	}
	state.tools.code_graph(args, folder, Some(chat)).await
}

/// Refuse to answer from another checkout when the chat's worktree is gone:
/// the turn then runs in the project's folder, or in a removed one.
async fn check_worktree(
	state: &Arc<CoderState>,
	rt: &Arc<SessionRuntime>,
	folder: &WorkspaceFolderEntry,
) -> Result<(), CoderError> {
	let Some(worktree) = rt.session.lock().await.header.worktree_root.clone() else {
		return Ok(());
	};
	let is_there =
		folder.folder.path == worktree && state.workspaces.is_bound(&worktree) && Path::new(&worktree).is_dir();
	if is_there {
		return Ok(());
	}
	Err(CoderError::tool_failed(
		"code_graph",
		format!("this chat's worktree `{worktree}` is unavailable or was removed"),
	))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn claude_is_given_the_server_and_told_its_names() {
		let [flag, config] = args();
		assert_eq!(flag, "--mcp-config");
		let config: Value = serde_json::from_str(&config).unwrap();
		assert_eq!(config.pointer("/mcpServers/rook/type"), Some(&json!("sdk")));
		assert!(prompt().contains("mcp__rook__spawn_worker") && prompt().contains("`model`"));
		// Claude sees it from the first message, without a search for tools.
		let graph = listed(&crate::tools::code_graph_definition());
		assert_eq!(graph["_meta"]["anthropic/alwaysLoad"], true);
		assert_eq!(own_name("mcp__rook__spawn_worker"), Some("spawn_worker"));
		assert_eq!(own_name("mcp__other__spawn_worker"), None);
		for name in IN_VIEW
			.into_iter()
			.filter(|name| !["code_graph", crate::goal::TOOL, review_card::TOOL].contains(name))
		{
			assert!(crate::coordinator::is_worker_tool(name), "{name}");
		}
	}
}
