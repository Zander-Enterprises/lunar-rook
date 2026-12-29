//! Desktop and SSH use the same restricted set of session operations.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RookAction {
	List,
	Inspect {
		workspace: String,
		id: String,
	},
	Send {
		workspace: String,
		id: String,
		text: String,
	},
	Stop {
		workspace: String,
		id: String,
	},
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RookSession {
	pub id: String,
	pub title: String,
	pub project: String,
	pub preview: Option<String>,
	pub running: bool,
	pub failed: bool,
	pub interrupted: bool,
	pub archived: bool,
	#[ts(type = "number")]
	pub updated_at_ms: i64,
}

#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RookWorkspace {
	pub id: String,
	pub name: String,
	pub error: Option<String>,
	pub sessions: Vec<RookSession>,
}

/// Only the local Canopy socket accepts these. Keep them out of RookAction,
/// which is also forwarded to SSH hosts.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CanopyRequest {
	List,
	Decide {
		workspace: String,
		session: String,
		call_id: String,
		allow: bool,
	},
}

#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CanopyCard {
	pub workspace: String,
	pub workspace_name: String,
	pub session: String,
	pub title: String,
	pub call_id: String,
	pub action: String,
	#[ts(type = "number")]
	pub started_at_ms: i64,
}
