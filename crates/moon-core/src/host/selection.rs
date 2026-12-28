//! Commits only what the user checked, through a Git index of its own, so that
//! what others have staged stays as it is (ADR 0157).

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use super::{
	classify_via_git_status, GitCommitResult, GitFileStatus, GitPick, GitReviewText, MoonError, MoonResult, ShellTarget,
	Utf8Path,
};

/// How often, and how long apart, the shared index is tried while another
/// program holds it.
const INDEX_TRIES: u32 = 15;
const INDEX_PAUSE: Duration = Duration::from_millis(200);

/// The repository of a project, which can be a folder inside it. Git names
/// files from its top.
struct Repository<'a> {
	target: &'a ShellTarget,
	root: &'a Utf8Path,
	top: String,
}

impl<'a> Repository<'a> {
	fn of(root: &'a Utf8Path, target: &'a ShellTarget) -> MoonResult<Repository<'a>> {
		let mut repository = Repository {
			target,
			root,
			top: String::new(),
		};
		let top = repository.text(&["rev-parse", "--show-toplevel"])?;
		top.trim_end_matches(['\n', '\r']).clone_into(&mut repository.top);
		Ok(repository)
	}

	/// The container Git runs in, and the project's folder there.
	fn container(&self) -> Option<(&str, String)> {
		let ShellTarget::Container { container_name, .. } = self.target else {
			return None;
		};
		let folder = self.target.translate_path(self.root)?;
		Some((container_name, folder.into_string()))
	}

	/// Git at the top, with the shared index or the private one at `index`.
	fn git(&self, index: Option<&str>) -> Command {
		let index = index.map(|path| format!("GIT_INDEX_FILE={path}"));
		let mut git = match self.container() {
			Some((container, folder)) => {
				let mut docker = Command::new("docker");
				docker.args(["exec", "-i"]);
				if let Some(index) = &index {
					docker.args(["-e", index]);
				}
				docker.args(["-w", &folder, container, "git", "-C", &folder]);
				docker
			}
			None => {
				let mut git = crate::git::command();
				if let Some((name, path)) = index.as_deref().and_then(|index| index.split_once('=')) {
					git.env(name, path);
				}
				git.arg("-C").arg(self.root.as_std_path());
				git
			}
		};
		if !self.top.is_empty() {
			git.args(["-C", &self.top]);
		}
		git.arg("--literal-pathspecs");
		git
	}

	fn text(&self, args: &[&str]) -> MoonResult<String> {
		String::from_utf8(checked(self.git(None).args(args))?).map_err(MoonError::io)
	}

	/// What a commit or another name stands for, if there is such a one.
	fn resolve(&self, name: &str) -> MoonResult<Option<String>> {
		let found = self.git(None).args(["rev-parse", "-q", "--verify", name]).output();
		let found = found.map_err(MoonError::io)?;
		let id = String::from_utf8_lossy(&found.stdout).trim().to_owned();
		Ok(found.status.success().then_some(id))
	}

	fn parents(&self, commit: &str) -> MoonResult<Vec<String>> {
		let line = self.text(&["rev-list", "--parents", "-1", commit])?;
		Ok(line.split_whitespace().skip(1).map(str::to_owned).collect())
	}

	/// The files a listing command names, one after another with `-z`.
	fn names(&self, args: &[&str]) -> MoonResult<HashSet<String>> {
		let listed = checked(self.git(None).args(args))?;
		Ok(fields(&listed).map(str::to_owned).collect())
	}

	/// The files whose version on disk is not the staged one.
	fn unstaged(&self) -> MoonResult<HashSet<String>> {
		self.names(&["diff", "--no-ext-diff", "--no-renames", "--name-only", "-z"])
	}

	/// The files whose staged version is not the one in `tree`.
	fn staged_since(&self, tree: &str) -> MoonResult<HashSet<String>> {
		self.names(&["diff-index", "--cached", "--no-renames", "--name-only", "-z", tree])
	}

	/// Brings the shared index from the commit `from` to `to`, for the files
	/// that differ between them. One that somebody staged since stays staged,
	/// unless it is among `always`.
	fn bring_index(&self, from: &str, to: &str, always: &HashSet<&str>) -> MoonResult<()> {
		let staged = self.staged_since(from)?;
		let mut entries = Vec::new();
		let mut missing = always.clone();
		let raw = checked(self.git(None).args(["diff-tree", "-r", "-z", "--no-renames", from, to]))?;
		let mut parts = fields(&raw);
		while let (Some(about), Some(path)) = (parts.next(), parts.next()) {
			let mut about = about.split(' ');
			let (Some(mode), Some(id)) = (about.nth(1), about.nth(1)) else {
				return Err(MoonError::io("Git described a change in an unknown way"));
			};
			let is_always = missing.remove(path);
			if is_always || !staged.contains(path) {
				entries.push(entry(mode, id, path));
			}
		}
		if !missing.is_empty() {
			let there = self.tree(to)?;
			let gone = "0".repeat(to.len());
			entries.extend(missing.into_iter().map(|path| match there.get(path) {
				Some((mode, id)) => entry(mode, id, path),
				None => entry("0", &gone, path),
			}));
		}
		self.write_entries(&entries, None)
	}

	/// Every file of a commit, with its mode and id.
	fn tree(&self, commit: &str) -> MoonResult<HashMap<String, (String, String)>> {
		let listed = checked(self.git(None).args(["ls-tree", "-r", "-z", commit]))?;
		let read = |line: &str| {
			let (about, path) = line.split_once('\t')?;
			let mut about = about.split(' ');
			let (mode, id) = (about.next()?, about.nth(1)?);
			Some((path.to_owned(), (mode.to_owned(), id.to_owned())))
		};
		Ok(fields(&listed).filter_map(read).collect())
	}

	/// Every staged file, with its mode and id.
	fn staged(&self) -> MoonResult<HashMap<String, (String, String)>> {
		let listed = checked(self.git(None).args(["ls-files", "--stage", "-z"]))?;
		let read = |line: &str| {
			let (about, path) = line.split_once('\t')?;
			let mut about = about.split(' ');
			Some((path.to_owned(), (about.next()?.to_owned(), about.next()?.to_owned())))
		};
		Ok(fields(&listed).filter_map(read).collect())
	}

	fn write_entries(&self, entries: &[String], index: Option<&str>) -> MoonResult<()> {
		if entries.is_empty() {
			return Ok(());
		}
		let args = ["update-index", "-z", "--add", "--replace", "--index-info"];
		let mut tries = 0;
		loop {
			let written = fed(self.git(index).args(args), entries.concat().as_bytes());
			tries += 1;
			match written {
				Err(err) if tries < INDEX_TRIES && err.to_string().contains("index.lock") => {
					std::thread::sleep(INDEX_PAUSE);
				}
				written => return written.map(drop),
			}
		}
	}
}

