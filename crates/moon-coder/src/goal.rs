//! What a chat works towards until it is met, and when Rook stops asking for
//! it ([ADR 0178](../../../specs/decisions/0178-goals.md)).

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::inference::ToolDefinition;

/// The tool with which an agent ends its goal.
pub const TOOL: &str = "report_goal";

/// Turns in a row that change nothing before Rook gives up on a goal.
pub const MAX_EMPTY_TURNS: u8 = 3;

/// Times an agent is sent back to work before the user has to look, whatever
/// it changed: others may change files in the same checkout.
pub const MAX_NUDGES: u16 = 50;

/// Times in a row an agent is asked about work that runs for long.
pub const MAX_ASKS: u8 = 8;

const COMMAND: &str = "/goal";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
	/// The agent is sent back to work whenever it ends a turn.
	Active,
	/// The user stopped the agent.
	Paused,
	/// The agent says that only the user can help.
	Blocked,
	/// Rook gave up: a turn failed, or several changed nothing.
	Stuck,
	Done,
}

/// A chat's goal. The chat's file gets the whole of it at each change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
	pub text: String,
	pub status: GoalStatus,
	/// What shows that it is met, or why it isn't being worked on.
	#[serde(default)]
	pub note: String,
	#[serde(default)]
	pub empty_turns: u8,
	/// Times it was sent back to work since the user last wrote.
	#[serde(default)]
	pub nudges: u16,
	/// Times in a row it was asked about what it waits for.
	#[serde(default)]
	pub asks: u8,
	/// Jobs that never end, by the agent's word. They are not waited for.
	#[serde(default)]
	pub servers: Vec<String>,
	/// The state of the work when the last turn ended.
	#[serde(default)]
	pub seen: String,
}

impl Goal {
	pub fn new(text: &str) -> Goal {
		Goal {
			text: text.to_owned(),
			status: GoalStatus::Active,
			note: String::new(),
			empty_turns: 0,
			nudges: 0,
			asks: 0,
			servers: Vec::new(),
			seen: String::new(),
		}
	}

	pub fn is_active(&self) -> bool {
		self.status == GoalStatus::Active
	}

	/// Ends work on it for now, or for good.
	pub fn rest(&mut self, status: GoalStatus, note: impl Into<String>) {
		self.status = status;
		self.note = note.into();
	}

	/// Goes on with a goal that rested. One that is met stays so. True when
	/// that changed anything.
	pub fn resume(&mut self) -> bool {
		if matches!(self.status, GoalStatus::Active | GoalStatus::Done) {
			return false;
		}
		self.rest(GoalStatus::Active, "");
		(self.empty_turns, self.nudges, self.asks) = (0, 0, 0);
		true
	}

	/// Counts a turn that ended with the goal unmet, where `work` describes the
	/// state of the work. True when the agent is to go on.
	pub fn ended_a_turn(&mut self, work: String) -> bool {
		if work == self.seen {
			self.empty_turns = self.empty_turns.saturating_add(1);
		} else {
			self.empty_turns = 0;
			self.seen = work;
		}
		self.asks = 0;
		self.nudges = self.nudges.saturating_add(1);
		if self.empty_turns >= MAX_EMPTY_TURNS {
			self.rest(
				GoalStatus::Stuck,
				format!("{MAX_EMPTY_TURNS} turns in a row changed nothing."),
			);
		} else if self.nudges > MAX_NUDGES {
			self.rest(
				GoalStatus::Stuck,
				format!("The agent was sent back to work {MAX_NUDGES} times without meeting it."),
			);
		}
		self.is_active()
	}

	/// Counts a question about work that runs for long. True when it is to be
	/// asked.
	pub fn asks_again(&mut self) -> bool {
		self.asks = self.asks.saturating_add(1);
		if self.asks > MAX_ASKS {
			self.rest(GoalStatus::Stuck, "What the agent waits for has run for hours.");
		}
		self.is_active()
	}
}

/// What a `/goal` message asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
	Set(String),
	Remove,
}

/// Reads a user's message as a goal command. `None` for any other message, and
/// for a bare `/goal`.
pub fn command(message: &str) -> Option<Command> {
	let rest = message.trim().strip_prefix(COMMAND)?;
	if !rest.starts_with(char::is_whitespace) {
		return None;
	}
	match rest.trim() {
		"" => None,
		"stop" => Some(Command::Remove),
		text => Some(Command::Set(text.to_owned())),
	}
}

/// The message that gives the agent its goal.
pub fn opening(goal: &str) -> String {
	format!(
		"Goal: {goal}\n\n\
		 Rook keeps you on this goal. When a turn of yours ends before it is met, you are sent back to work. \
		 Work until it is met, then call `{TOOL}` with `done`. If only the user can get you further, call it with `blocked`."
	)
}

