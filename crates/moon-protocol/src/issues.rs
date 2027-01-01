//! The issues of the workspace's repositories, for the Issues board (ADR 0193).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::assistant::RookState;
use crate::inbox::{ConversationComment, IssueLabel};

/// The board as it is now. Repositories are read separately, so some can fail
/// while the others have their issues here.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueList {
	pub repos: Vec<IssueRepo>,
	/// In board order within each column.
	pub issues: Vec<IssueRow>,
	pub starts: IssueStarts,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueRepo {
	/// Server and repository, since two servers can have the same name.
	pub id: String,
	/// `owner/name`.
	pub name: String,
	pub folder_path: String,
	/// Why this repository could not be read. Its issues may be out of date.
	pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueRow {
	/// [`IssueRepo::id`].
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
	/// The open issues it depends on, as the card names them.
	pub waits_for: Vec<String>,
}

impl IssueRow {
	/// Names the issue on the board.
	pub fn key(&self) -> String {
		issue_key(&self.repo, self.number)
	}
}

pub fn issue_key(repo: &str, number: u32) -> String {
	format!("{repo}#{number}")
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS, PartialEq, Eq, Hash)]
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
	pub session: String,
	/// The project the chat is filed under.
	pub folder_path: String,
	pub title: String,
	pub state: RookState,
	/// What it does, or what it waits for.
	pub note: String,
}

/// Whether and how Rook starts the issues of Todo by itself.
#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueStarts {
	pub is_on: bool,
	/// Most that are worked on at once.
	pub limit: u8,
	/// Why nothing new starts although there is room.
	pub rests: Option<String>,
}

impl Default for IssueStarts {
	fn default() -> Self {
		Self {
			is_on: false,
			limit: 2,
			rests: None,
		}
	}
}

/// Where in Todo a card goes. A card is named by [`issue_key`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IssueSpot {
	Before {
		key: String,
	},
	After {
		key: String,
	},
	First,
	#[default]
	Last,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueMoveRequest {
	pub repo: String,
	pub number: u32,
	pub column: IssueColumn,
	#[serde(default)]
	pub spot: IssueSpot,
	/// The owner agreed to new labels in this repository.
	pub create_labels: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueStartRequest {
	pub repo: String,
	pub number: u32,
	/// As in [`IssueMoveRequest`].
	pub create_labels: bool,
}

/// What became of a move or a start.
#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IssueMove {
	/// The board afterwards.
	Moved { list: Box<IssueList> },
	/// Nothing was changed: the repository lacks these labels.
	NeedsLabels { labels: Vec<String> },
}

/// An issue opened beside the board.
#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueText {
	pub repo: String,
	pub number: u32,
	pub words: IssueWords,
	pub url: String,
	pub open: bool,
	pub author: Option<String>,
	/// RFC 3339.
	pub created_at: String,
	/// Without the one that says its column.
	pub labels: Vec<IssueLabel>,
	pub milestone: Option<String>,
	pub assignees: Vec<String>,
	/// Oldest first.
	pub comments: Vec<ConversationComment>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct IssueWords {
	pub title: String,
	/// Markdown.
	pub body: String,
}

/// What an issue of a repository can be given.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct IssueOptions {
	pub labels: Vec<IssueLabel>,
	/// The open ones.
	pub milestones: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueDraft {
	pub repo: String,
	pub words: IssueWords,
	pub labels: Vec<String>,
	pub milestone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IssueEditRequest {
	pub repo: String,
	pub number: u32,
	/// What the owner started from.
	pub was: IssueWords,
	pub now: IssueWords,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IssueEdit {
	Saved,
	/// Nothing was saved: someone else changed it meanwhile, to this.
	Changed {
		theirs: IssueWords,
	},
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct IssueMade {
	pub repo: String,
	pub number: u32,
	/// What went wrong after it was made.
	pub problem: Option<String>,
}

/// Labels and milestone. Only what is named here changes.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct IssueSortRequest {
	pub repo: String,
	pub number: u32,
	pub add_labels: Vec<String>,
	pub remove_labels: Vec<String>,
	/// An empty one takes the milestone away.
	pub milestone: Option<String>,
}
