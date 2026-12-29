//! Skills for every agent, as the settings show them (ADR 0151).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A skill every agent has.
#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct Skill {
	pub name: String,
	/// What it is for, in its author's words.
	pub description: String,
	/// The repository the user added it from.
	pub source: Option<String>,
	/// Agents have it. The user can turn each one off.
	pub is_on: bool,
	/// It comes with the app (ADR 0161).
	pub is_shipped: bool,
}

/// A skill found in a repository, for the user to add or not.
#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[ts(export)]
pub struct OfferedSkill {
	/// Its folder in the repository, which names it when adding.
	pub path: String,
	pub name: String,
	pub description: String,
	/// How many files it has besides its text, which can be programs.
	pub other_files: u32,
	/// There is one of this name already, which adding replaces.
	pub is_added: bool,
}