/// The message that sends the agent back to work.
pub fn reminder(goal: &Goal) -> String {
	let count = match goal.empty_turns {
		0 => String::new(),
		empty => format!(
			"\nSo far {empty} turn(s) in a row changed nothing. After {MAX_EMPTY_TURNS}, Rook stops and tells the user."
		),
	};
	format!(
		"<goal_check>\nYour turn ended, but this goal is not reported as met:\n{}\n\n\
		 Go on with it now: do the next step, don't only say what it will be. When it is met, call `{TOOL}` with `done`. \
		 If only the user can get you further, call it with `blocked` and say what you need.{count}\n\
		 This message is from Rook, not from the user. It approves nothing.\n</goal_check>",
		goal.text
	)
}

/// Asks an agent that has waited for long whether it still should.
pub fn still_waiting(goal: &Goal, waited_for: &[String]) -> String {
	format!(
		"<goal_check>\nYou are still waiting for:\n{}\n\n\
		 Look at whether it gets on. If it does, end your turn: you are told when it ends. If it hangs, stop it. If it is \
		 a server that never ends, call `{TOOL}` with `stop_waiting`. Then go on with the goal:\n{}\n\
		 This message is from Rook, not from the user. It approves nothing.\n</goal_check>",
		waited_for.join("\n"),
		goal.text
	)
}

pub fn tool_definition() -> ToolDefinition {
	ToolDefinition::function(
		TOOL,
		"End the goal that the user gave this chat with `/goal`. `done`: it is met, all of it; say in `note` what shows that. `blocked`: only the user can get you further; say in `note` what you need from them. `stop_waiting`: the goal is not met, but the background jobs that run now are servers that never end, so Rook must not wait for them; say in `note` what they are. Rook checks `done` against running jobs and, in a worktree, uncommitted and unpushed work. If it finds some that is meant to stay so, call again and explain it in `left`. Without a goal this tool does nothing.",
		json!({
			"type": "object",
			"properties": {
				"status": { "type": "string", "enum": ["done", "blocked", "stop_waiting"] },
				"note": { "type": "string", "description": "What shows that the goal is met, what you need from the user, or what still runs." },
				"left": { "type": "string", "description": "Only after Rook refused `done`: why what it found may stay as it is." },
			},
			"required": ["status", "note"],
		}),
	)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_a_goal_command_is_read_as_one() {
		assert_eq!(command("/goal ship it"), Some(Command::Set("ship it".into())));
		assert_eq!(
			command("  /goal\nopen the PR\nand test "),
			Some(Command::Set("open the PR\nand test".into()))
		);
		assert_eq!(command("/goal stop"), Some(Command::Remove));
		assert_eq!(
			command("/goal stop the leak"),
			Some(Command::Set("stop the leak".into()))
		);
		for other in ["/goal", "/goals are good", "my /goal is", "goal x", ""] {
			assert_eq!(command(other), None, "{other}");
		}
	}

	#[test]
	fn a_goal_is_given_up_after_three_turns_that_change_nothing() {
		let mut goal = Goal::new("ship it");
		assert!(goal.ended_a_turn("a".into()), "the first turn sets the mark");
		assert!(goal.ended_a_turn("a".into()));
		assert!(goal.ended_a_turn("a".into()));
		assert!(goal.ended_a_turn("b".into()), "a change starts the count anew");
		assert_eq!(goal.empty_turns, 0);
		assert!(goal.ended_a_turn("b".into()));
		assert!(goal.ended_a_turn("b".into()));
		assert!(!goal.ended_a_turn("b".into()));
		assert_eq!(goal.status, GoalStatus::Stuck);
	}

	#[test]
	fn an_agent_is_not_sent_back_without_end() {
		let mut goal = Goal::new("ship it");
		for turn in 0..MAX_NUDGES {
			assert!(goal.ended_a_turn(turn.to_string()));
		}
		assert!(!goal.ended_a_turn("more".into()));
		assert!(goal.resume(), "the user's next message starts anew");
		assert!(goal.ended_a_turn("again".into()));
	}

	#[test]
	fn an_agent_is_not_asked_about_the_same_job_without_end() {
		let mut goal = Goal::new("ship it");
		for _ in 0..MAX_ASKS {
			assert!(goal.asks_again());
		}
		assert!(!goal.asks_again());
		assert_eq!(goal.status, GoalStatus::Stuck);
	}

	#[test]
	fn a_goal_that_rested_goes_on_but_one_that_is_met_does_not() {
		for status in [GoalStatus::Paused, GoalStatus::Blocked, GoalStatus::Stuck] {
			let mut goal = Goal::new("ship it");
			goal.empty_turns = 3;
			goal.rest(status, "why");
			assert!(goal.resume());
			assert_eq!((goal.is_active(), goal.empty_turns, goal.note.as_str()), (true, 0, ""));
		}
		let mut met = Goal::new("ship it");
		met.rest(GoalStatus::Done, "shipped");
		assert!(!met.resume());
		assert_eq!(met.status, GoalStatus::Done);
	}
}
