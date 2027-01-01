//! Worktree-backed coder sessions (ADR 0029): host↔container path
//! mapping.
//!
//! A worktree-backed session checks its branch out into a directory
//! **inside the parent repo** at `<parent>/.worktrees/<branch-slug>`,
//! with `--relative-paths` git links (git >= 2.48). Because it rides
//! inside the parent repo's existing bind mount, the same checkout is
//! reachable inside the dev container at the parent's container mount
//! plus the same relative tail — no separate mount, no `git worktree
//! repair`, and host git keeps working when the container is down.
//! This module maps a worktree's host path to its in-container path.
//!
//! See [`specs/coder.md` § Worktree sessions](../../../specs/coder.md).

use camino::{Utf8Path, Utf8PathBuf};
use moon_protocol::{MoonError, MoonResult};

use crate::removed_branches::REMOVED_REFS;

/// Directory name, under the parent repo, that holds its worktrees.
/// Added to the parent's `.git/info/exclude` so it never shows up in
/// the parent's `git status`.
pub const WORKTREES_DIR_NAME: &str = ".worktrees";

/// Root every bound folder's bind mount lives under in the dev
/// container (`/workspace/<folder-basename>`).
const CONTAINER_MOUNT_ROOT: &str = "/workspace";

/// `<worktrees_dir>/<slug>`, or the first free `<slug>-2`, `<slug>-3`,
/// … when that directory already exists. The slug derives from the
/// branch name, but a checkout can be switched to another branch in
/// place, leaving the derived directory occupied by a different branch;
/// re-checking out the original branch must still find a home.
pub fn free_worktree_dir(worktrees_dir: &Utf8Path, slug: &str) -> Utf8PathBuf {
	let first = worktrees_dir.join(slug);
	if !first.exists() {
		return first;
	}
	(2u32..)
		.map(|n| worktrees_dir.join(format!("{slug}-{n}")))
		.find(|candidate| !candidate.exists())
		.unwrap_or(first)
}

/// Map a worktree's absolute **host** path to its in-container path.
/// The worktree lives at `<parent>/.worktrees/<rel>`; the parent repo
/// is bind-mounted at `/workspace/<parent-basename>`, so the worktree
/// is at `/workspace/<parent-basename>/<tail>` where `<tail>` is the
/// worktree's path relative to the parent. Returns `None` when
/// `worktree_host` isn't under `parent_host` (caller falls back to
/// host execution) or the parent has no basename.
pub fn worktree_container_path(parent_host: &Utf8Path, worktree_host: &Utf8Path) -> Option<Utf8PathBuf> {
	let tail = worktree_host.strip_prefix(parent_host).ok()?;
	let parent_basename = parent_host.file_name()?;
	let mount = format!("{CONTAINER_MOUNT_ROOT}/{parent_basename}");
	Some(crate::slashes::in_container(Utf8Path::new(&mount), tail))
}

/// Inverse of [`worktree_container_path`]: a **container-shaped**
/// absolute path (`/workspace/<parent-basename>/<tail>`) back to its
/// host equivalent under `parent_host`. Identity when `path` is
/// already host-shaped (anything not under `/workspace/<basename>`).
///
/// Needed when a process *inside* the dev container wrote an absolute
/// path git later reports to the host — concretely, an agent running
/// `git worktree add` from the `bash` tool without
/// `--relative-paths`, which burns `/workspace/…` into the worktree's
/// git links (see [`repair_absolute_worktree_links`]).
pub fn container_path_to_host(path: &Utf8Path, parent_host: &Utf8Path) -> Utf8PathBuf {
	let Some(basename) = parent_host.file_name() else {
		return path.to_path_buf();
	};
	let mount = Utf8Path::new(CONTAINER_MOUNT_ROOT).join(basename);
	match path.strip_prefix(&mount) {
		Ok(tail) => parent_host.join(tail),
		Err(_) => path.to_path_buf(),
	}
}

/// The host path whose bind mount a folder rides in the dev
/// container: a worktree folder rides its **parent's** mount
/// (ADR 0029), everything else rides its own. This is the path to
/// check against the container's mounted-folder set when deciding
/// host-vs-container routing for a folder's subprocesses.
pub fn effective_mount_root(folder: &moon_protocol::workspace::WorkspaceFolder) -> &str {
	match &folder.origin {
		moon_protocol::workspace::FolderOrigin::Worktree { parent_path, .. } => parent_path,
		_ => &folder.path,
	}
}

