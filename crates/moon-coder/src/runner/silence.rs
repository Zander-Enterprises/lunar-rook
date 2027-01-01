//! When a turn that says nothing counts as stuck
//! ([ADR 0202](../../../../specs/decisions/0202-a-silent-turn-ends.md)).

use std::time::Duration;

use crate::error::CoderError;

/// How long a program that runs a turn may say nothing.
#[derive(Debug, Clone, Copy)]
pub(super) struct Patience {
	/// While its model should be at work.
	pub(super) thinking: Duration,
	/// While a tool runs, which often says nothing until it ends.
	pub(super) in_a_tool: Duration,
	/// After its answer, when only the word that it rests is missing.
	pub(super) answered: Duration,
}

impl Default for Patience {
	fn default() -> Self {
		Self {
			thinking: crate::inference::SILENCE_LIMIT,
			// Claude Code ends a command of its own after ten minutes.
			in_a_tool: Duration::from_secs(60 * 60),
			answered: Duration::from_secs(60),
		}
	}
}

impl Patience {
	pub(super) fn at_work(&self, runs_a_tool: bool) -> Duration {
		match runs_a_tool {
			true => self.in_a_tool,
			false => self.thinking,
		}
	}
}

/// The end of a turn whose program said nothing for `silent`.
pub(super) fn went_silent(who: &'static str, silent: Duration) -> CoderError {
	let minutes = silent.as_secs() / 60;
	tracing::warn!(who, minutes, "a turn went silent and was stopped");
	CoderError::WentSilent { who, minutes }
}

#[cfg(all(test, unix))]
mod tests;
