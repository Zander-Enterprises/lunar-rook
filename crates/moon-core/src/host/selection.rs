//! Commits only what the user checked, through a Git index of its own, so that
//! what others have staged stays as it is (ADR 0157).

use super::{
	classify_via_git_status, git_command, GitCommitResult, GitFileStatus, GitPick, GitReviewText, MoonError, MoonResult,
	ShellTarget, Utf8Path,
};
use std::io::Write;
use std::process::{Command, Stdio};

/// What a Git command says, or why it failed.
fn checked(cmd: &mut Command) -> MoonResult<Vec<u8>> {
	let out = cmd.output().map_err(MoonError::io)?;
	if !out.status.success() {
		let reason = if out.stderr.is_empty() {
			&out.stdout
		} else {
			&out.stderr
		};
		return Err(MoonError::io(String::from_utf8_lossy(reason).trim()));
	}
	Ok(out.stdout)
}

/// The private index, at `path` where Git runs: here or in the container.
struct Index<'a> {
	root: &'a Utf8Path,
	target: &'a ShellTarget,
	path: String,
}

impl Index<'_> {
	fn git(&self) -> Command {
		let mut cmd = match self.target {
			ShellTarget::Container { container_name, .. } if self.target.translate_path(self.root).is_some() => {
				let mut cmd = Command::new("docker");
				cmd.args([
					"exec",
					"-i",
					"-e",
					&format!("GIT_INDEX_FILE={}", self.path),
					"-w",
					self.target.translate_path(self.root).unwrap().as_str(),
					container_name,
					"git",
				]);
				cmd
			}
			_ => {
				let mut cmd = git_command(self.target, self.root);
				cmd.env("GIT_INDEX_FILE", &self.path);
				cmd
			}
		};
		cmd.arg("--literal-pathspecs");
		cmd
	}

	fn text(&self, args: &[&str]) -> MoonResult<String> {
		String::from_utf8(checked(self.git().args(args))?).map_err(MoonError::io)
	}

	/// A file as the last commit has it and as Git would store it now, with the
	/// mode of the latter. Never the text on disk: Git may change line endings.
	fn texts(&self, path: &str) -> MoonResult<(GitReviewText, String)> {
		let base_entry = if has_head(self.target, self.root)? {
			self.text(&["ls-tree", "HEAD", "--", path])?
		} else {
			String::new()
		};
		let entry = self.text(&["ls-files", "--stage", "--", path])?;
		let mode = if entry.is_empty() { &base_entry } else { &entry };
		let mode = mode.split_whitespace().next().unwrap_or("");
		if !matches!(mode, "100644" | "100755") || (!base_entry.is_empty() && !base_entry.starts_with(mode)) {
			return Err(MoonError::invalid(
				"Select the entire file for mode changes or symbolic links.",
			));
		}
		let base = (!base_entry.is_empty())
			.then(|| self.text(&["show", &format!("HEAD:{path}")]))
			.transpose()?;
		let working = (!entry.is_empty())
			.then(|| self.text(&["show", &format!(":{path}")]))
			.transpose()?;
		Ok((GitReviewText { base, working }, mode.to_owned()))
	}

	/// Puts the picked lines of a file in the index, if only some were picked.
	fn partial(&self, pick: &GitPick) -> MoonResult<()> {
		let Some(part) = &pick.partial else { return Ok(()) };
		let path = &pick.path;
		let (now, mode) = self.texts(path)?;
		if now.base != part.base || now.working != part.working || part.selected.contains('\0') {
			return Err(MoonError::invalid(format!(
				"{path} changed since review. Reselect the file and review its diff."
			)));
		}
		let mut child = self
			.git()
			.args(["hash-object", "-w", "--stdin"])
			.stdin(Stdio::piped())
			.stdout(Stdio::piped())
			.spawn()
			.map_err(MoonError::io)?;
		let written = child.stdin.take().unwrap().write_all(part.selected.as_bytes());
		let out = child.wait_with_output().map_err(MoonError::io)?;
		written.map_err(MoonError::io)?;
		if !out.status.success() {
			return Err(MoonError::io("Failed to store selected text"));
		}
		let oid = String::from_utf8(out.stdout).map_err(MoonError::io)?;
		checked(
			self
				.git()
				.args(["update-index", "--add", "--cacheinfo", &mode, oid.trim(), path]),
		)?;
		Ok(())
	}
}

fn has_head(target: &ShellTarget, root: &Utf8Path) -> MoonResult<bool> {
	let found = git_command(target, root)
		.args(["rev-parse", "-q", "--verify", "HEAD"])
		.output()
		.map_err(MoonError::io)?;
	Ok(found.status.success())
}

