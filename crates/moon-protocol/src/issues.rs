//! The issues of the workspace's repositories, for the Issues board.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::inbox::IssueLabel;

/// One read of every repository. They are read separately, so some can fail
/// while the others have their issues here.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueList {
	pub repos: Vec<IssueRepo>,
	/// In board order: within a column, the first is the most important.
	pub issues: Vec<IssueRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueRepo {
	/// `owner/name`.
	pub repo: String,
	pub folder_path: String,
	/// Why this repository's issues are missing.
	pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueRow {
	/// `owner/name`, one of [`IssueList::repos`].
	pub repo: String,
	pub number: u32,
	pub title: String,
	pub url: String,
	pub column: IssueColumn,
	/// The chat that works on it.
	pub chat: Option<IssueChat>,
	pub labels: Vec<IssueLabel>,
	pub milestone: Option<String>,
	pub assignees: Vec<String>,
	pub comment_count: u32,
	/// RFC 3339.
	pub updated_at: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum IssueColumn {
	/// Open, and not picked yet.
	Backlog,
	/// Picked by the owner. Only these are started.
	Todo,
	Working,
	/// A question, a permission or a finished pull request waits.
	NeedsYou,
	/// Closed.
	Done,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueChat {
	pub title: String,
	/// What it does, or what it waits for.
	pub note: Option<String>,
}
