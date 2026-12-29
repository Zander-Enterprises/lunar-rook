//! MCP (Model Context Protocol) server configuration for the coder.
//!
//! The coder exposes MCP servers through a meta-tool surface
//! (`mcp_list_tools` / `mcp_call`) rather than advertising every
//! server tool directly — see `specs/coder.md` § "MCP servers" and
//! ADR 0033. A small curated preset list lives in
//! `moon-coder::mcp`; user-defined servers and the per-workspace
//! enable set persist here, on
//! [`crate::session::WorkspaceSession::coder_mcp`].

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

pub const GRAPHIFY_PACKAGE: &str = "graphifyy[mcp]==0.9.137";

/// One MCP server definition — either a hardcoded preset
/// (moon-coder's `mcp::preset_servers`) or a user-defined custom
/// entry persisted per workspace.
///
/// Servers spawn via `docker exec` in the workspace shell
/// container — the same sandbox the coder's `bash` runs in — so
/// there is no per-server run-target knob. An early `runs:
/// host|container` field was removed before any server used the
/// host option; `#[serde(default)]` absorbs the key in existing
/// `session.json` files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct McpServerConfig {
	/// Stable id — the preset's well-known name (`playwright`) or
	/// an opaque `mcp-<unix-ms>` for custom entries.
	pub id: String,
	/// Human label for the settings UI.
	pub label: String,
	/// Executable to spawn (stdio transport only).
	pub command: String,
	/// Arguments passed verbatim.
	pub args: Vec<String>,
	/// Extra environment for the server process, applied over the
	/// spawn environment (host env for a host spawn, the
	/// container's `docker exec` env otherwise).
	#[serde(skip_serializing_if = "BTreeMap::is_empty")]
	pub env: BTreeMap<String, String>,
	/// 1-2 sentences surfaced to the model in the meta-tool
	/// descriptions so it knows when the server is worth a
	/// `mcp_list_tools` round-trip.
	pub description: String,
}

/// Per-workspace MCP state, persisted on
/// [`crate::session::WorkspaceSession`]. Per-workspace by design:
/// enabling playwright is a statement about one project's testing
/// needs, not a global preference, and custom servers are usually
/// project-specific.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct CoderMcpWorkspaceConfig {
	/// Other servers explicitly enabled in this workspace.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub enabled: Vec<String>,
	/// User-defined servers for this workspace.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub custom: Vec<McpServerConfig>,
	// Graphify is on unless the workspace explicitly opts out.
	pub graphify_disabled: bool,
}

impl CoderMcpWorkspaceConfig {
	pub fn is_enabled(&self, id: &str) -> bool {
		if id == "graphify" {
			return !self.graphify_disabled;
		}
		self.enabled.iter().any(|entry| entry == id)
	}

	pub fn set_enabled(&mut self, id: &str, enabled: bool) {
		self.enabled.retain(|entry| entry != id);
		if id == "graphify" {
			self.graphify_disabled = !enabled;
		} else if enabled {
			self.enabled.push(id.to_owned());
		}
	}

	pub fn is_empty(&self) -> bool {
		!self.graphify_disabled && self.enabled.is_empty() && self.custom.is_empty()
	}
}

/// One row of the settings UI's server list: a preset or custom
/// server plus its enabled state for the current workspace.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct McpServerStatus {
	#[serde(flatten)]
	#[ts(flatten)]
	pub config: McpServerConfig,
	/// `true` for hardcoded presets (not removable).
	pub preset: bool,
	/// Enabled for the current workspace.
	pub enabled: bool,
}

#[cfg(test)]
mod tests {
	use crate::session::WorkspaceSession;

	#[test]
	fn graphify_defaults_on_and_opt_out_survives_session_save() {
		for input in [r#"{}"#, r#"{"coder_mcp":{"enabled":["playwright"]}}"#] {
			let mut session: WorkspaceSession = serde_json::from_str(input).unwrap();
			assert!(session.coder_mcp.is_enabled("graphify"));
			session.coder_mcp.set_enabled("graphify", false);
			let saved = serde_json::to_string(&session).unwrap();
			let loaded: WorkspaceSession = serde_json::from_str(&saved).unwrap();
			assert!(!loaded.coder_mcp.is_enabled("graphify"));
			assert_eq!(loaded.coder_mcp.is_enabled("playwright"), input.contains("playwright"));
		}
	}
}
