//! The instructions every chat starts from, as the settings show them (ADR 0161).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct BaseInstructions {
	pub text: String,
	/// It is the text that comes with the app, not one the user wrote.
	pub is_shipped: bool,
}
