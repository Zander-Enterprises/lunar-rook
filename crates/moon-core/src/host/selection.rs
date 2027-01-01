//! Commits only what the user checked, through a Git index of its own, so that
//! what others have staged stays as it is (ADR 0157).

mod lock;

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use super::{
	classify_via_git_status, GitCommitResult, GitFileStatus, GitHead, GitHeadCommit, GitPick, GitReviewText, MoonError,
	MoonResult, ShellTarget, Utf8Path,
};

use lock::SharedIndex;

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
		self.names(&[
			"diff-index",
			"--cached",
			"--ita-invisible-in-index",
			"--no-renames",
			"--name-only",
			"-z",
			tree,
		])
	}

	/// The files Git was told to look away from: not on disk on purpose, or
	/// changed only for this PC.
	fn hidden(&self) -> MoonResult<Hidden> {
		let listed = checked(self.git(None).args(["ls-files", "-v", "-z"]))?;
		let mut hidden = Hidden::default();
		for (mark, path) in fields(&listed).filter_map(|line| line.split_once(' ')) {
			if mark.eq_ignore_ascii_case("S") {
				hidden.skipped.insert(path.to_owned());
			}
			if mark.starts_with(|mark: char| mark.is_ascii_lowercase()) {
				hidden.assumed.insert(path.to_owned());
			}
		}
		Ok(hidden)
	}

	/// Hides them in `index` too, where writing a file forgets it. Only `there`
	/// is in it.
	fn hide(&self, hidden: &Hidden, there: &HashSet<String>, index: &str) -> MoonResult<()> {
		let marks = [
			("--skip-worktree", &hidden.skipped),
			("--assume-unchanged", &hidden.assumed),
		];
		for (mark, paths) in marks {
			let paths: Vec<&str> = there.intersection(paths).map(String::as_str).collect();
			self.give_paths(&[mark], &paths, index)?;
		}
		Ok(())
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

	/// Whether something may run before a commit is made.
	fn has_commit_hooks(&self) -> MoonResult<bool> {
		let configured = self.git(None).args(["config", "--get-regexp", r"^hook\."]).output();
		if configured.map_err(MoonError::io)?.status.success() {
			return Ok(true);
		}
		let folder = self.text(&["rev-parse", "--path-format=absolute", "--git-path", "hooks"])?;
		let folder = folder.trim_end_matches(['\n', '\r']);
		for name in ["pre-commit", "prepare-commit-msg", "commit-msg"] {
			if self.has_file(&format!("{folder}/{name}"))? {
				return Ok(true);
			}
		}
		Ok(false)
	}

	/// The first few files between two commits that are not in `picked`.
	fn committed_besides(&self, picked: &HashSet<&str>, from: &str, to: &str) -> Option<String> {
		let args = ["diff-tree", "-r", "-z", "--no-renames", "--name-only", from, to];
		let committed = self.names(&args).ok()?;
		let mut others: Vec<&str> = committed.iter().map(String::as_str).collect();
		others.retain(|path| !picked.contains(path));
		others.sort_unstable();
		others.truncate(5);
		(!others.is_empty()).then(|| others.join(", "))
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

	fn write_entries(&self, entries: &[String], index: &str) -> MoonResult<()> {
		if entries.is_empty() {
			return Ok(());
		}
		let args = ["update-index", "-z", "--add", "--replace", "--index-info"];
		fed(self.git(Some(index)).args(args), entries.concat().as_bytes()).map(drop)
	}

	/// `git update-index` with `options` for `paths`.
	fn give_paths(&self, options: &[&str], paths: &[&str], index: &str) -> MoonResult<()> {
		if paths.is_empty() {
			return Ok(());
		}
		let listed: String = paths.iter().flat_map(|path| [*path, "\0"]).collect();
		let mut git = self.git(Some(index));
		git.args(["update-index", "-z"]).args(options).arg("--stdin");
		fed(&mut git, listed.as_bytes()).map(drop)
	}
}

#[derive(Default)]
struct Hidden {
	skipped: HashSet<String>,
	assumed: HashSet<String>,
}

/// One line for `git update-index --index-info -z`.
fn entry(mode: &str, id: &str, path: &str) -> String {
	format!("{mode} {id}\t{path}\0")
}

/// The new mode and id in a line of `git diff-tree`.
fn entry_of_change(about: &[u8]) -> MoonResult<(&str, &str)> {
	let about = std::str::from_utf8(about).unwrap_or_default();
	let mut about = about.split(' ');
	let found = about.nth(1).zip(about.nth(1));
	found.ok_or_else(|| MoonError::io("Git described a change in an unknown way"))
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
		self.repository.write_entries(&entries, &self.path)?;
		// First what is gone, so that a file or a link can take its place.
		let gone = [
			"diff",
			"--no-ext-diff",
			"--no-renames",
			"--diff-filter=D",
			"--name-only",
			"-z",
		];
		let gone = self.repository.names(&gone)?;
		let (gone, there): (Vec<&str>, Vec<&str>) = from_disk.into_iter().partition(|path| gone.contains(*path));
		self.repository.give_paths(&["--force-remove"], &gone, &self.path)?;
		let added = self.repository.give_paths(&["--add", "--remove"], &there, &self.path);
		added.map_err(|err| match err.to_string().contains("both a file and as a directory") {
			true => MoonError::invalid("A file took the place of a folder, or the other way round. Select both."),
			false => err,
		})?;
		self.refuse_others(paths)
	}

	/// Or a hook that stages every change would commit them.
	fn hide_the_hidden(&self) -> MoonResult<()> {
		let hidden = self.repository.hidden()?;
		if hidden.skipped.is_empty() && hidden.assumed.is_empty() {
			return Ok(());
		}
		let listed = checked(self.git().args(["ls-files", "-z"]))?;
		let there = fields(&listed).map(str::to_owned).collect();
		self.repository.hide(&hidden, &there, &self.path)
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
			.write_entries(&[entry(&mode, id.trim(), path)], &self.path)
	}

	/// Commits it. The shared index has to be locked.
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
		checked(&mut cmd).map_err(|err| match err.to_string().contains("cannot lock ref") {
			true => MoonError::invalid("Something else was committed in the meantime. Look at the changes and commit again."),
			false => err,
		})?;
		let made = self.repository.text(&["rev-parse", "HEAD"])?;
		Ok(made.trim().to_owned())
	}
}