/// The texts a review of `path` compares.
pub(super) fn review(root: &Utf8Path, target: &ShellTarget, path: &str) -> MoonResult<GitReviewText> {
	let pick = GitPick {
		path: path.to_owned(),
		partial: None,
	};
	with_selection(root, target, &[pick], |idx, _| Ok(idx.texts(path)?.0))
}

/// The files among `paths` whose staged version is neither the last commit's
/// nor the one on disk. It may be the only copy of an edit.
pub(super) fn staged_apart(root: &Utf8Path, target: &ShellTarget, paths: &[&str]) -> MoonResult<Vec<String>> {
	if paths.is_empty() {
		return Ok(Vec::new());
	}
	let changed = |cached: &[&str]| {
		let mut git = git_command(target, root);
		git.args(["--literal-pathspecs", "diff"]).args(cached);
		checked(git.args(["--no-renames", "--name-only", "-z", "--"]).args(paths))
	};
	let (staged, dirty) = (changed(&["--cached"])?, changed(&[])?);
	let dirty: std::collections::HashSet<_> = dirty.split(|b| *b == 0).collect();
	let apart = staged
		.split(|b| *b == 0)
		.filter(|path| !path.is_empty() && dirty.contains(path));
	Ok(apart.map(|path| String::from_utf8_lossy(path).into_owned()).collect())
}

/// `replace_staged` is the user's yes to losing such a staged version.
pub(super) fn commit(
	root: &Utf8Path,
	target: &ShellTarget,
	message: &str,
	amend: bool,
	picks: &[GitPick],
	replace_staged: bool,
) -> MoonResult<GitCommitResult> {
	if (message.is_empty() && !amend) || (picks.is_empty() && !amend) {
		return Err(MoonError::invalid("Select changes and enter a commit message."));
	}
	with_selection(root, target, picks, |idx, paths| {
		if !replace_staged && !staged_apart(root, target, paths)?.is_empty() {
			return Err(MoonError::invalid(
				"A selected file has a staged version of its own. Confirm replacing it to commit.",
			));
		}
		commit_index(idx, message, amend, paths)
	})
}

/// The selection as a diff, for a message suggestion or the chat.
pub(super) fn patch(root: &Utf8Path, target: &ShellTarget, picks: &[GitPick]) -> MoonResult<String> {
	with_selection(root, target, picks, |idx, _| {
		let diff = checked(
			idx
				.git()
				.args(["diff", "--cached", "--no-ext-diff", "--no-textconv", "--no-color"]),
		)?;
		Ok(super::cap_patch_at_newline(
			String::from_utf8_lossy(&diff).into_owned(),
			64_000,
		))
	})
}