/// Rewrite a worktree's two git link files when they carry an
/// **absolute path into the parent repo** — either spelling of it:
///
/// - the dev-container mount (`/workspace/<parent-basename>/…`): an
///   agent ran `git worktree add` inside the container without
///   `--relative-paths` (ADR 0080) — unresolvable on the host;
/// - the parent's host path (`<parent_host>/…`): a `git worktree add`
///   run on the host outside moon-ide (a shell, another tool) —
///   unresolvable **inside the container**, so container-side git
///   (`worktree remove` when the workspace runs there) reports "is
///   not a working tree" (ADR 0086).
///
/// Both links are rewritten to the relative form `--relative-paths`
/// would have written, after which git resolves the worktree from
/// either side of the bind mount:
///
/// - `<worktree>/.git` — the `gitdir:` pointer to the metadata dir
///   (`../../.git/worktrees/<name>`),
/// - `<parent>/.git/worktrees/<name>/gitdir` — the back-pointer to
///   the checkout (`../../../.worktrees/<name>/.git`).
///
/// A link naming anything outside the parent repo (a foreign mount,
/// an unrelated host path) is left alone: it may be valid, and
/// rewriting a link we can't place would corrupt it. Missing files
/// (mid-removal) are skipped, matching the liveness checks callers
/// already do. Returns `true` when something was repaired.
pub fn repair_absolute_worktree_links(worktree_host: &Utf8Path, parent_host: &Utf8Path) -> MoonResult<bool> {
	let Some(base) = parent_host.file_name() else {
		return Ok(false);
	};
	let prefixes = [
		format!("{CONTAINER_MOUNT_ROOT}/{base}"),
		parent_host.as_str().trim_end_matches('/').to_string(),
	];
	// The path tail after whichever placeable prefix `target` starts
	// with — `/.git/worktrees/<name>` etc. Requires a `/` boundary so
	// `<parent>-other/…` never matches `<parent>`.
	let placeable_tail = |target: &str| -> Option<String> {
		prefixes.iter().find_map(|prefix| {
			target
				.strip_prefix(prefix.as_str())
				.filter(|rest| rest.starts_with('/'))
				.map(str::to_string)
		})
	};
	let mut repaired = false;

	// Forward link: `<worktree>/.git` → metadata dir.
	let link = worktree_host.join(".git");
	if let Ok(content) = std::fs::read_to_string(&link) {
		if let Some(target) = content.trim().strip_prefix("gitdir:").map(str::trim) {
			if let Some(gitdir) = placeable_tail(target) {
				// `<prefix>/.git/worktrees/<name>` → relative from the
				// checkout: up past the worktree name and `.worktrees/`.
				let rel = format!("gitdir: ../..{gitdir}\n");
				std::fs::write(&link, rel)?;
				repaired = true;
			}
		}
	}

	// Back link: `<parent>/.git/worktrees/<name>/gitdir` → checkout's
	// `.git` file. Resolve the (possibly already-repaired) forward
	// link to find the metadata dir rather than re-deriving the name.
	let Ok(content) = std::fs::read_to_string(&link) else {
		return Ok(repaired);
	};
	let Some(target) = content.trim().strip_prefix("gitdir:").map(str::trim) else {
		return Ok(repaired);
	};
	let metadata_dir = if Utf8Path::new(target).is_absolute() {
		Utf8PathBuf::from(target)
	} else {
		let Some(abs) = path_absolutize(worktree_host, target) else {
			return Ok(repaired);
		};
		abs
	};
	if let Ok(back) = std::fs::read_to_string(metadata_dir.join("gitdir")) {
		if let Some(checkout) = placeable_tail(back.trim()) {
			// `<prefix>/.worktrees/<name>/.git` → relative from the
			// metadata dir: up past `<name>`, `worktrees/`, `.git/`.
			let rel = format!("../../..{checkout}\n");
			std::fs::write(metadata_dir.join("gitdir"), rel)?;
			repaired = true;
		}
	}
	Ok(repaired)
}

/// Join a relative path onto `base`, collapsing `..` / `.`
/// components textually. The git links git writes are pure relative
/// (`../..` chains), but after our rewrite the forward link is read
/// back to locate the metadata dir — resolve it without hitting the
/// filesystem (the targets may not exist mid-repair).
fn path_absolutize(base: &Utf8Path, rel: &str) -> Option<Utf8PathBuf> {
	let mut out = base.to_path_buf();
	for comp in Utf8Path::new(rel).components() {
		match comp {
			camino::Utf8Component::CurDir => {}
			camino::Utf8Component::ParentDir => {
				if !out.pop() {
					return None;
				}
			}
			camino::Utf8Component::Normal(s) => out.push(s),
			// Root / prefix inside a `gitdir:` target means it was
			// absolute all along — caller handles that case.
			_ => return None,
		}
	}
	Some(out)
}

/// Liveness of a worktree checkout on disk. Host-side test — valid
/// under either shell target, since worktrees live under
/// `<parent>/.worktrees/<slug>` and ride the parent's bind mount
/// (ADR 0029).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutState {
	/// `<path>/.git` exists — a valid linked-worktree checkout.
	Live,
	/// Nothing meaningful left on disk: the directory is missing or
	/// empty. Safe to forget silently (ADR 0044).
	Gone,
	/// The directory still has files but no `.git` link — an
	/// out-of-band removal left ignored/untracked leftovers behind
	/// (`node_modules`, build output). git refuses `worktree remove`
	/// on these with "is not a working tree" whatever the flags, so
	/// discarding has to move the leftovers away itself (ADR 0068).
	StaleLeftovers,
}

/// Classify a worktree checkout's on-disk state. See [`CheckoutState`].
pub fn checkout_state(path: &Utf8Path) -> CheckoutState {
	if path.join(".git").exists() {
		return CheckoutState::Live;
	}
	let has_leftovers = std::fs::read_dir(path)
		.map(|mut entries| entries.next().is_some())
		.unwrap_or(false);
	if has_leftovers {
		return CheckoutState::StaleLeftovers;
	}
	CheckoutState::Gone
}

/// Discard a worktree checkout idempotently (ADR 0044 / ADR 0068).
/// Shared by the UI's discard and merge commands and the coordinator's
/// `land_worker` / `close_worker` tools so both sides agree on what
/// "gone" means. A folder with anything in it goes to the trash, never
/// away for good; when the trash fails, it stays and git still knows it.
///
/// - [`CheckoutState::Live`] → refused without `force` when it has
///   changed or new files or submodule repositories. Commits only its
///   own history reaches are saved first.
/// - [`CheckoutState::Gone`] → an empty husk directory is removed.
/// - [`CheckoutState::StaleLeftovers`] → refused without `force`
///   (the leftovers may be files the user wants).
///
/// git then forgets the worktree (best-effort; stale metadata would
/// refuse a later `git worktree add` at the same path, ADR 0042).
///
/// `remove_path` is the path handed to git (the caller may have
/// translated it for a container target); `host_path` is the host
/// path used for the on-disk tests. `move_to_trash` moves `host_path`
/// and is only awaited when there is something to move.
pub async fn discard_checkout(
	host: &dyn crate::host::WorkspaceHost,
	host_path: &Utf8Path,
	remove_path: &Utf8Path,
	force: bool,
	move_to_trash: impl std::future::Future<Output = MoonResult<()>>,
) -> MoonResult<()> {
	match checkout_state(host_path) {
		CheckoutState::Live => {
			let checkout = host_path.to_owned();
			tokio::task::spawn_blocking(move || prepare_for_trash(&checkout, force))
				.await
				.map_err(|e| MoonError::Internal(format!("discard_checkout join error: {e}")))??;
			move_to_trash.await?;
		}
		CheckoutState::StaleLeftovers if !force => {
			return Err(MoonError::invalid(format!(
				"{host_path} is no longer a git worktree, but leftover files (ignored build output, node_modules, …) remain — discarding will move them to the trash"
			)));
		}
		CheckoutState::StaleLeftovers => move_to_trash.await?,
		CheckoutState::Gone => {
			// Takes an empty directory only; there may be none.
			let _ = std::fs::remove_dir(host_path);
		}
	}
	// After the move: git only forgets a folder that is not there.
	if let Err(err) = host.git_worktree_forget(remove_path).await {
		// Housekeeping, not a gate: the caller still unbinds the folder.
		tracing::warn!(error = %err, worktree = %host_path, "could not forget an already-removed checkout");
	}
	Ok(())
}