/// One line for `git update-index --index-info -z`.
fn entry(mode: &str, id: &str, path: &str) -> String {
	format!("{mode} {id}\t{path}\0")
}

/// The parts of a list that Git made with `-z`. A name that isn't text is left
/// out, as it is from the list the user sees.
fn fields(listed: &[u8]) -> impl Iterator<Item = &str> {
	let parts = listed.split(|byte| *byte == 0).filter(|part| !part.is_empty());
	parts.filter_map(|part| std::str::from_utf8(part).ok())
}

/// What a Git command says, or why it failed.
fn checked(cmd: &mut Command) -> MoonResult<Vec<u8>> {
	said(cmd.output().map_err(MoonError::io)?)
}

/// The same for one that reads `input`.
fn fed(cmd: &mut Command, input: &[u8]) -> MoonResult<Vec<u8>> {
	cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
	let mut child = cmd.spawn().map_err(MoonError::io)?;
	let mut stdin = child
		.stdin
		.take()
		.ok_or_else(|| MoonError::io("no way to write to Git"))?;
	let (written, ended) = std::thread::scope(|scope| {
		let writing = scope.spawn(move || stdin.write_all(input));
		let ended = child.wait_with_output();
		(writing.join(), ended)
	});
	// Why Git failed says more than that it stopped reading.
	let out = said(ended.map_err(MoonError::io)?)?;
	match written {
		Ok(written) => written.map_err(MoonError::io)?,
		Err(_) => return Err(MoonError::io("writing to Git failed")),
	}
	Ok(out)
}

fn said(out: std::process::Output) -> MoonResult<Vec<u8>> {
	if out.status.success() {
		return Ok(out.stdout);
	}
	let reason = if out.stderr.is_empty() {
		&out.stdout
	} else {
		&out.stderr
	};
	Err(MoonError::io(String::from_utf8_lossy(reason).trim()))
}

