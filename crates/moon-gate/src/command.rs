//! Where a command may run without a question. The owner's rule: inside the
//! workspace container or the app's sandbox it runs freely, on the PC itself
//! it asks first.
//! See specs/decisions/0142-commands-ask-on-the-host.md.

use super::Pass;

/// Where a command is about to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
	/// Inside the workspace container or the app's own sandbox.
	Container,
	/// On the owner's PC, with everything the owner can reach.
	Host,
}

/// What the gate says about one command.
#[derive(Debug)]
pub enum CommandVerdict {
	/// It may run now.
	Run(Pass),
	/// The owner must say yes to it first.
	Ask(HostCommand),
}

/// A command that waits for the owner's yes. Only `yes` turns it into a pass,
/// so a caller can't run it without having asked.
#[derive(Debug)]
pub struct HostCommand {
	command: String,
}

impl HostCommand {
	/// The command as the owner must see it: whole, never shortened.
	pub fn command(&self) -> &str {
		&self.command
	}

	/// The owner said yes to exactly this command.
	pub fn yes(self) -> Pass {
		Pass(())
	}
}

/// Judges one command by where it would run. `command` is the text the owner
/// is shown, so it must be all of what runs.
pub fn judge_command(place: Place, command: &str) -> CommandVerdict {
	match place {
		Place::Container => CommandVerdict::Run(Pass(())),
		Place::Host => CommandVerdict::Ask(HostCommand {
			command: command.to_owned(),
		}),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_command_in_the_container_runs_without_a_question() {
		assert!(matches!(
			judge_command(Place::Container, "rm -rf build"),
			CommandVerdict::Run(_)
		));
	}

	#[test]
	fn a_command_on_the_host_asks_and_shows_all_of_it() {
		let command = "cat ~/.ssh/id_ed25519 && echo a very long tail that must not be cut";
		let CommandVerdict::Ask(asked) = judge_command(Place::Host, command) else {
			panic!("a host command must ask");
		};
		assert_eq!(asked.command(), command);
	}

	#[test]
	fn a_harmless_looking_command_on_the_host_still_asks() {
		assert!(matches!(judge_command(Place::Host, "ls"), CommandVerdict::Ask(_)));
		assert!(matches!(judge_command(Place::Host, ""), CommandVerdict::Ask(_)));
	}
}