/// Refuses what must not go to the trash unasked, and saves what git would
/// lose once the folder is there.
fn prepare_for_trash(checkout: &Utf8Path, force: bool) -> MoonResult<()> {
	// Absolute links would stop git from reading the checkout on this side (ADR 0086).
	let project = checkout
		.ancestors()
		.find(|dir| dir.file_name() == Some(WORKTREES_DIR_NAME))
		.and_then(Utf8Path::parent);
	if let Some(project) = project {
		if let Err(err) = repair_absolute_worktree_links(checkout, project) {
			tracing::warn!(error = %err, worktree = %checkout, "could not normalise worktree links before discard");
		}
	}
	require_linked_worktree(checkout)?;
	let label = current_branch(checkout)
		.or_else(|| checkout.file_name().map(str::to_owned))
		.unwrap_or_else(|| "worktree".to_owned());
	// With `force`, changes go to the trash and submodule repositories are lost.
	if force {
		return save_loose_commits(checkout, &label);
	}
	// First: a commit in a submodule also shows as a changed file, which would hide this.
	refuse_own_submodules(checkout)?;
	let changed = changed_files(checkout)?;
	if changed > 0 {
		return Err(MoonError::invalid(format!(
			"{checkout} has {changed} changed or new file(s)"
		)));
	}
	save_loose_commits(checkout, &label)
}

/// What a linked worktree holds that may exist only on this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsaved {
	/// `None` while HEAD is detached.
	pub branch: Option<String>,
	pub head: String,
	/// Files that differ from HEAD or are new. Ignored files don't count.
	pub changed: usize,
	/// Whether a remote has `pushed_branch`, as far as the last push or fetch knows.
	pub is_on_remote: bool,
	/// Commits of HEAD that neither a remote's `pushed_branch` nor `pushed_head` has.
	/// For a branch that is on no remote, that is its whole history.
	pub unpushed: usize,
}

impl Unsaved {
	pub fn is_clean(&self) -> bool {
		self.changed == 0 && self.unpushed == 0
	}
}

/// Reads what `checkout` has not pushed to `pushed_branch`. Every git failure is
/// an error: a caller that removes folders must never read one as "nothing there".
/// `pushed_head` is a commit the remote had before, for a branch it deleted since.
pub fn unsaved_work(checkout: &Utf8Path, pushed_branch: &str, pushed_head: Option<&str>) -> MoonResult<Unsaved> {
	require_linked_worktree(checkout)?;
	let changed = changed_files(checkout)?;
	let head = git_out(checkout, &["rev-parse", "--verify", "HEAD"])?.trim().to_owned();
	let on_remote = remote_refs_of(checkout, pushed_branch)?;
	let mut args = vec!["rev-list", "--count", "HEAD", "--not"];
	args.extend(on_remote.iter().map(String::as_str));
	// A commit that git has pruned since is not an exclusion any more.
	args.extend(pushed_head.filter(|sha| git_out(checkout, &["cat-file", "-e", sha]).is_ok()));
	let unpushed = git_out(checkout, &args)?
		.trim()
		.parse()
		.map_err(|err| MoonError::Internal(format!("git rev-list gave no count: {err}")))?;
	Ok(Unsaved {
		branch: current_branch(checkout),
		head,
		changed,
		is_on_remote: !on_remote.is_empty(),
		unpushed,
	})
}

/// Without its own `.git` link, git would answer for the repository around it.
fn require_linked_worktree(checkout: &Utf8Path) -> MoonResult<()> {
	if !checkout.join(".git").is_file() {
		return Err(MoonError::invalid(format!("{checkout} is not a linked git worktree")));
	}
	Ok(())
}

/// How many files differ from HEAD or are new. Ignored files don't count.
fn changed_files(checkout: &Utf8Path) -> MoonResult<usize> {
	let status = git_out(
		checkout,
		&[
			"--no-optional-locks",
			"status",
			"--porcelain",
			"-z",
			"--no-renames",
			"--untracked-files=all",
			"--ignore-submodules=none",
		],
	)?;
	Ok(status.split('\0').filter(|entry| !entry.is_empty()).count())
}

/// The commit a remote has for `branch`, as the last push or fetch left it. `None`
/// when no remote has the branch, or the local branch holds commits it lacks.
pub fn pushed_commit(project: &Utf8Path, branch: &str) -> MoonResult<Option<String>> {
	let mut refs = remote_refs_of(project, branch)?;
	// `origin` is where work is pushed to; another remote only mirrors it.
	refs.sort_by_key(|name| !name.starts_with("refs/remotes/origin/"));
	let Some(pushed) = refs.first() else {
		return Ok(None);
	};
	let local = format!("refs/heads/{branch}");
	if git_out(project, &["rev-parse", "--verify", "--quiet", &local]).is_ok() {
		let range = format!("{pushed}..{local}");
		if git_out(project, &["rev-list", "--count", &range])?.trim() != "0" {
			return Ok(None);
		}
	}
	Ok(Some(
		git_out(project, &["rev-parse", "--verify", pushed])?.trim().to_owned(),
	))
}

/// Whether a checkout made on `commit` without a branch is still as it was made:
/// still on that commit, with no changed or new file.
pub fn is_untouched(checkout: &Utf8Path, commit: &str) -> MoonResult<bool> {
	let unsaved = unsaved_work(checkout, "", Some(commit))?;
	Ok(unsaved.changed == 0 && unsaved.head == commit)
}