/// Runs `run` with the picked files in a private index, and nothing else.
fn with_selection<T>(
	root: &Utf8Path,
	target: &ShellTarget,
	picks: &[GitPick],
	run: impl FnOnce(&Index<'_>, &[&str]) -> MoonResult<T>,
) -> MoonResult<T> {
	let status = classify_via_git_status(target, root).ok_or_else(|| MoonError::io("Cannot read Git status"))?;
	let candidates: std::collections::HashSet<_> = status
		.iter()
		.filter(|s| !matches!(s.status, GitFileStatus::Ignored | GitFileStatus::Conflicted))
		.map(|s| s.path.as_str())
		.collect();
	let paths: Vec<_> = picks.iter().map(|p| p.path.as_str()).collect();
	if paths.iter().any(|p| !candidates.contains(p)) {
		return Err(MoonError::invalid("Git changes have moved. Refresh before committing."));
	}
	let git = || git_command(target, root);
	if git()
		.args(["rev-parse", "-q", "--verify", "MERGE_HEAD"])
		.output()
		.map_err(MoonError::io)?
		.status
		.success()
		|| !checked(git().args(["ls-files", "-u"]))?.is_empty()
	{
		return Err(MoonError::invalid("Finish the merge before selecting changes."));
	}
	// Hooks and Git see a private index. Never check excluded contents out over the working tree.
	let temp = tempfile::tempdir().map_err(MoonError::io)?;
	let container = match target {
		ShellTarget::Container { container_name, .. } if target.translate_path(root).is_some() => Some(container_name),
		_ => None,
	};
	let path = if let Some(name) = container {
		let dir = String::from_utf8(checked(Command::new("docker").args(["exec", name, "mktemp", "-d"]))?)
			.map_err(MoonError::io)?;
		format!("{}/index", dir.trim())
	} else {
		temp.path().join("index").to_string_lossy().into_owned()
	};
	let idx = Index { target, root, path };
	let result = (|| {
		idx.text(&["read-tree", if has_head(target, root)? { "HEAD" } else { "--empty" }])?;
		if !paths.is_empty() {
			checked(idx.git().args(["add", "-A", "--"]).args(&paths))?;
			for pick in picks {
				idx.partial(pick)?;
			}
		}
		run(&idx, &paths)
	})();
	if let Some(name) = container {
		let dir = idx.path.trim_end_matches("/index");
		let _ = Command::new("docker")
			.args(["exec", name, "rm", "-f", "--", &idx.path])
			.output();
		let _ = Command::new("docker").args(["exec", name, "rmdir", "--", dir]).output();
	}
	result
}

/// Commits the private index, then brings the shared one up to date for the
/// committed files only.
fn commit_index(idx: &Index<'_>, message: &str, amend: bool, paths: &[&str]) -> MoonResult<GitCommitResult> {
	let git = || git_command(idx.target, idx.root);
	let mut cmd = idx.git();
	cmd.arg("commit");
	if amend {
		cmd.arg("--amend");
	}
	if message.is_empty() {
		cmd.arg("--no-edit");
	} else {
		cmd.arg("-m").arg(message);
	}
	checked(&mut cmd)?;
	if !paths.is_empty() {
		if let Err(err) = checked(
			git()
				.args(["--literal-pathspecs", "reset", "-q", "HEAD", "--"])
				.args(paths),
		) {
			return Err(MoonError::io(format!(
				"Commit succeeded but the index needs attention: {err}"
			)));
		}
	}
	let log = idx.text(&["log", "-1", "--format=%h%n%s"])?;
	let mut lines = log.lines();
	Ok(GitCommitResult {
		short_sha: lines.next().unwrap_or_default().into(),
		summary: lines.next().unwrap_or_default().into(),
	})
}

/// Takes the last commit back. Its changes stay in the files.
pub(super) fn undo(root: &Utf8Path, target: &ShellTarget, branch: &str, sha: &str) -> MoonResult<()> {
	let git = || git_command(target, root);
	let read = |args: &[&str]| -> MoonResult<String> {
		Ok(
			String::from_utf8(checked(git().args(args))?)
				.map_err(MoonError::io)?
				.trim()
				.to_owned(),
		)
	};
	let reference = read(&["symbolic-ref", "HEAD"])?;
	if reference != format!("refs/heads/{branch}") || read(&["rev-parse", "--short", "HEAD"])? != sha {
		return Err(MoonError::invalid("The branch or commit changed. Refresh history."));
	}
	let parents = read(&["rev-list", "--parents", "-1", "HEAD"])?;
	let ids: Vec<_> = parents.split_whitespace().collect();
	let [head, parent] = ids.as_slice() else {
		return Err(MoonError::invalid("Cannot undo an initial or merge commit."));
	};
	if !read(&[
		"for-each-ref",
		"--contains",
		head,
		"--format=%(refname)",
		"refs/remotes/",
	])?
	.is_empty()
	{
		return Err(MoonError::invalid(
			"This commit is already on a remote. Use Revert in History.",
		));
	}
	for marker in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "REBASE_HEAD"] {
		if git()
			.args(["rev-parse", "-q", "--verify", marker])
			.output()
			.map_err(MoonError::io)?
			.status
			.success()
		{
			return Err(MoonError::invalid(
				"Finish the current Git operation before undoing a commit.",
			));
		}
	}
	// Files whose staged version is the undone one. Left there, it would look
	// staged by the user and be in the way of the next commit.
	let names = |args: &[&str]| -> MoonResult<Vec<String>> {
		let out = checked(git().args(args).args(["--no-renames", "--name-only", "-z"]))?;
		let names = out.split(|b| *b == 0).filter(|name| !name.is_empty());
		Ok(names.map(|name| String::from_utf8_lossy(name).into_owned()).collect())
	};
	let staged_since = names(&["diff", "--cached", head])?;
	let mut undone = names(&["diff", parent, head])?;
	undone.retain(|name| !staged_since.contains(name));
	// Moves the branch only if it still is where it was looked at.
	checked(git().args(["update-ref", "-m", "Rook: undo local commit", &reference, parent, head]))?;
	if !undone.is_empty() {
		checked(
			git()
				.args(["--literal-pathspecs", "reset", "-q", "HEAD", "--"])
				.args(&undone),
		)?;
	}
	Ok(())
}