/// The private index, at `path` where Git runs: here or in the container.
struct Index<'a> {
	repository: &'a Repository<'a>,
	path: String,
	/// The commit it starts from. Before the first one, an empty tree.
	from: String,
	/// That is a commit.
	has_head: bool,
}

impl Index<'_> {
	fn git(&self) -> Command {
		self.repository.git(Some(&self.path))
	}

	fn text(&self, args: &[&str]) -> MoonResult<String> {
		String::from_utf8(checked(self.git().args(args))?).map_err(MoonError::io)
	}

	/// Takes in each of `paths` as it is now. That is the file on disk if it was
	/// changed after staging, and else what is staged: a deletion or a mode can
	/// be staged that the disk doesn't show.
	fn take(&self, paths: &[&str]) -> MoonResult<()> {
		let staged = self.repository.staged()?;
		let changed = self.repository.unstaged()?;
		let committed = match paths.iter().all(|path| staged.contains_key(*path)) {
			true => HashMap::new(),
			false => self.repository.tree(&self.from)?,
		};
		let gone = "0".repeat(self.from.len());
		let mut entries = Vec::new();
		let mut from_disk = Vec::new();
		for path in paths {
			match staged.get(*path) {
				Some((mode, id)) => entries.push(entry(mode, id, path)),
				// Unstaged for good, whatever is on disk.
				None if committed.contains_key(*path) => {
					entries.push(entry("0", &gone, path));
					continue;
				}
				None => {}
			}
			if changed.contains(*path) || !staged.contains_key(*path) {
				from_disk.push(*path);
			}
		}
		self.repository.write_entries(&entries, Some(&self.path))?;
		// What is below a folder first, so that a file can take its place.
		from_disk.sort_unstable_by(|one, other| other.cmp(one));
		let listed: String = from_disk.iter().flat_map(|path| [*path, "\0"]).collect();
		let args = ["update-index", "-z", "--add", "--remove", "--stdin"];
		fed(self.git().args(args), listed.as_bytes()).map_err(|err| {
			match err.to_string().contains("both a file and as a directory") {
				true => MoonError::invalid("A file took the place of a folder, or the other way round. Select both."),
				false => err,
			}
		})?;
		self.refuse_others(paths)
	}

	/// Nothing but the picked files may differ from the last commit.
	fn refuse_others(&self, paths: &[&str]) -> MoonResult<()> {
		let args = [
			"diff-index",
			"--cached",
			"--no-renames",
			"--name-only",
			"-z",
			&self.from,
		];
		let differs = checked(self.git().args(args))?;
		let picked: HashSet<&str> = paths.iter().copied().collect();
		let other = fields(&differs).find(|path| !picked.contains(path));
		match other {
			Some(other) => Err(MoonError::invalid(format!(
				"This selection would also change {other}. Select it as well."
			))),
			None => Ok(()),
		}
	}

	/// A file as the last commit has it and as Git would store it now, with the
	/// mode of the latter. Never the text on disk: Git may change line endings.
	fn texts(&self, path: &str) -> MoonResult<(GitReviewText, String)> {
		let base_entry = self.text(&["ls-tree", &self.from, "--", path])?;
		let entry = self.text(&["ls-files", "--stage", "--", path])?;
		let mode = if entry.is_empty() { &base_entry } else { &entry };
		let mode = mode.split_whitespace().next().unwrap_or("");
		if !matches!(mode, "100644" | "100755") || (!base_entry.is_empty() && !base_entry.starts_with(mode)) {
			return Err(MoonError::invalid(
				"Select the entire file for mode changes or symbolic links.",
			));
		}
		let base = (!base_entry.is_empty())
			.then(|| self.text(&["show", &format!("{}:{path}", self.from)]))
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
		let stored = fed(
			self.git().args(["hash-object", "-w", "--stdin"]),
			part.selected.as_bytes(),
		)?;
		let id = String::from_utf8(stored).map_err(MoonError::io)?;
		self
			.repository
			.write_entries(&[entry(&mode, id.trim(), path)], Some(&self.path))
	}

	/// Commits it, if nobody else committed in the meantime. Returns the commit.
	fn commit(&self, message: &str, amend: bool) -> MoonResult<String> {
		let mut cmd = self.git();
		cmd.arg("commit");
		if amend {
			cmd.arg("--amend");
		}
		match message.is_empty() {
			true => cmd.arg("--no-edit"),
			false => cmd.arg("-m").arg(message),
		};
		checked(&mut cmd)?;
		let repository = self.repository;
		let made = repository.text(&["rev-parse", "HEAD"])?.trim().to_owned();
		let expected = match (amend, self.has_head) {
			(true, _) => repository.parents(&self.from)?,
			(false, true) => vec![self.from.clone()],
			(false, false) => Vec::new(),
		};
		if repository.parents(&made)? == expected {
			return Ok(made);
		}
		// It went on top of a commit it knows nothing of, and holds the old
		// version of that one's files. Moves the branch back, if it still is there.
		let theirs = repository.resolve("HEAD@{1}")?;
		if let Some(theirs) = theirs {
			let args = ["update-ref", "-m", "Rook: take back a commit", "HEAD", &theirs, &made];
			checked(repository.git(None).args(args))?;
		}
		Err(MoonError::invalid(
			"Something else was committed at the same moment, so yours was taken back. Look at the changes and commit again.",
		))
	}
}