/// Saves what `git worktree prune` would delete for good once the folder is gone:
/// commits only its own HEAD history reaches get a ref under `refs/rook/kept/`.
/// An error means the folder must stay.
pub fn save_from_prune(checkout: &Utf8Path, label: &str) -> MoonResult<()> {
	require_linked_worktree(checkout)?;
	refuse_own_submodules(checkout)?;
	save_loose_commits(checkout, label)
}

/// Where saved commits are, as `<unix seconds>/<label>/<commit>` below it.
const KEPT_REFS: &str = "refs/rook/kept/";

/// Gives commits only the folder's HEAD history reaches a ref of their own.
fn save_loose_commits(checkout: &Utf8Path, label: &str) -> MoonResult<()> {
	let history = head_history(checkout)?;
	if history.is_empty() {
		return Ok(());
	}
	let seen: Vec<&str> = history.iter().map(String::as_str).collect();
	// A commit git has dropped since can't be saved any more.
	let mut args = vec!["rev-list", "--ignore-missing"];
	args.extend(&seen);
	// Not what Rook saved before: that expires sooner than this folder in the trash.
	args.extend(["--not", "--branches", "--tags", "--remotes"]);
	let unreached = git_out(checkout, &args)?;
	let unreached: std::collections::HashSet<&str> = unreached.lines().collect();
	let now = crate::trashed::now();
	for commit in seen.into_iter().filter(|commit| unreached.contains(commit)) {
		let kept = format!("{KEPT_REFS}{now}/{label}/{commit}");
		git_out(checkout, &["update-ref", &kept, commit])?;
	}
	Ok(())
}

/// Drops the saved commits and removed branches of `project` that are 7 days old at `now`.
pub fn drop_expired_refs(project: &Utf8Path, now: i64) -> MoonResult<()> {
	// Without its own `.git`, git would answer for a repository around the folder.
	if !project.join(".git").exists() {
		return Ok(());
	}
	for prefix in [KEPT_REFS, REMOVED_REFS] {
		drop_expired_under(project, prefix, now)?;
	}
	Ok(())
}

fn drop_expired_under(project: &Utf8Path, prefix: &str, now: i64) -> MoonResult<()> {
	let listed = git_out(project, &["for-each-ref", "--format=%(objectname) %(refname)", prefix])?;
	let expired = listed
		.lines()
		.filter_map(|line| line.split_once(' '))
		.filter(|(_, name)| {
			saved_at(name, prefix).is_some_and(|saved| now.saturating_sub(saved) >= crate::trashed::KEEP_SECONDS)
		});
	for (commit, name) in expired {
		// Only the ref itself, and only while it still holds that commit.
		if let Err(err) = git_out(project, &["update-ref", "--no-deref", "-d", name, commit]) {
			tracing::warn!(error = %err, project = %project, "could not drop an expired ref");
		}
	}
	Ok(())
}

/// When a ref below `prefix` was made, if its name says so.
pub(crate) fn saved_at(name: &str, prefix: &str) -> Option<i64> {
	let (time, _) = name.strip_prefix(prefix)?.split_once('/')?;
	// A branch can be named as a number, but hardly with ten digits.
	let is_time = time.len() >= 10 && time.bytes().all(|byte| byte.is_ascii_digit());
	is_time.then(|| time.parse().ok()).flatten()
}

/// Every commit the folder's HEAD has been on.
fn head_history(checkout: &Utf8Path) -> MoonResult<std::collections::BTreeSet<String>> {
	// Git refuses this while HEAD is on a branch without commits; the file still has them.
	if let Ok(history) = git_out(checkout, &["log", "-g", "--format=%H", "HEAD", "--"]) {
		return Ok(history.lines().map(str::to_owned).collect());
	}
	let git_dir = git_out(checkout, &["rev-parse", "--absolute-git-dir"])?;
	let log = Utf8Path::new(git_dir.trim()).join("logs/HEAD");
	let text = match std::fs::read(&log) {
		Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
		Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
		Err(err) => return Err(MoonError::IoError(format!("{log} could not be read: {err}"))),
	};
	// Each line starts with the commit before and the commit after.
	let commits = text.lines().filter_map(|line| line.split(' ').nth(1));
	let commits = commits.filter(|commit| commit.chars().any(|digit| digit != '0'));
	Ok(commits.map(str::to_owned).collect())
}

/// A submodule checked out in a linked worktree has its repository in that
/// worktree's git directory, with commits and stashes nothing else may hold.
pub fn refuse_own_submodules(checkout: &Utf8Path) -> MoonResult<()> {
	let git_dir = git_out(checkout, &["rev-parse", "--absolute-git-dir"])?;
	let modules = Utf8Path::new(git_dir.trim()).join("modules");
	let mut entries = match std::fs::read_dir(&modules) {
		Ok(entries) => entries,
		Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
		Err(err) => return Err(MoonError::IoError(format!("{modules} could not be read: {err}"))),
	};
	match entries.next() {
		None => Ok(()),
		Some(_) => Err(MoonError::invalid(
			"it has submodule repositories that the trash would not keep".to_owned(),
		)),
	}
}

