//! Notes the user asked to have remembered, as the settings show them (ADR 0155).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct MemoryNote {
	pub id: String,
	pub text: String,
	/// The project it counts for; `None` for every one.
	pub project: Option<String>,
}
