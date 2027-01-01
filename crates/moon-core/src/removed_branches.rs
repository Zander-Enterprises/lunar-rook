//! Removing a branch hides it under `refs/rook/removed/` for 7 days, so the
//! owner can restore it (issue #146).

use camino::Utf8Path;
use moon_protocol::git::RemovedBranch;
use moon_protocol::{MoonError, MoonResult};

use crate::host::run_git_simple;
use crate::worktree::{git_out, saved_at};

/// Where removed branches are, as `<unix seconds>/<name>` below it.
pub(crate) const REMOVED_REFS: &str = "refs/rook/removed/";

/// A removed branch and when it was removed.
struct Removed {
	commit: String,
	saved: i64,
	branch: RemovedBranch,
}

/// `git branch -d` (`-D` with `force`), keeping the commit under a hidden ref.
pub fn remove(project: &Utf8Path, name: &str, force: bool) -> MoonResult<()> {
	let flag = if force { "-D" } else { "-d" };
	let label = format!("git branch {flag} {name}");
	// `show-ref` takes only a full ref name, never revision syntax.
	let branch_ref = format!("refs/heads/{name}");
	let commit = git_out(project, &["show-ref", "--verify", "--hash", &branch_ref])
		.map_err(|err| MoonError::IoError(format!("{label}: {err}")))?;
	let commit = commit.trim();
	let hidden = format!("{REMOVED_REFS}{}/{name}", crate::trashed::now());
	// The empty old value keeps an earlier removal from being overwritten.
	git_out(project, &["update-ref", &hidden, commit, ""])?;
	let deleted = run_git_simple(project, &["branch", flag, "--", name], &label);
	if deleted.is_err() {
		drop_hidden(project, &hidden, commit);
	}
	deleted
}

/// The removed branches of `project`, newest first. Empty outside a repository.
pub fn list(project: &Utf8Path, now: i64) -> MoonResult<Vec<RemovedBranch>> {
	if git_out(project, &["rev-parse", "--git-dir"]).is_err() {
		return Ok(Vec::new());
	}
	let mut removed = read(project, now)?;
	removed.sort_by_key(|entry| std::cmp::Reverse(entry.saved));
	Ok(removed.into_iter().map(|entry| entry.branch).collect())
}

/// Makes the branch again on the same commit, without tracking.
pub fn restore(project: &Utf8Path, reference: &str) -> MoonResult<()> {
	// Only a name git itself listed, so unchecked text never reaches git.
	let entry = read(project, crate::trashed::now())?
		.into_iter()
		.find(|entry| entry.branch.reference == reference)
		.ok_or_else(|| MoonError::invalid(format!("`{reference}` is not a removed branch")))?;
	let name = entry.branch.name.as_str();
	let branch_ref = format!("refs/heads/{name}");
	if git_out(project, &["show-ref", "--verify", "--quiet", &branch_ref]).is_ok() {
		return Err(MoonError::invalid(format!(
			"branch `{name}` exists again, so it was not overwritten"
		)));
	}
	run_git_simple(
		project,
		&["branch", "--no-track", "--", name, &entry.commit],
		&format!("git branch {name}"),
	)?;
	drop_hidden(project, reference, &entry.commit);
	Ok(())
}

fn read(project: &Utf8Path, now: i64) -> MoonResult<Vec<Removed>> {
	let listed = git_out(
		project,
		&[
			"for-each-ref",
			"--format=%(objectname)%00%(refname)%00%(subject)",
			REMOVED_REFS,
		],
	)?;
	Ok(listed.lines().filter_map(|line| parse(line, now)).collect())
}

/// One `for-each-ref` line, or `None` for a ref Rook did not make.
fn parse(line: &str, now: i64) -> Option<Removed> {
	let mut parts = line.splitn(3, '\0');
	let (commit, reference) = (parts.next()?, parts.next()?);
	let subject = parts.next().unwrap_or_default();
	let saved = saved_at(reference, REMOVED_REFS)?;
	let (_, name) = reference.strip_prefix(REMOVED_REFS)?.split_once('/')?;
	let left = saved.saturating_add(crate::trashed::KEEP_SECONDS).saturating_sub(now);
	let days_left = u64::try_from(left).unwrap_or(0).div_ceil(24 * 60 * 60);
	Some(Removed {
		commit: commit.to_owned(),
		saved,
		branch: RemovedBranch {
			reference: reference.to_owned(),
			name: name.to_owned(),
			last_commit_subject: subject.to_owned(),
			days_left: u32::try_from(days_left).unwrap_or(u32::MAX),
		},
	})
}

/// Deletes a hidden ref, only while it still holds `commit`.
fn drop_hidden(project: &Utf8Path, reference: &str, commit: &str) {
	if let Err(err) = git_out(project, &["update-ref", "--no-deref", "-d", reference, commit]) {
		tracing::warn!(error = %err, project = %project, "could not drop a removed branch's ref");
	}
}

#[cfg(test)]
mod tests {
	use camino::Utf8PathBuf;

	use super::*;
	use crate::worktree::drop_expired_refs;

	struct Repo {
		_dir: tempfile::TempDir,
		main: Utf8PathBuf,
	}

	fn git(path: &Utf8Path, args: &[&str]) -> String {
		let identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
		git_out(path, &[&identity[..], args].concat())
			.unwrap()
			.trim()
			.to_owned()
	}

