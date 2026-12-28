//! Where there is no sandbox yet: Windows. It never sets one up, so the app
//! runs commands outside only after the owner's yes.

use std::io;
use std::path::Path;
use std::process::Command;

use super::Job;

/// Can't be made, so whoever has one could not have come from here.
#[derive(Clone, Debug)]
pub enum Sandbox {}

impl Sandbox {
	pub fn set_up(_home: &Path, _state: &Path, _path: &str, _git_identity: Option<(&str, &str)>) -> io::Result<Sandbox> {
		Err(io::Error::new(
			io::ErrorKind::Unsupported,
			"there is no sandbox for this system yet",
		))
	}

	pub fn command(&self, _job: &Job<'_>) -> io::Result<Command> {
		match *self {}
	}

	pub fn shell_line(&self, _job: &Job<'_>) -> io::Result<String> {
		match *self {}
	}
}