/// All changed files as they are before the hooks run. A hook that stops
/// halfway can leave files deleted (ADR 0015).
struct SafetyCopy<'a> {
	repository: &'a Repository<'a>,
	index: String,
	tree: String,
}

impl<'a> SafetyCopy<'a> {
	fn take(shared: &SharedIndex<'_>, repository: &'a Repository<'a>, index: String) -> MoonResult<SafetyCopy<'a>> {
		shared.copy_to(&index)?;
		checked(repository.git(Some(&index)).args(["add", "-A"]))?;
		let tree = checked(repository.git(Some(&index)).arg("write-tree"))?;
		let tree = String::from_utf8_lossy(&tree).trim().to_owned();
		Ok(SafetyCopy {
			repository,
			index,
			tree,
		})
	}

	/// Puts back the files that are gone. Others may have been edited by
	/// somebody meanwhile, so for these it only says where the copy is.
	fn put_back(&self) -> Option<String> {
		let git = |args: &[&str]| self.repository.git(Some(&self.index)).args(args).output();
		let _ = git(&["checkout-index", "-a", "-q"]);
		let differs = git(&["diff", "--quiet"]).is_ok_and(|out| out.status.code() == Some(1));
		differs.then(|| {
			format!(
				"Files changed while the commit ran. To get one back as it was: git restore --source={} -- <file>",
				self.tree
			)
		})
	}
}

/// A branch made for a commit.
struct NewBranch<'a> {
	index: &'a Index<'a>,
	reference: String,
	/// The branch it was made from, if it was one.
	before: Option<String>,
}

impl<'a> NewBranch<'a> {
	/// Makes it and goes there. Not with `git switch`, which needs the lock
	/// that is held; the files stay the same anyway.
	fn make(index: &'a Index<'a>, name: &str) -> MoonResult<NewBranch<'a>> {
		let repository = index.repository;
		let says = repository.text(&["check-ref-format", "--branch", name]);
		if !says.is_ok_and(|says| says.trim_end() == name) {
			return Err(MoonError::invalid(format!("{name:?} is not a valid git branch name")));
		}
		let reference = format!("refs/heads/{name}");
		if repository.resolve(&reference)?.is_some() {
			return Err(MoonError::invalid(format!("A branch named {name} already exists.")));
		}
		let before = repository.text(&["symbolic-ref", "-q", "HEAD"]).ok();
		let before = before.map(|before| before.trim().to_owned());
		if index.has_head {
			let none = "0".repeat(index.from.len());
			repository.text(&["update-ref", &reference, &index.from, &none])?;
		}
		let branch = NewBranch {
			index,
			reference,
			before,
		};
		// `git switch -` reads this.
		let short = |name: &str| name.trim_start_matches("refs/heads/").to_owned();
		let left = branch.before.as_deref().map_or(index.from.clone(), short);
		let note = format!("checkout: moving from {left} to {name}");
		if let Err(err) = repository.text(&["symbolic-ref", "-m", &note, "HEAD", &branch.reference]) {
			branch.take_back();
			return Err(err);
		}
		Ok(branch)
	}

	/// Goes back and removes it, unless somebody committed there.
	fn take_back(&self) {
		let (repository, from) = (self.index.repository, self.index.from.as_str());
		let now = repository.resolve(&self.reference).ok().flatten();
		if self.index.has_head && now.as_deref() != Some(from) {
			return;
		}
		// An agent may have gone on to a branch of its own.
		let is_here = repository
			.text(&["symbolic-ref", "-q", "HEAD"])
			.is_ok_and(|here| here.trim() == self.reference);
		let back = match &self.before {
			_ if !is_here => Ok(String::new()),
			Some(before) => repository.text(&["symbolic-ref", "HEAD", before]),
			None => repository.text(&["update-ref", "--no-deref", "HEAD", from]),
		};
		let gone = back.and_then(|_| match self.index.has_head {
			true => repository.text(&["update-ref", "-d", &self.reference, from]),
			false => Ok(String::new()),
		});
		if let Err(err) = gone {
			tracing::warn!(branch = %self.reference, error = %err, "could not take back a new branch");
		}
	}
}