	fn repo() -> Repo {
		let dir = tempfile::TempDir::new().unwrap();
		let main = Utf8Path::from_path(dir.path()).unwrap().join("main");
		std::fs::create_dir_all(&main).unwrap();
		git(&main, &["init", "-q", "-b", "main"]);
		// The removal itself runs git without the test's `-c` identity.
		git(&main, &["config", "user.name", "t"]);
		git(&main, &["config", "user.email", "t@example.invalid"]);
		git(&main, &["commit", "-q", "--allow-empty", "-m", "first"]);
		Repo { _dir: dir, main }
	}

	/// A branch with one commit `main` does not have, and that commit.
	fn unmerged(repo: &Repo, name: &str) -> String {
		git(&repo.main, &["checkout", "-q", "-b", name]);
		git(&repo.main, &["commit", "-q", "--allow-empty", "-m", "unmerged work"]);
		let commit = git(&repo.main, &["rev-parse", "HEAD"]);
		git(&repo.main, &["checkout", "-q", "main"]);
		commit
	}

	fn refs(repo: &Repo, prefix: &str) -> String {
		git(&repo.main, &["for-each-ref", "--format=%(refname)", prefix])
	}

	fn listed(repo: &Repo) -> Vec<RemovedBranch> {
		list(&repo.main, crate::trashed::now()).unwrap()
	}

	#[test]
	fn a_removed_branch_survives_gc_and_comes_back_on_the_same_commit() {
		let repo = repo();
		let commit = unmerged(&repo, "feat/deep/work");
		remove(&repo.main, "feat/deep/work", true).unwrap();
		assert_eq!(refs(&repo, "refs/heads/"), "refs/heads/main");
		git(&repo.main, &["reflog", "expire", "--expire=now", "--all"]);
		git(&repo.main, &["gc", "-q", "--prune=now"]);

		let removed = listed(&repo);
		assert_eq!(removed.len(), 1);
		assert_eq!(removed[0].name, "feat/deep/work");
		assert_eq!(removed[0].last_commit_subject, "unmerged work");
		assert_eq!(removed[0].days_left, 7);

		restore(&repo.main, &removed[0].reference).unwrap();
		assert_eq!(git(&repo.main, &["rev-parse", "refs/heads/feat/deep/work"]), commit);
		assert_eq!(refs(&repo, REMOVED_REFS), "");
	}

	#[test]
	fn a_refused_removal_leaves_no_hidden_ref() {
		let repo = repo();
		unmerged(&repo, "unmerged");
		let busy = repo.main.join(".worktrees/busy");
		git(&repo.main, &["worktree", "add", "-q", "-b", "busy", busy.as_str()]);
		assert!(remove(&repo.main, "unmerged", false).is_err());
		assert!(remove(&repo.main, "busy", true).is_err());
		assert!(remove(&repo.main, "main", true).is_err());
		assert!(remove(&repo.main, "missing", true).is_err());
		assert_eq!(refs(&repo, REMOVED_REFS), "");
		assert_eq!(refs(&repo, "refs/heads/").lines().count(), 3);
	}

	#[test]
	fn restore_does_not_overwrite_a_branch_of_the_same_name() {
		let repo = repo();
		let old = unmerged(&repo, "work");
		remove(&repo.main, "work", true).unwrap();
		git(&repo.main, &["branch", "work"]);
		let reference = listed(&repo)[0].reference.clone();
		let err = restore(&repo.main, &reference).unwrap_err();
		assert!(
			err
				.to_string()
				.contains("branch `work` exists again, so it was not overwritten"),
			"{err}"
		);
		assert_ne!(git(&repo.main, &["rev-parse", "work"]), old);
		assert_eq!(refs(&repo, REMOVED_REFS), reference);
	}

	#[test]
	fn restore_takes_only_a_removed_branch() {
		let repo = repo();
		unmerged(&repo, "work");
		remove(&repo.main, "work", true).unwrap();
		let reference = listed(&repo)[0].reference.clone();
		let kept = "refs/rook/kept/1700000000/label/x";
		git(&repo.main, &["update-ref", kept, "main"]);
		let refused = [
			"HEAD".to_owned(),
			"--all".to_owned(),
			"refs/heads/main".to_owned(),
			kept.to_owned(),
			format!("{reference}~1"),
			format!("{REMOVED_REFS}1700000000/missing"),
		];
		for other in refused {
			assert!(restore(&repo.main, &other).is_err(), "{other}");
		}
		assert_eq!(refs(&repo, "refs/heads/"), "refs/heads/main");
	}

	#[test]
	fn removed_branches_are_dropped_after_seven_days() {
		let repo = repo();
		let now = crate::trashed::now();
		let day = 24 * 60 * 60;
		let old = format!("{REMOVED_REFS}{}/feat/old", now - 8 * day);
		let new = format!("{REMOVED_REFS}{}/feat/new", now - day);
		git(&repo.main, &["update-ref", &old, "main"]);
		git(&repo.main, &["update-ref", &new, "main"]);
		let removed = list(&repo.main, now).unwrap();
		let days: Vec<(&str, u32)> = removed
			.iter()
			.map(|entry| (entry.name.as_str(), entry.days_left))
			.collect();
		assert_eq!(days, [("feat/new", 6), ("feat/old", 0)]);
		drop_expired_refs(&repo.main, now).unwrap();
		assert_eq!(refs(&repo, REMOVED_REFS), new);
	}
}