/// The texts a review of `path` compares.
pub(super) fn review(root: &Utf8Path, target: &ShellTarget, path: &str) -> MoonResult<GitReviewText> {
	let pick = GitPick {
		path: path.to_owned(),
		partial: None,
	};
	with_selection(root, target, &[pick], |index| Ok(index.texts(path)?.0))
}

/// The files among `paths` whose staged version is neither the last commit's
/// nor the one on disk. It may be the only copy of an edit.
pub(super) fn staged_apart(root: &Utf8Path, target: &ShellTarget, paths: &[&str]) -> MoonResult<Vec<String>> {
	let repository = Repository::of(root, target)?;
	let (from, _) = start_of(&repository)?;
	let (staged, changed) = (repository.staged_since(&from)?, repository.unstaged()?);
	let apart = paths
		.iter()
		.filter(|path| staged.contains(**path) && changed.contains(**path));
	Ok(apart.map(|path| (*path).to_owned()).collect())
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
	let paths: Vec<&str> = picks.iter().map(|pick| pick.path.as_str()).collect();
	if !replace_staged && !staged_apart(root, target, &paths)?.is_empty() {
		return Err(MoonError::invalid(
			"A selected file has a staged version of its own. Confirm replacing it to commit.",
		));
	}
	with_selection(root, target, picks, |index| {
		let made = index.commit(message, amend)?;
		// The commit is made. What goes wrong from here on is no failure of it.
		let always = paths.iter().copied().collect();
		let brought = index.repository.bring_index(&index.from, &made, &always);
		let warning = brought
			.err()
			.map(|err| format!("Committed, but the staged files could not be brought up to date: {err}"));
		let log = index.repository.text(&["log", "-1", "--format=%h%n%s", &made])?;
		let mut lines = log.lines();
		Ok(GitCommitResult {
			short_sha: lines.next().unwrap_or_default().into(),
			summary: lines.next().unwrap_or_default().into(),
			warning,
		})
	})
}

/// The selection as a diff, for a message suggestion or the chat.
pub(super) fn patch(root: &Utf8Path, target: &ShellTarget, picks: &[GitPick]) -> MoonResult<String> {
	with_selection(root, target, picks, |index| {
		let args = ["diff", "--cached", "--no-ext-diff", "--no-textconv", "--no-color"];
		let diff = checked(index.git().args(args).arg(&index.from))?;
		let diff = String::from_utf8_lossy(&diff).into_owned();
		Ok(super::cap_patch_at_newline(diff, 64_000))
	})
}

/// The last commit, or before the first one an empty tree, and whether it is
/// the former.
fn start_of(repository: &Repository<'_>) -> MoonResult<(String, bool)> {
	if let Some(head) = repository.resolve("HEAD^{commit}")? {
		return Ok((head, true));
	}
	let empty = fed(repository.git(None).arg("mktree"), b"")?;
	Ok((String::from_utf8_lossy(&empty).trim().to_owned(), false))
}