/// The texts a review of `path` compares.
pub(super) fn review(root: &Utf8Path, target: &ShellTarget, path: &str) -> MoonResult<GitReviewText> {
	let pick = GitPick {
		path: path.to_owned(),
		partial: None,
	};
	with_selection(&Repository::of(root, target)?, &[pick], |index| {
		Ok(index.texts(path)?.0)
	})
}

/// The files whose staged version committing `paths` would drop, although it
/// is neither the last commit's nor the one on disk. It may be the only copy of
/// an edit.
pub(super) fn staged_apart(root: &Utf8Path, target: &ShellTarget, paths: &[&str]) -> MoonResult<Vec<String>> {
	let repository = Repository::of(root, target)?;
	let (from, _) = start_of(&repository)?;
	let (staged, changed) = (repository.staged_since(&from)?, repository.unstaged()?);
	let picked: HashSet<&str> = paths.iter().copied().collect();
	// A new file at the place of a folder pushes out what is staged in there.
	let pushed_out = |path: &str| {
		let mut folders = path.match_indices('/').map(|(at, _)| &path[..at]);
		folders.any(|folder| picked.contains(folder) && !staged.contains(folder))
	};
	let is_apart = |path: &&String| match picked.contains(path.as_str()) {
		true => changed.contains(*path),
		false => pushed_out(path),
	};
	let mut apart: Vec<String> = staged.iter().filter(is_apart).cloned().collect();
	apart.sort_unstable();
	Ok(apart)
}

/// What to commit, and how.
pub(super) struct Wanted<'a> {
	pub message: &'a str,
	/// Replace the last commit, if `HEAD` still is this.
	pub amend: Option<&'a GitHead>,
	pub picks: &'a [GitPick],
	/// The user's yes to losing what [`staged_apart`] lists.
	pub replace_staged: bool,
	/// Commit on a branch of this name, made for it.
	pub new_branch: Option<&'a str>,
}

pub(super) fn commit(root: &Utf8Path, target: &ShellTarget, wanted: &Wanted<'_>) -> MoonResult<GitCommitResult> {
	let Wanted {
		message, amend, picks, ..
	} = *wanted;
	if amend.is_none() && (message.is_empty() || picks.is_empty()) {
		return Err(MoonError::invalid("Select changes and enter a commit message."));
	}
	// Refused before a branch is made: an amend rewrites the one it is on.
	if amend.is_some() && wanted.new_branch.is_some() {
		return Err(MoonError::invalid("An amend cannot be made on a new branch."));
	}
	let repository = Repository::of(root, target)?;
	let shared = SharedIndex::lock(&repository)?;
	let paths: Vec<&str> = picks.iter().map(|pick| pick.path.as_str()).collect();
	if !wanted.replace_staged && !staged_apart(root, target, &paths)?.is_empty() {
		return Err(MoonError::invalid(
			"A selected file has a staged version of its own. Confirm replacing it to commit.",
		));
	}
	with_selection(&repository, picks, |index| {
		// Without one, as when a file can't be read, the commit goes on.
		let copy = match repository.has_commit_hooks().unwrap_or(true) {
			true => SafetyCopy::take(&shared, &repository, format!("{}-all", index.path)).ok(),
			false => None,
		};
		let here = || repository.text(&["symbolic-ref", "-q", "HEAD"]).unwrap_or_default();
		let branch = wanted.new_branch.map(|name| NewBranch::make(index, name)).transpose()?;
		let branch_before = here();
		// Looked at under the index lock, and last, to leave others the least time.
		if let Some(expected) = amend {
			if !is_amend_target(expected, head_of(&repository)?.as_ref(), &index.from) {
				return Err(MoonError::invalid(
					"The branch or commit changed since Amend was chosen. Nothing was rewritten. Choose Normal, then Amend, to amend the current commit.",
				));
			}
		}
		let made = index.commit(message, amend.is_some()).map_err(|err| {
			if let Some(branch) = &branch {
				branch.take_back();
			}
			match copy.as_ref().and_then(SafetyCopy::put_back) {
				Some(note) => MoonError::io(format!("{err}\n\n{note}")),
				None => err,
			}
		})?;
		// The commit is made. What goes wrong from here on is no failure of it.
		let always = paths.iter().copied().collect();
		let mut warnings = Vec::new();
		if let Some(others) = repository.committed_besides(&always, &index.from, &made) {
			warnings.push(format!("Committed, with files a hook added: {others}."));
		}
		if here() != branch_before {
			warnings.push("Committed, but on another branch: it was switched meanwhile.".to_owned());
		}
		if let Err(err) = shared.bring(&index.from, &made, &always) {
			warnings.push(format!(
				"Committed, but the staged files could not be brought up to date: {err}"
			));
		}
		let log = repository.text(&["log", "-1", "--format=%h%n%s", &made]);
		let log = log.unwrap_or_else(|_| format!("{}\n{message}", &made[..7]));
		let mut lines = log.lines();
		Ok(GitCommitResult {
			short_sha: lines.next().unwrap_or_default().into(),
			summary: lines.next().unwrap_or_default().into(),
			warning: (!warnings.is_empty()).then(|| warnings.join(" ")),
		})
	})
}

