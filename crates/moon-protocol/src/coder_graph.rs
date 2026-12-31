//! The code graph of a project, as the Graph tab draws it (ADR 0158).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Files, and which use which.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct ProjectGraph {
	/// The sandbox and Graphify are available for this project.
	pub is_on: bool,
	/// Why the graph is unavailable, if it is.
	pub obstacle: Option<String>,
	/// Paths below the project's folder.
	pub files: Vec<String>,
	pub links: Vec<GraphLink>,
}

/// One thing uses another. Both are places in the list it came with.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[ts(export)]
pub struct GraphLink {
	pub from: u32,
	pub to: u32,
}

/// What is inside one file.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct FileGraph {
	pub symbols: Vec<GraphSymbol>,
	pub links: Vec<GraphLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct GraphSymbol {
	pub name: String,
	/// Counted from 1.
	pub line: u32,
}

/// How often chats used a project's graph, and what came of it. Numbers only:
/// this is also what is stored.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct GraphUsage {
	/// Lookups that found a match.
	pub answered: u32,
	/// Lookups that found none.
	pub empty: u32,
	pub failed: u32,
	/// Answered ones where no match had a `used_by`. Those can be wrong today.
	pub without_used_by: u32,
	/// All answers together, estimated from their length.
	pub answer_tokens: u32,
	/// Files named in an answer that the same chat then opened.
	pub followed: u32,
	/// Searches and file reads by chats, with or without the graph.
	pub searches: u32,
	pub reads: u32,
}

/// How one chat used the graph since Rook started, for its header. All tokens
/// are estimated from length.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct GraphChatUsage {
	pub counts: GraphUsage,
	/// The files that answers named, each once and whole.
	pub named_tokens: u32,
	/// How much of those files the chat read, at most the whole of each.
	pub read_tokens: u32,
}

/// The index of a project is being made, is new, or couldn't be made.
#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct GraphUpdate {
	pub folder: String,
	pub is_done: bool,
	pub error: Option<String>,
}
