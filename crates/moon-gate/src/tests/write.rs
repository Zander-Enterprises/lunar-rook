//! Writes inside the project folder go ahead, writes elsewhere ask, and what
//! the other rules refuse stays refused in both.

use std::fs;

use super::super::testing::Scratch;

#[test]
fn a_write_in_the_project_gets_its_pass_without_a_question() {
	let s = Scratch::new("write-in-project");
	let project = s.project();
	let policy = s.policy();
	// A file that is there, a new one, and one in a folder still to make.
	s.file(&project.join("notes.txt"), "old");
	for below in ["notes.txt", "new.txt", "deep/er/new.txt"] {
		let verdict = policy.judge_write_in_project(&project, below);
		assert!(
			matches!(verdict, Ok(super::super::ProjectWrite::Write(_))),
			"{below}: {verdict:?}"
		);
	}
}

#[test]
fn a_write_in_the_project_is_still_refused_by_the_other_rules() {
	let s = Scratch::new("write-in-project-refused");
	let project = s.project();
	let policy = s.policy();
	s.dir(&project.join(".git"));
	for below in [
		// The Git side, an agent's instructions, and an engine's settings.
		".git/config",
		"AGENTS.md",
		".claude/settings.json",
		// Out of the folder by its name.
		"../other/file.txt",
	] {
		assert!(
			policy.judge_write_in_project(&project, below).is_err(),
			"{below} must be refused"
		);
	}
}

#[test]
fn a_write_outside_the_project_asks_and_names_the_whole_path() {
	let s = Scratch::new("write-outside");
	let policy = s.policy();
	let elsewhere = s.home().join("Documents/elsewhere");
	s.dir(&elsewhere);
	// A new file, and one in a folder still to make.
	for path in [elsewhere.join("a.txt"), elsewhere.join("new/folder/a.txt")] {
		let asked = policy
			.judge_write_outside(&path)
			.unwrap_or_else(|why| panic!("{path:?}: {why}"));
		assert_eq!(asked.path(), path);
		asked.yes(&policy).expect("a yes to an unchanged path gives the pass");
	}
}

#[test]
fn a_write_outside_the_project_to_a_private_or_login_place_is_refused() {
	let s = Scratch::new("write-outside-refused");
	let policy = s.policy();
	let home = s.home();
	s.dir(&home.join(".ssh"));
	for path in [
		home.join(".ssh/authorized_keys"),
		home.join(".bashrc"),
		std::path::PathBuf::from("/etc/hosts"),
	] {
		assert!(policy.judge_write_outside(&path).is_err(), "{path:?} must be refused");
	}
	// Not a place at all.
	assert!(policy
		.judge_write_outside(std::path::Path::new("relative.txt"))
		.is_err());
}

#[test]
fn a_yes_lapses_when_the_path_was_swapped_while_the_question_was_open() {
	let s = Scratch::new("write-outside-swapped");
	let policy = s.policy();
	let elsewhere = s.home().join("Documents/elsewhere");
	s.dir(&elsewhere);
	let path = elsewhere.join("a.txt");
	s.file(&path, "shown");
	let asked = policy.judge_write_outside(&path).expect("asks");
	// The file the owner was asked about is replaced by a link to a key.
	fs::remove_file(&path).unwrap();
	s.dir(&s.home().join(".ssh"));
	s.file(&s.home().join(".ssh/id_ed25519"), "key");
	std::os::unix::fs::symlink(s.home().join(".ssh/id_ed25519"), &path).unwrap();
	assert!(asked.yes(&policy).is_err(), "a swapped path must not get the pass");
}

/// The policy as this app uses it: agent files ask.
fn asking(s: &Scratch) -> super::super::Policy {
	s.policy().asking_about_agent_files()
}

#[test]
fn an_agent_file_in_the_project_asks_where_the_policy_asks_about_them() {
	use super::super::{ProjectWrite, WhyAsked};
	let s = Scratch::new("write-agent-file");
	let project = s.project();
	let policy = asking(&s);
	for below in ["AGENTS.md", "sub/CLAUDE.md", ".claude/settings.json", ".mcp.json"] {
		let asked = match policy.judge_write_in_project(&project, below) {
			Ok(ProjectWrite::Ask(asked)) => asked,
			other => panic!("{below} must ask, got {other:?}"),
		};
		assert_eq!(asked.why(), WhyAsked::AgentFile);
		assert_eq!(asked.path(), project.join(below));
		asked.yes(&policy).expect("a yes gives the pass");
	}
	// Every other file in the project still needs no question.
	assert!(matches!(
		policy.judge_write_in_project(&project, "notes.txt"),
		Ok(ProjectWrite::Write(_))
	));
}

#[test]
fn asking_about_agent_files_lifts_no_other_refusal() {
	let s = Scratch::new("write-agent-file-others");
	let project = s.project();
	let policy = asking(&s);
	s.dir(&project.join(".git"));
	s.dir(&s.home().join(".ssh"));
	// The Git side, a name that may hold a sign-in, and out of the folder.
	for below in [
		".git/config",
		".git/hooks/pre-commit",
		".env",
		".claude/.env",
		".claude/.credentials.json",
		"../other/AGENTS.md",
	] {
		assert!(
			policy.judge_write_in_project(&project, below).is_err(),
			"{below} must be refused"
		);
	}
	// Outside the project, a private place and a login file stay refused.
	for path in [s.home().join(".ssh/config"), s.home().join(".bashrc")] {
		assert!(policy.judge_write_outside(&path).is_err(), "{path:?} must be refused");
	}
}

#[test]
fn an_agent_file_outside_the_project_asks_as_an_agent_file() {
	use super::super::WhyAsked;
	let s = Scratch::new("write-agent-file-outside");
	let elsewhere = s.home().join("Documents/elsewhere");
	s.dir(&elsewhere);
	let asked = asking(&s)
		.judge_write_outside(&elsewhere.join("AGENTS.md"))
		.expect("asks");
	assert_eq!(asked.why(), WhyAsked::AgentFile);
	let plain = asking(&s).judge_write_outside(&elsewhere.join("a.txt")).expect("asks");
	assert_eq!(plain.why(), WhyAsked::OutsideProject);
	// Without the switch it is refused, as in Rook.
	assert!(s.policy().judge_write_outside(&elsewhere.join("AGENTS.md")).is_err());
}

#[test]
fn a_yes_to_an_agent_file_lapses_when_asked_of_a_policy_that_refuses_them() {
	use super::super::ProjectWrite;
	let s = Scratch::new("write-agent-file-other-policy");
	let project = s.project();
	let Ok(ProjectWrite::Ask(asked)) = asking(&s).judge_write_in_project(&project, "AGENTS.md") else {
		panic!("must ask");
	};
	assert!(asked.yes(&s.policy()).is_err());
}
