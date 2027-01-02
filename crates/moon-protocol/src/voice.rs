//! What the desktop shell tells a chat box while it dictates (ADR 0209).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Everything heard so far in one dictation, sent again in full at each change.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct LiveWords {
	/// Final words. A later message only ever adds to them.
	pub settled: String,
	/// The unfinished end, which a later message may change.
	pub tail: String,
}
