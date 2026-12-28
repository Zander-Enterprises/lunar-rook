//! The one way the app starts Git on the PC. A repository's settings can name
//! programs for Git to start, and an agent can write in a project. These
//! settings of the app's own come before any repository's, so that looking at a
//! project starts nothing an agent put there. The sandbox locks the rest: see
//! specs/decisions/0148-built-in-sandbox.md.

use std::process::Command;

const SETTINGS: [(&str, &str); 3] = [
	// A program Git asks which files changed.
	("core.fsmonitor", "false"),
	// Looking inside a repository in the project uses that one's settings, and
	// Git doesn't hand it these.
	("diff.ignoreSubmodules", "dirty"),
	// A project folder made to look like a repository itself, without `.git`.
	("safe.bareRepository", "explicit"),
];

/// Git, with the settings above.
pub fn command() -> Command {
	let mut command = Command::new("git");
	for (name, value) in settings() {
		command.env(name, value);
	}
	command
}

/// The settings above as variables, for another program that starts Git.
/// They are added to those the app was started with.
pub fn settings() -> Vec<(String, String)> {
	let count = std::env::var("GIT_CONFIG_COUNT").ok();
	let before: usize = count.and_then(|count| count.parse().ok()).unwrap_or(0);
	let mut variables = vec![("GIT_CONFIG_COUNT".to_owned(), (before + SETTINGS.len()).to_string())];
	for (at, (name, value)) in SETTINGS.iter().enumerate() {
		let place = before + at;
		variables.push((format!("GIT_CONFIG_KEY_{place}"), (*name).to_owned()));
		variables.push((format!("GIT_CONFIG_VALUE_{place}"), (*value).to_owned()));
	}
	variables
}