/// Runs `run` with the picked files in a private index, and nothing else.
fn with_selection<T>(
	root: &Utf8Path,
	target: &ShellTarget,
	picks: &[GitPick],
	run: impl FnOnce(&Index<'_>) -> MoonResult<T>,
) -> MoonResult<T> {
	let status = classify_via_git_status(target, root).ok_or_else(|| MoonError::io("Cannot read Git status"))?;
	let candidates: HashSet<_> = status
		.iter()
		.filter(|entry| !matches!(entry.status, GitFileStatus::Ignored | GitFileStatus::Conflicted))
		.map(|entry| entry.path.as_str())
		.collect();
	let paths: Vec<_> = picks.iter().map(|pick| pick.path.as_str()).collect();
	if paths.iter().any(|path| !candidates.contains(path)) {
		return Err(MoonError::invalid("Git changes have moved. Refresh before committing."));
	}
	let repository = Repository::of(root, target)?;
	let is_merging = repository.resolve("MERGE_HEAD")?.is_some();
	if is_merging || !repository.text(&["ls-files", "-u"])?.is_empty() {
		return Err(MoonError::invalid("Finish the merge before selecting changes."));
	}
	let (from, has_head) = start_of(&repository)?;
	let place = PrivatePlace::new(&repository)?;
	let index = Index {
		repository: &repository,
		path: place.index(),
		from,
		has_head,
	};
	checked(index.git().args(["read-tree", &index.from]))?;
	if !paths.is_empty() {
		index.take(&paths)?;
		picks.iter().try_for_each(|pick| index.partial(pick))?;
	}
	run(&index)
}

/// A folder for the private index, where Git runs. Gone when dropped.
enum PrivatePlace {
	Here(tempfile::TempDir),
	Container { name: String, folder: String },
}

impl PrivatePlace {
	fn new(repository: &Repository<'_>) -> MoonResult<PrivatePlace> {
		let Some((name, _)) = repository.container() else {
			return Ok(PrivatePlace::Here(tempfile::tempdir().map_err(MoonError::io)?));
		};
		let made = checked(Command::new("docker").args(["exec", name, "mktemp", "-d"]))?;
		Ok(PrivatePlace::Container {
			name: name.to_owned(),
			folder: String::from_utf8(made).map_err(MoonError::io)?.trim().to_owned(),
		})
	}

	fn index(&self) -> String {
		match self {
			PrivatePlace::Here(folder) => folder.path().join("index").to_string_lossy().into_owned(),
			PrivatePlace::Container { folder, .. } => format!("{folder}/index"),
		}
	}
}

impl Drop for PrivatePlace {
	fn drop(&mut self) {
		if let PrivatePlace::Container { name, folder } = self {
			let index = format!("{folder}/index");
			let _ = Command::new("docker")
				.args(["exec", name, "rm", "-f", "--", &index])
				.output();
			let _ = Command::new("docker")
				.args(["exec", name, "rmdir", "--", folder])
				.output();
		}
	}
}

/// Takes the last commit back. Its changes stay in the files.
pub(super) fn undo(root: &Utf8Path, target: &ShellTarget, branch: &str, sha: &str) -> MoonResult<()> {
	let repository = Repository::of(root, target)?;
	let read = |args: &[&str]| repository.text(args).map(|text| text.trim().to_owned());
	let reference = read(&["symbolic-ref", "HEAD"])?;
	let head = read(&["rev-parse", "HEAD"])?;
	if reference != format!("refs/heads/{branch}") || read(&["rev-parse", "--short", &head])? != sha {
		return Err(MoonError::invalid("The branch or commit changed. Refresh history."));
	}
	let parents = repository.parents(&head)?;
	let [parent] = parents.as_slice() else {
		return Err(MoonError::invalid("Cannot undo an initial or merge commit."));
	};
	let on_remotes = [
		"for-each-ref",
		"--contains",
		&head,
		"--format=%(refname)",
		"refs/remotes/",
	];
	if !read(&on_remotes)?.is_empty() {
		return Err(MoonError::invalid(
			"This commit is already on a remote. Use Revert in History.",
		));
	}
	for marker in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "REBASE_HEAD"] {
		if repository.resolve(marker)?.is_some() {
			return Err(MoonError::invalid(
				"Finish the current Git operation before undoing a commit.",
			));
		}
	}
	// Moves the branch only if it still is where it was looked at.
	let args = ["update-ref", "-m", "Rook: undo local commit", &reference, parent, &head];
	checked(repository.git(None).args(args))?;
	// Left there, the undone version would look staged by the user.
	repository
		.bring_index(&head, parent, &HashSet::new())
		.map_err(|err| MoonError::io(format!("Undone, but its changes are still staged: {err}")))
}

#[cfg(test)]
mod tests;
