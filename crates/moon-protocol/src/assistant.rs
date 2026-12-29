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
	/// Answer a card with options and text from the card itself.
	Decide {
		workspace: String,
		session: String,
		call_id: String,
		answers: Vec<CanopyAnswer>,
	},
}

/// What a card asks about. Fixed by whoever raised the card, never by the
/// text on it, so Canopy only types free text into a real question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum CanopyKind {
	Command,
	Write,
	AgentFile,
	Cloud,
	Folder,
	Look,
	ClaudePermission,
	Question,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CanopyOption {
	pub id: String,
	pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CanopyQuestion {
	pub id: String,
	pub question: String,
	pub options: Vec<CanopyOption>,
	pub allow_multiple: bool,
}

/// The IDE's own answer shape: option ids picked, and typed text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CanopyAnswer {
	pub question_id: String,
	pub selected: Vec<String>,
	pub free_text: String,
}

#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CanopyCard {
	pub workspace: String,
	pub workspace_name: String,
	pub session: String,
	pub title: String,
	pub call_id: String,
	pub kind: CanopyKind,
	pub questions: Vec<CanopyQuestion>,
	#[ts(type = "number")]
	pub started_at_ms: i64,
}
