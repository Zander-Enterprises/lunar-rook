//! Git's own lock on the shared index. While it is held, no other Git command
//! can commit, stage or switch branches, so nothing changes under a commit.

use std::collections::HashSet;
use std::process::Command;

use super::{checked, entry_of_change, MoonError, MoonResult, Repository, INDEX_PAUSE, INDEX_TRIES};

/// Makes a file unless there is one. Only ever with `set -C`, or it could
/// take a lock without knowing, or empty another's. Tried again for the reason
/// when there is none.
const CLAIM: &str = r#"
if (set -C; : > "$1") 2> /dev/null; then echo made
elif [ -e "$1" ]; then echo there
elif (set -C; : > "$1"); then echo made
elif [ -e "$1" ]; then echo there
else exit 1
fi"#;

pub(super) struct SharedIndex<'a> {
	repository: &'a Repository<'a>,
	path: String,
	/// The lock, and at the end also the next index, as Git does it.
	lock: String,
	is_ours: bool,
}

impl<'a> SharedIndex<'a> {
	pub(super) fn lock(repository: &'a Repository<'a>) -> MoonResult<SharedIndex<'a>> {
		let path = repository.text(&["rev-parse", "--path-format=absolute", "--git-path", "index"])?;
		let path = path.trim_end_matches(['\n', '\r']).to_owned();
		let lock = format!("{path}.lock");
		for _ in 0..INDEX_TRIES {
			if repository.claim(&lock)? {
				return Ok(SharedIndex {
					repository,
					path,
					lock,
					is_ours: true,
				});
			}
			std::thread::sleep(INDEX_PAUSE);
		}
		Err(MoonError::invalid(format!(
			"Another Git command is using this project. Try again when it is done. If none is running, remove {lock}."
		)))
	}

	/// A copy of it at `to`, which has to look as old: Git compares the times
	/// of files with that of the index.
	pub(super) fn copy_to(&self, to: &str) -> MoonResult<()> {
		if self.repository.has_file(&self.path)? {
			return self.repository.copy(&self.path, to);
		}
		let args = ["read-tree", "--empty"];
		checked(self.repository.git(Some(to)).args(args)).map(drop)
	}

	/// Brings it from the commit `from` to `to`, for the files that differ
	/// between them, and lets go. A file that somebody staged since stays
	/// staged, unless it is among `always`.
	pub(super) fn bring(mut self, from: &str, to: &str, always: &HashSet<&str>) -> MoonResult<()> {
		self.copy_to(&self.lock)?;
		let repository = self.repository;
		let staged = repository.staged_since(from)?;
		let mut entries = Vec::new();
		let mut there = HashSet::new();
		let mut missing = always.clone();
		let raw = checked(
			repository
				.git(None)
				.args(["diff-tree", "-r", "-z", "--no-renames", from, to]),
		)?;
		let mut parts = raw.split(|byte| *byte == 0);
		while let (Some(about), Some(path)) = (parts.next(), parts.next()) {
			// A name that isn't text is left as it is.
			let Ok(path) = std::str::from_utf8(path) else { continue };
			let (mode, id) = entry_of_change(about)?;
			let is_always = missing.remove(path);
			if !is_always && staged.contains(path) {
				continue;
			}
			entries.push(super::entry(mode, id, path));
			if mode != "000000" {
				there.insert(path.to_owned());
			}
		}
		if !missing.is_empty() {
			let tree = repository.tree(to)?;
			let gone = "0".repeat(to.len());
			for path in missing {
				let Some((mode, id)) = tree.get(path) else {
					entries.push(super::entry("0", &gone, path));
					continue;
				};
				entries.push(super::entry(mode, id, path));
				there.insert(path.to_owned());
			}
		}
		let hidden = repository.hidden()?;
		repository.write_entries(&entries, &self.lock)?;
		repository.hide(&hidden, &there, &self.lock)?;
		self.hand_over()
	}

	/// Makes the lock the index. Whoever locks next has a lock of their own.
	fn hand_over(&mut self) -> MoonResult<()> {
		self.repository.replace(&self.lock, &self.path)?;
		self.is_ours = false;
		Ok(())
	}
}

impl Drop for SharedIndex<'_> {
	fn drop(&mut self) {
		if self.is_ours {
			self.repository.remove(&self.lock);
		}
	}
}

/// Files where Git runs: here or in the container.
impl Repository<'_> {
	fn in_container(&self, script: &str, paths: &[&str]) -> Option<MoonResult<Vec<u8>>> {
		let (name, _) = self.container()?;
		let mut shell = Command::new("docker");
		shell.args(["exec", name, "sh", "-c", script, "sh"]).args(paths);
		Some(checked(&mut shell))
	}

	/// Makes a file, unless there is one.
	fn claim(&self, path: &str) -> MoonResult<bool> {
		if let Some(said) = self.in_container(CLAIM, &[path]) {
			return said.map(|said| said.starts_with(b"made"));
		}
		match std::fs::File::create_new(path) {
			Ok(_) => Ok(true),
			Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
			Err(err) => Err(MoonError::io(err)),
		}
	}

	pub(super) fn has_file(&self, path: &str) -> MoonResult<bool> {
		let script = r#"if [ -e "$1" ]; then echo yes; fi"#;
		if let Some(said) = self.in_container(script, &[path]) {
			return said.map(|said| !said.is_empty());
		}
		std::fs::exists(path).map_err(MoonError::io)
	}

	fn copy(&self, from: &str, to: &str) -> MoonResult<()> {
		if let Some(said) = self.in_container(r#"cp -p "$1" "$2""#, &[from, to]) {
			return said.map(drop);
		}
		let copy = || {
			let changed = std::fs::metadata(from)?.modified()?;
			std::fs::copy(from, to)?;
			std::fs::File::options().write(true).open(to)?.set_modified(changed)
		};
		copy().map_err(MoonError::io)
	}

	fn replace(&self, from: &str, to: &str) -> MoonResult<()> {
		match self.in_container(r#"mv -f "$1" "$2""#, &[from, to]) {
			Some(said) => said.map(drop),
			None => std::fs::rename(from, to).map_err(MoonError::io),
		}
	}

	fn remove(&self, path: &str) {
		if self.in_container(r#"rm -f "$1""#, &[path]).is_none() {
			let _ = std::fs::remove_file(path);
		}
	}
}

#[cfg(all(test, unix))]
mod tests;
