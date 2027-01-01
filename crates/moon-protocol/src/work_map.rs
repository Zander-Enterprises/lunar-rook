//! What the sessions of a project changed, and where they meet (ADR 0196).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::assistant::RookState;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkMap {
	/// Without one, only the files that sessions share are known.
	pub has_graph: bool,
	/// Latest change first.
	pub sessions: Vec<SessionWork>,
	/// Older ones that were left out.
	pub more_sessions: u32,
}

/// Paths are below the folder the session works in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionWork {
	pub session: String,
	pub title: String,
	pub status: RookState,
	pub goal: Option<String>,
	/// Its branch, for one in a worktree.
	pub branch: Option<String>,
	pub changed: Vec<String>,
	/// Files that use those, by the graph.
	pub affects: Vec<String>,
	/// Changed files that the graph doesn't know: new ones, or no code.
	pub not_in_graph: u32,
	pub same_files_as: Vec<SharedFiles>,
	/// Its changed files use what these sessions changed.
	pub uses_changes_of: Vec<SharedFiles>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SharedFiles {
	/// The other session.
	pub session: String,
	pub files: Vec<String>,
}