/// The branch checked out at `path`, or `None` when HEAD is detached or git can't say.
pub fn current_branch(path: &Utf8Path) -> Option<String> {
	let name = git_out(path, &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok()?;
	Some(name.trim().to_owned()).filter(|name| !name.is_empty())
}

/// The remote-tracking refs that hold `branch`.
fn remote_refs_of(checkout: &Utf8Path, branch: &str) -> MoonResult<Vec<String>> {
	let remotes = git_out(checkout, &["remote"])?;
	let wanted = remotes.lines().map(|remote| format!("refs/remotes/{remote}/{branch}"));
	Ok(
		wanted
			.filter(|name| git_out(checkout, &["rev-parse", "--verify", "--quiet", name]).is_ok())
			.collect(),
	)
}

pub(crate) fn git_out(path: &Utf8Path, args: &[&str]) -> MoonResult<String> {
	let out = crate::git::command()
		.arg("-C")
		.arg(path.as_std_path())
		.args(args)
		.output()
		.map_err(|err| MoonError::IoError(format!("git failed to launch: {err}")))?;
	if !out.status.success() {
		let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
		return Err(MoonError::IoError(format!("git {} failed: {stderr}", args.join(" "))));
	}
	Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A repository with a bare remote and a linked worktree on branch `work`.
	struct Repo {
		_dir: tempfile::TempDir,
		main: Utf8PathBuf,
		work: Utf8PathBuf,
	}

	fn git(path: &Utf8Path, args: &[&str]) {
		let identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
		git_out(path, &[&identity[..], args].concat()).unwrap();
	}

	fn commit(path: &Utf8Path, file: &str) {
		std::fs::write(path.join(file), file).unwrap();
		git(path, &["add", file]);
		git(path, &["commit", "-qm", file]);
	}

	fn repo() -> Repo {
		let dir = tempfile::TempDir::new().unwrap();
		let root = Utf8Path::from_path(dir.path()).unwrap();
		let (main, remote) = (root.join("main"), root.join("remote.git"));
		std::fs::create_dir_all(&main).unwrap();
		git(root, &["init", "-q", "--bare", remote.as_str()]);
		git(&main, &["init", "-q", "-b", "main"]);
		commit(&main, "a");
		git(&main, &["remote", "add", "origin", remote.as_str()]);
		git(&main, &["push", "-q", "origin", "main"]);
		let work = main.join(".worktrees/work");
		git(
			&main,
			&[
				"worktree",
				"add",
				"-q",
				"--track",
				"-b",
				"work",
				work.as_str(),
				"origin/main",
			],
		);
		Repo { _dir: dir, main, work }
	}

	#[test]
	fn an_upstream_of_main_is_not_a_push_of_the_branch() {
		let repo = repo();
		commit(&repo.work, "b");
		let found = unsaved_work(&repo.work, "work", None).unwrap();
		assert_eq!((found.changed, found.unpushed, found.is_on_remote), (0, 2, false));
		assert_eq!(found.branch.as_deref(), Some("work"));
		git(&repo.work, &["push", "-q", "origin", "work"]);
		let found = unsaved_work(&repo.work, "work", None).unwrap();
		assert!(found.is_clean() && found.is_on_remote, "{found:?}");
	}

	#[test]
	fn new_and_changed_files_count_but_ignored_ones_do_not() {
		let repo = repo();
		std::fs::write(repo.work.join(".gitignore"), "built\n").unwrap();
		std::fs::write(repo.work.join("built"), "x").unwrap();
		std::fs::write(repo.work.join("a"), "changed").unwrap();
		assert_eq!(unsaved_work(&repo.work, "work", None).unwrap().changed, 2);
	}

	#[test]
	fn a_commit_the_remote_had_before_counts_as_pushed() {
		let repo = repo();
		commit(&repo.work, "b");
		git(&repo.work, &["push", "-q", "origin", "work"]);
		let head = unsaved_work(&repo.work, "work", None).unwrap().head;
		// Merged, and the branch deleted on the remote.
		git(&repo.work, &["push", "-q", "origin", "--delete", "work"]);
		assert_eq!(unsaved_work(&repo.work, "work", Some(&head)).unwrap().unpushed, 0);
		commit(&repo.work, "c");
		assert_eq!(unsaved_work(&repo.work, "work", Some(&head)).unwrap().unpushed, 1);
		let gone = "0000000000000000000000000000000000000000";
		assert_eq!(unsaved_work(&repo.work, "work", Some(gone)).unwrap().unpushed, 3);
	}

	#[test]
	fn a_git_failure_is_an_error_and_never_a_clean_tree() {
		let repo = repo();
		assert!(unsaved_work(&repo.main, "main", None).is_err(), "the main checkout");
		assert!(
			unsaved_work(&repo.main.join(".worktrees"), "main", None).is_err(),
			"no .git"
		);
		std::fs::write(repo.work.join(".git"), "gitdir: /nowhere\n").unwrap();
		assert!(unsaved_work(&repo.work, "work", None).is_err());
	}

	#[test]
	fn a_detached_head_has_no_branch() {
		let repo = repo();
		git(&repo.work, &["checkout", "-q", "--detach"]);
		assert_eq!(unsaved_work(&repo.work, "work", None).unwrap().branch, None);
	}

	#[test]
	fn the_pushed_commit_is_the_remotes_and_none_while_commits_wait() {
		let repo = repo();
		// Not on the remote yet.
		assert_eq!(pushed_commit(&repo.main, "work").unwrap(), None);
		commit(&repo.work, "b");
		git(&repo.work, &["push", "-q", "-u", "origin", "work"]);
		let pushed = unsaved_work(&repo.work, "work", None).unwrap().head;
		assert_eq!(pushed_commit(&repo.main, "work").unwrap(), Some(pushed.clone()));
		// A commit the remote lacks: what is there is not all the work.
		commit(&repo.work, "c");
		assert_eq!(pushed_commit(&repo.main, "work").unwrap(), None);
		// Without a local branch the remote's is all there is.
		git(&repo.main, &["worktree", "remove", "--force", repo.work.as_str()]);
		git(&repo.main, &["branch", "-qD", "work"]);
		assert_eq!(pushed_commit(&repo.main, "work").unwrap(), Some(pushed));
	}

	#[test]
	fn a_checkout_of_a_commit_is_untouched_until_it_changes_or_moves() {
		let repo = repo();
		let head = git_out(&repo.main, &["rev-parse", "HEAD"]).unwrap().trim().to_owned();
		let review = repo.main.join(".worktrees/review");
		git(
			&repo.main,
			&["worktree", "add", "-q", "--detach", review.as_str(), &head],
		);
		assert!(is_untouched(&review, &head).unwrap());
		std::fs::write(review.join("new"), "x").unwrap();
		assert!(!is_untouched(&review, &head).unwrap());
		git(&review, &["add", "new"]);
		git(&review, &["commit", "-qm", "new"]);
		assert!(!is_untouched(&review, &head).unwrap());
		assert!(
			is_untouched(&repo.main, &head).is_err(),
			"a main checkout is never judged"
		);
	}

	/// Whether `commit` outlives the folder, git's history and its clean-up.
	fn survives_the_folder(repo: &Repo, commit: &str) -> bool {
		if repo.work.exists() {
			std::fs::remove_dir_all(&repo.work).unwrap();
		}
		git(&repo.main, &["worktree", "prune"]);
		git(&repo.main, &["reflog", "expire", "--expire=now", "--all"]);
		git(&repo.main, &["gc", "-q", "--prune=now"]);
		git_out(&repo.main, &["cat-file", "-e", commit]).is_ok()
	}

	fn head_of(path: &Utf8Path) -> String {
		git_out(path, &["rev-parse", "HEAD"]).unwrap().trim().to_owned()
	}

	fn kept_refs(path: &Utf8Path) -> String {
		git_out(path, &["for-each-ref", "refs/rook/"]).unwrap()
	}

	#[test]
	fn a_commit_made_on_no_branch_is_kept_under_a_ref() {
		let repo = repo();
		git(&repo.work, &["checkout", "-q", "--detach"]);
		commit(&repo.work, "loose");
		let loose = head_of(&repo.work);
		git(&repo.work, &["checkout", "-q", "work"]);
		save_from_prune(&repo.work, "work").unwrap();
		assert!(survives_the_folder(&repo, &loose));
	}

	#[test]
	fn a_commit_an_amend_replaced_is_kept_and_nothing_else_gets_a_ref() {
		let repo = repo();
		commit(&repo.work, "b");
		save_from_prune(&repo.work, "work").unwrap();
		assert_eq!(kept_refs(&repo.work), "", "a branch reaches it all");
		let old = head_of(&repo.work);
		git(&repo.work, &["commit", "-q", "--amend", "-m", "again"]);
		save_from_prune(&repo.work, "work").unwrap();
		assert!(kept_refs(&repo.work).contains(&old));
		assert!(survives_the_folder(&repo, &old));
	}

	#[test]
	fn saved_commits_are_dropped_after_seven_days_and_odd_names_stay() {
		let repo = repo();
		let head = head_of(&repo.main);
		let now = crate::trashed::now();
		let day = 24 * 60 * 60;
		let old = format!("{KEPT_REFS}{}/moon/task/{head}", now - 8 * day);
		let new = format!("{KEPT_REFS}{}/moon/task/{head}", now - day);
		let odd = [format!("{KEPT_REFS}work/{head}"), format!("{KEPT_REFS}145/fix/{head}")];
		for name in [&old, &new, &odd[0], &odd[1]] {
			git(&repo.main, &["update-ref", name, &head]);
		}
		drop_expired_refs(&repo.main, now).unwrap();
		let left = kept_refs(&repo.main);
		assert!(!left.contains(&old), "{left}");
		assert!(
			left.contains(&new) && left.contains(&odd[0]) && left.contains(&odd[1]),
			"{left}"
		);
	}

	#[test]
	fn a_loose_commit_survives_until_its_ref_expires() {
		let repo = repo();
		commit(&repo.work, "b");
		let old = head_of(&repo.work);
		git(&repo.work, &["commit", "-q", "--amend", "-m", "again"]);
		save_from_prune(&repo.work, "moon/task").unwrap();
		// Each saving has 7 days of its own.
		save_from_prune(&repo.work, "other").unwrap();
		assert_eq!(kept_refs(&repo.work).lines().count(), 2);
		drop_expired_refs(&repo.main, crate::trashed::now()).unwrap();
		assert!(survives_the_folder(&repo, &old));
		let later = crate::trashed::now() + crate::trashed::KEEP_SECONDS;
		drop_expired_refs(&repo.main, later).unwrap();
		assert_eq!(kept_refs(&repo.main), "");
	}

	/// Commits a submodule `sub` in the worktree.
	fn add_submodule(repo: &Repo) {
		let other = repo.main.parent().unwrap().join("other");
		std::fs::create_dir(&other).unwrap();
		git(&other, &["init", "-q"]);
		commit(&other, "x");
		let add = ["submodule", "add", "-q", other.as_str(), "sub"];
		git(&repo.work, &[&["-c", "protocol.file.allow=always"][..], &add].concat());
		git(&repo.work, &["commit", "-qm", "sub"]);
	}

	#[test]
	fn a_folder_with_submodule_repositories_of_its_own_must_stay() {
		let repo = repo();
		add_submodule(&repo);
		// A commit only this folder's copy of the submodule holds.
		commit(&repo.work.join("sub"), "only-here");
		let refused = save_from_prune(&repo.work, "work").unwrap_err().to_string();
		assert!(refused.contains("submodule"), "{refused}");
	}

	#[test]
	fn what_cannot_be_checked_must_stay() {
		let repo = repo();
		assert!(save_from_prune(&repo.main, "main").is_err(), "the main checkout");
		std::fs::write(repo.work.join(".git"), "gitdir: /nowhere\n").unwrap();
		assert!(save_from_prune(&repo.work, "work").is_err());
	}

	/// Discards `work` with a temporary directory standing in for the trash,
	/// and returns where the folder ends up.
	async fn discard(repo: &Repo, force: bool, is_broken: bool) -> (MoonResult<()>, Utf8PathBuf) {
		let bin = repo.main.parent().unwrap().join("bin");
		std::fs::create_dir_all(&bin).unwrap();
		let to = bin.join("work");
		let (from, into) = (repo.work.clone(), to.clone());
		let trash = async move {
			if is_broken {
				return Err(MoonError::io("the trash is full"));
			}
			std::fs::rename(from, into).map_err(MoonError::io)
		};
		let host = crate::host::LocalHost::new(repo.main.clone());
		let done = discard_checkout(&host, &repo.work, &repo.work, force, trash).await;
		(done, to)
	}

	fn is_listed(repo: &Repo) -> bool {
		let listed = git_out(&repo.main, &["worktree", "list", "--porcelain"]).unwrap();
		listed.contains(".worktrees/work")
	}

	#[tokio::test]
	async fn a_discarded_clean_checkout_goes_to_the_trash_and_keeps_its_branch() {
		let repo = repo();
		let (done, trashed) = discard(&repo, false, false).await;
		done.unwrap();
		assert!(!repo.work.exists() && trashed.join("a").exists());
		assert!(!is_listed(&repo));
		assert!(git_out(&repo.main, &["rev-parse", "--verify", "refs/heads/work"]).is_ok());
	}

	#[tokio::test]
	async fn a_dirty_checkout_is_only_trashed_with_force() {
		let repo = repo();
		std::fs::write(repo.work.join("new"), "x").unwrap();
		let (done, _) = discard(&repo, false, false).await;
		let refused = done.unwrap_err().to_string();
		assert!(refused.contains("1 changed or new file(s)"), "{refused}");
		assert!(repo.work.join("new").exists() && is_listed(&repo));

		let (done, trashed) = discard(&repo, true, false).await;
		done.unwrap();
		assert!(!repo.work.exists() && trashed.join("new").exists());
		assert!(!is_listed(&repo));
	}

	#[tokio::test]
	async fn a_failing_trash_keeps_the_checkout() {
		let repo = repo();
		let (done, _) = discard(&repo, false, true).await;
		let failed = done.unwrap_err().to_string();
		assert!(failed.contains("the trash is full"), "{failed}");
		assert!(repo.work.join(".git").exists() && is_listed(&repo));
	}

	#[tokio::test]
	async fn submodule_repositories_are_only_trashed_with_force() {
		let repo = repo();
		add_submodule(&repo);
		// Makes the folder dirty too, and must still be named.
		commit(&repo.work.join("sub"), "only-here");

		let (done, _) = discard(&repo, false, false).await;
		let refused = done.unwrap_err().to_string();
		assert!(refused.contains("submodule"), "{refused}");
		assert!(repo.work.exists() && is_listed(&repo));

		let (done, trashed) = discard(&repo, true, false).await;
		done.unwrap();
		assert!(!repo.work.exists() && trashed.join("sub/x").exists());
		assert!(!is_listed(&repo));
	}

	#[tokio::test]
	async fn discarding_keeps_a_commit_made_on_no_branch() {
		for force in [false, true] {
			let repo = repo();
			git(&repo.work, &["checkout", "-q", "--detach"]);
			commit(&repo.work, "loose");
			let loose = head_of(&repo.work);
			git(&repo.work, &["checkout", "-q", "work"]);
			let (done, _) = discard(&repo, force, false).await;
			done.unwrap();
			assert!(survives_the_folder(&repo, &loose), "force: {force}");
		}
	}

	#[tokio::test]
	async fn a_checkout_on_a_branch_without_commits_can_be_closed_and_loses_none() {
		let repo = repo();
		git(&repo.work, &["checkout", "-q", "--detach"]);
		commit(&repo.work, "loose");
		let loose = head_of(&repo.work);
		git(&repo.work, &["checkout", "-q", "--orphan", "empty"]);
		// Its files are all new to a branch without commits.
		assert!(discard(&repo, false, false).await.0.is_err());
		discard(&repo, true, false).await.0.unwrap();
		assert!(!repo.work.exists() && !is_listed(&repo));
		assert!(survives_the_folder(&repo, &loose));
	}

	#[test]
	fn free_worktree_dir_skips_taken_directories() {
		let tmp = tempfile::TempDir::new().unwrap();
		let dir = Utf8Path::from_path(tmp.path()).unwrap();
		assert_eq!(free_worktree_dir(dir, "moon-zod"), dir.join("moon-zod"));
		std::fs::create_dir(dir.join("moon-zod")).unwrap();
		std::fs::create_dir(dir.join("moon-zod-2")).unwrap();
		assert_eq!(free_worktree_dir(dir, "moon-zod"), dir.join("moon-zod-3"));
	}

	#[test]
	fn maps_worktree_under_parent_mount() {
		let parent = Utf8Path::new("/home/me/code/moon-landing");
		let wt = Utf8Path::new("/home/me/code/moon-landing/.worktrees/moon-agent-1");
		assert_eq!(
			worktree_container_path(parent, wt).as_deref().map(Utf8Path::as_str),
			Some("/workspace/moon-landing/.worktrees/moon-agent-1")
		);
	}

	#[test]
	fn rejects_paths_outside_the_parent() {
		let parent = Utf8Path::new("/home/me/code/moon-landing");
		assert_eq!(
			worktree_container_path(parent, Utf8Path::new("/home/me/code/other/.worktrees/x")),
			None
		);
	}

	#[test]
	fn checkout_state_classifies_live_gone_and_stale() {
		let dir = tempfile::TempDir::new().unwrap();
		let root = Utf8Path::from_path(dir.path()).unwrap();

		assert_eq!(checkout_state(&root.join("missing")), CheckoutState::Gone);

		let empty = root.join("empty");
		std::fs::create_dir(&empty).unwrap();
		assert_eq!(checkout_state(&empty), CheckoutState::Gone);

		let live = root.join("live");
		std::fs::create_dir(&live).unwrap();
		std::fs::write(live.join(".git"), "gitdir: ../.git/worktrees/live\n").unwrap();
		assert_eq!(checkout_state(&live), CheckoutState::Live);

		// git already forgot the checkout but ignored files survived —
		// the half-removed state ADR 0068 makes discardable.
		let stale = root.join("stale");
		std::fs::create_dir_all(stale.join("node_modules")).unwrap();
		assert_eq!(checkout_state(&stale), CheckoutState::StaleLeftovers);
	}

	#[test]
	fn container_path_round_trips_through_host() {
		let parent = Utf8Path::new("/home/me/code/moon-landing");
		let host = Utf8Path::new("/home/me/code/moon-landing/.worktrees/agent-1");
		let container = worktree_container_path(parent, host).unwrap();
		assert_eq!(container, Utf8Path::new("/workspace/moon-landing/.worktrees/agent-1"));
		assert_eq!(container_path_to_host(&container, parent), host);
		// Already-host paths are identity (the repair runs on every
		// adoption candidate, healthy ones included).
		assert_eq!(container_path_to_host(host, parent), host);
		// A `/workspace/<other>` path is not this parent's mount.
		assert_eq!(
			container_path_to_host(Utf8Path::new("/workspace/other/.worktrees/x"), parent),
			Utf8PathBuf::from("/workspace/other/.worktrees/x")
		);
	}

	/// Build the on-disk shape a container-side `git worktree add`
	/// without `--relative-paths` produces: checkout `.git` file and
	/// metadata `gitdir` both pointing at absolute `/workspace/…`
	/// paths.
	fn write_absolute_container_links(root: &Utf8Path, parent_base: &str, name: &str) -> Utf8PathBuf {
		let wt = root.join(".worktrees").join(name);
		std::fs::create_dir_all(&wt).unwrap();
		let metadata = root.join(".git").join("worktrees").join(name);
		std::fs::create_dir_all(&metadata).unwrap();
		std::fs::write(
			wt.join(".git"),
			format!("gitdir: /workspace/{parent_base}/.git/worktrees/{name}\n"),
		)
		.unwrap();
		std::fs::write(
			metadata.join("gitdir"),
			format!("/workspace/{parent_base}/.worktrees/{name}/.git\n"),
		)
		.unwrap();
		std::fs::write(metadata.join("commondir"), "../..\n").unwrap();
		wt
	}

	#[test]
	fn repair_rewrites_absolute_container_links_to_relative() {
		let dir = tempfile::TempDir::new().unwrap();
		// The container mount is keyed on the parent folder's
		// basename (`/workspace/<basename>`), so name the root to
		// match the fixture links.
		let root = Utf8Path::from_path(dir.path()).unwrap().join("moon-landing");
		std::fs::create_dir_all(&root).unwrap();
		let wt = write_absolute_container_links(&root, "moon-landing", "agent-x");

		let repaired = repair_absolute_worktree_links(&wt, &root).unwrap();
		assert!(repaired);

		assert_eq!(
			std::fs::read_to_string(wt.join(".git")).unwrap(),
			"gitdir: ../../.git/worktrees/agent-x\n"
		);
		assert_eq!(
			std::fs::read_to_string(root.join(".git/worktrees/agent-x/gitdir")).unwrap(),
			"../../../.worktrees/agent-x/.git\n"
		);
		// A second pass is a no-op.
		assert!(!repair_absolute_worktree_links(&wt, &root).unwrap());
	}

	#[test]
	fn repair_rewrites_absolute_host_links_into_the_parent() {
		// ADR 0086: a host-side `git worktree add` without
		// `--relative-paths` writes absolute *host* paths, which the
		// container can't resolve ("is not a working tree").
		let dir = tempfile::TempDir::new().unwrap();
		let root = Utf8Path::from_path(dir.path()).unwrap().join("moon-landing");
		let name = "index-client-hang-fix";
		let wt = root.join(".worktrees").join(name);
		let metadata = root.join(".git").join("worktrees").join(name);
		std::fs::create_dir_all(&wt).unwrap();
		std::fs::create_dir_all(&metadata).unwrap();
		std::fs::write(wt.join(".git"), format!("gitdir: {root}/.git/worktrees/{name}\n")).unwrap();
		std::fs::write(metadata.join("gitdir"), format!("{root}/.worktrees/{name}/.git\n")).unwrap();

		assert!(repair_absolute_worktree_links(&wt, &root).unwrap());
		assert_eq!(
			std::fs::read_to_string(wt.join(".git")).unwrap(),
			format!("gitdir: ../../.git/worktrees/{name}\n")
		);
		assert_eq!(
			std::fs::read_to_string(metadata.join("gitdir")).unwrap(),
			format!("../../../.worktrees/{name}/.git\n")
		);
		assert!(!repair_absolute_worktree_links(&wt, &root).unwrap());
	}

	#[test]
	fn repair_requires_a_path_boundary_after_the_parent_prefix() {
		// `<parent>-other/…` shares the parent's string prefix but is a
		// different repo — never ours to rewrite.
		let dir = tempfile::TempDir::new().unwrap();
		let root = Utf8Path::from_path(dir.path()).unwrap().join("moon-landing");
		let wt = root.join(".worktrees").join("x");
		std::fs::create_dir_all(&wt).unwrap();
		let foreign = format!("gitdir: {root}-other/.git/worktrees/x\n");
		std::fs::write(wt.join(".git"), &foreign).unwrap();
		assert!(!repair_absolute_worktree_links(&wt, &root).unwrap());
		assert_eq!(std::fs::read_to_string(wt.join(".git")).unwrap(), foreign);
	}

	#[test]
	fn repair_leaves_foreign_or_relative_links_alone() {
		let dir = tempfile::TempDir::new().unwrap();
		let root = Utf8Path::from_path(dir.path()).unwrap();

		// Absolute but outside this parent's container mount — a real
		// host path or a foreign mount; not ours to rewrite.
		let foreign = root.join(".worktrees").join("foreign");
		std::fs::create_dir_all(&foreign).unwrap();
		std::fs::write(foreign.join(".git"), "gitdir: /elsewhere/.git/worktrees/foreign\n").unwrap();
		assert!(!repair_absolute_worktree_links(&foreign, root).unwrap());
		assert_eq!(
			std::fs::read_to_string(foreign.join(".git")).unwrap(),
			"gitdir: /elsewhere/.git/worktrees/foreign\n"
		);

		// Healthy relative links (what `--relative-paths` writes).
		let ok = root.join(".worktrees").join("ok");
		std::fs::create_dir_all(&ok).unwrap();
		std::fs::write(ok.join(".git"), "gitdir: ../../.git/worktrees/ok\n").unwrap();
		let metadata = root.join(".git").join("worktrees").join("ok");
		std::fs::create_dir_all(&metadata).unwrap();
		std::fs::write(metadata.join("gitdir"), "../../../.worktrees/ok/.git\n").unwrap();
		assert!(!repair_absolute_worktree_links(&ok, root).unwrap());
	}
}
