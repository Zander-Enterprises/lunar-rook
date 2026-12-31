//! Permission cards a chat's workers wait on, as the phone reads them (ADR 0163).

use serde::{Deserialize, Serialize};

/// One open card. `folder`, `session_id` and `call_id` name the card an answer is for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerPermission {
	/// The folder the worker's session is filed under.
	pub folder: String,
	pub session_id: String,
	/// The worker's session title.
	pub title: String,
	pub call_id: String,
	/// The card's `ask_user` arguments.
	pub args: serde_json::Value,
	pub started_at_ms: i64,
}