/// Whether `HEAD` is still the chosen commit, and so is the one the private
/// index was built from.
fn is_amend_target(expected: &GitHead, head: Option<&GitHead>, built_from: &str) -> bool {
	head == Some(expected) && expected.sha == built_from
}

fn head_of(repository: &Repository<'_>) -> MoonResult<Option<GitHead>> {
	let Some(sha) = repository.resolve("HEAD^{commit}")? else {
		return Ok(None);
	};
	// Fails on a detached HEAD.
	let branch = repository.text(&["symbolic-ref", "-q", "HEAD"]).unwrap_or_default();
	Ok(Some(GitHead {
		branch: branch.trim().to_owned(),
		sha,
	}))
}

/// The last commit and its message, or `None` before the first one.
pub(super) fn head_commit(root: &Utf8Path, target: &ShellTarget) -> MoonResult<Option<GitHeadCommit>> {
	let repository = Repository::of(root, target)?;
	let Some(head) = head_of(&repository)? else {
		return Ok(None);
	};
	// By ID, so the message belongs to the commit named even if HEAD moves.
	let message = repository.text(&["log", "-1", "--format=%B", &head.sha])?;
	Ok(Some(GitHeadCommit {
		head,
		message: message.trim_end_matches('\n').to_owned(),
	}))
}

/// The selection as a diff, for a message suggestion or the chat.
pub(super) fn patch(root: &Utf8Path, target: &ShellTarget, picks: &[GitPick]) -> MoonResult<String> {
	with_selection(&Repository::of(root, target)?, picks, |index| {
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
	repository: &Repository<'_>,
	picks: &[GitPick],
	run: impl FnOnce(&Index<'_>) -> MoonResult<T>,
) -> MoonResult<T> {
	let status = classify_via_git_status(repository.target, repository.root)
		.ok_or_else(|| MoonError::io("Cannot read Git status"))?;
	let candidates: HashSet<_> = status
		.iter()
		.filter(|entry| !matches!(entry.status, GitFileStatus::Ignored | GitFileStatus::Conflicted))
		.map(|entry| entry.path.as_str())
		.collect();
	let paths: Vec<_> = picks.iter().map(|pick| pick.path.as_str()).collect();
	if paths.iter().any(|path| !candidates.contains(path)) {
		return Err(MoonError::invalid("Git changes have moved. Refresh before committing."));
	}
	let is_merging = repository.resolve("MERGE_HEAD")?.is_some();
	if is_merging || !repository.text(&["ls-files", "-u"])?.is_empty() {
		return Err(MoonError::invalid("Finish the merge before selecting changes."));
	}
	let (from, has_head) = start_of(repository)?;
	let place = PrivatePlace::new(repository)?;
	let index = Index {
		repository,
		path: place.index(),
		from,
		has_head,
	};
	checked(index.git().args(["read-tree", &index.from]))?;
	if !paths.is_empty() {
		index.take(&paths)?;
		picks.iter().try_for_each(|pick| index.partial(pick))?;
	}
	index.hide_the_hidden()?;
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
			let files = [format!("{folder}/index"), format!("{folder}/index-all")];
			let _ = Command::new("docker")
				.args(["exec", name, "rm", "-f", "--"])
				.args(files)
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
	let shared = SharedIndex::lock(&repository)?;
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
	shared
		.bring(&head, parent, &HashSet::new())
		.map_err(|err| MoonError::io(format!("Undone, but its changes are still staged: {err}")))
}

#[cfg(test)]
mod tests;
