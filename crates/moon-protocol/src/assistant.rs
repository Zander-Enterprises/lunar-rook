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
	/// One message or tool call of a session, in full but capped. `item` is
	/// `ask`, `answer` or a call id from the digest.
	Detail {
		workspace: String,
		id: String,
		item: String,
	},
	/// A new session in a project of the workspace, started with `text`,
	/// without moving the owner's open chat.
	Start {
		workspace: String,
		project: String,
		text: String,
	},
	/// The workspace's code graph answer for `name` in `project`.
	Graph {
		workspace: String,
		project: String,
		name: String,
	},
	/// What the workspace's sessions changed and where they meet, per project.
	Map {
		workspace: String,
	},
	/// Puts a session away. It can be brought back.
	Archive {
		workspace: String,
		id: String,
	},
	/// Takes a stalled session out of the queue until it is written to again
	/// (ADR 0210). Only the owner does this.
	SetAside {
		workspace: String,
		id: String,
	},
	/// The pull requests the recent sessions are finished with, as their
	/// server knows them now (ADR 0211).
	PullRequests {
		workspace: String,
	},
	/// Takes a session's pull request out of the queue until the session is
	/// written to again. Only the owner does this. `url` is the one they saw:
	/// refused when the session names another now.
	SetPullAside {
		workspace: String,
		id: String,
		url: String,
	},
	/// The workspace's Issues board (ADR 0199).
	Board {
		workspace: String,
		ask: BoardAsk,
	},
}

/// What Canopy asks a board. `repo` is `owner/name`, and may be empty when the
/// board has one repository. Nothing here merges or deletes.
#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BoardAsk {
	Read,
	Issue {
		repo: String,
		number: u32,
	},
	Create {
		repo: String,
		title: String,
		body: String,
		labels: Vec<String>,
	},
	Edit {
		repo: String,
		number: u32,
		/// As `Issue` gave it, to notice a change in between.
		version: String,
		title: Option<String>,
		body: Option<String>,
	},
	Move {
		repo: String,
		number: u32,
		column: crate::issues::IssueColumn,
		/// Its key is `owner/name#number` here.
		spot: crate::issues::IssueSpot,
	},
	Start {
		repo: String,
		number: u32,
	},
	Starts {
		is_on: bool,
		limit: u8,
	},
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RookSession {
	pub id: String,
	pub title: String,
	pub project: String,
	pub digest: Option<RookDigest>,
	pub running: bool,
	pub failed: bool,
	pub interrupted: bool,
	pub archived: bool,
	#[ts(type = "number")]
	pub updated_at_ms: i64,
	/// What the Sessions page shows (ADR 0187). Only in a listing and a digest.
	#[serde(default)]
	pub facts: Option<RookFacts>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum RookState {
	Working,
	WaitingForJob,
	WaitingForOwner,
	Stalled,
	Done,
	/// The turn ended and nothing says the work is met.
	#[default]
	Idle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RookGoal {
	pub text: String,
	/// `active`, `paused`, `blocked`, `stuck` or `done`.
	pub status: String,
	pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum RookEventKind {
	Goal,
	Commit,
	PullRequest,
	Failure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum RookNeedKind {
	Permission,
	Question,
	Blocked,
	Stalled,
}

/// What a chat needs of the owner (ADR 0194).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RookNeed {
	pub kind: RookNeedKind,
	#[ts(type = "number")]
	pub since_ms: i64,
	/// What the agent needs, or why it stands still. Empty for a permission or
	/// a question on purpose: these facts also reach places the card's text
	/// must not go.
	pub why: String,
}

/// One line of the log of what happened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RookEvent {
	#[ts(type = "number")]
	pub at_ms: i64,
	pub kind: RookEventKind,
	pub text: String,
}

/// Worked out by the workspace process from the chat and what runs in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct RookFacts {
	pub id: String,
	pub state: RookState,
	/// Set while the chat needs the owner.
	pub need: Option<RookNeed>,
	/// Stalled, and the owner set it aside, so that it needs nothing.
	pub set_aside: bool,
	pub goal: Option<RookGoal>,
	/// Jobs, sub-agents and workers that will bring the chat back.
	pub waiting_for: Vec<String>,
	#[ts(type = "number | null")]
	pub changed_at_ms: Option<i64>,
	pub change: String,
	/// `sha subject`, newest last.
	pub commits: Vec<String>,
	pub pull_request: Option<String>,
	#[ts(type = "number")]
	pub worked_ms: i64,
	/// Stalls that have ended.
	#[ts(type = "number")]
	pub stalled_ms: i64,
	/// Set while the state is `stalled`.
	#[ts(type = "number | null")]
	pub stalled_since_ms: Option<i64>,
	pub events: Vec<RookEvent>,
}

/// What a session did, small enough to read at a glance. Never a transcript:
/// the caps are in ADR 0170.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct RookDigest {
	/// The last thing the owner asked, cut short.
	pub ask: String,
	/// The last answer, cut short.
	pub answer: String,
	/// Tool calls, newest last, the same call on the same target counted once.
	pub calls: Vec<RookCall>,
	/// Calls older than those in `calls`.
	pub earlier_calls: u32,
	pub files_changed: Vec<String>,
	pub files_changed_more: u32,
	/// `approval` or `question` while one waits for the owner. Only the owner
	/// answers it; nothing here can.
	pub waiting: Option<String>,
	pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct RookCall {
	/// The last call of this kind on this target, to ask for in full.
	pub id: String,
	pub name: String,
	/// A path, or the start of a command. Never the content.
	pub target: String,
	pub count: u32,
	pub failed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RookWorkspace {
	pub id: String,
	pub name: String,
	pub error: Option<String>,
	/// It runs but did not answer, so what waits there is not known. A closed
	/// workspace only has an `error`.
	#[serde(default)]
	pub unanswered: bool,
	pub sessions: Vec<RookSession>,
	/// The text answer of `Detail`, `Graph` and `Map`, capped.
	#[serde(default)]
	pub text: Option<String>,
	/// The names of the workspace's projects, for `List`.
	#[serde(default)]
	pub projects: Vec<String>,
	/// The answer of `PullRequests`: those open, and those that could not be
	/// asked about.
	#[serde(default)]
	pub pull_requests: Vec<RookPullRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RookPullRequest {
	/// The session that is finished with it.
	pub session: String,
	/// Built from the project's own remote.
	pub url: String,
	/// Empty while the server was never reached.
	pub title: String,
	/// When it was opened, else when the session was last written.
	#[ts(type = "number")]
	pub since_ms: i64,
	/// Why the server could not be asked.
	pub problem: Option<String>,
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

/// Every open card of this PC.
#[derive(Debug, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CanopyCards {
	pub cards: Vec<CanopyCard>,
	/// Names of workspaces that run but did not answer. Their cards are missing.
	pub unanswered: Vec<String>,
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
	/// Set on a review's Merge card, from the workspace's own record of the review.
	#[serde(default)]
	pub pull_request: Option<String>,
}
