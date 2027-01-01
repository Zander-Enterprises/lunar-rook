//! Real repositories in the states that agents, hooks and people leave them in.

use camino::Utf8PathBuf;

use super::super::read_git_merge_state;
use super::*;

const HERE: ShellTarget = ShellTarget::Host;

struct Scene {
	_folder: tempfile::TempDir,
	root: Utf8PathBuf,
}

impl Scene {
	/// A repository with `one` and `two` committed.
	fn new() -> Scene {
		let folder = tempfile::tempdir().unwrap();
		let root = Utf8PathBuf::from_path_buf(folder.path().canonicalize().unwrap()).unwrap();
		let scene = Scene { _folder: folder, root };
		scene.git(&["init", "-q", "-b", "main"]);
		scene.git(&["config", "user.name", "T"]);
		scene.git(&["config", "user.email", "t@example.com"]);
		scene.write("one", "1\n");
		scene.write("two", "2\n");
		scene.git(&["add", "."]);
		scene.git(&["commit", "-qm", "first"]);
		scene
	}

	fn git(&self, args: &[&str]) -> String {
		let mut git = Command::new("git");
		git
			.current_dir(&self.root)
			.env("GIT_CONFIG_GLOBAL", "/dev/null")
			.args(args);
		let out = git.output().unwrap();
		assert!(
			out.status.success(),
			"{args:?}: {}",
			String::from_utf8_lossy(&out.stderr)
		);
		String::from_utf8(out.stdout).unwrap()
	}

	fn write(&self, name: &str, text: &str) {
		let path = self.root.join(name);
		std::fs::create_dir_all(path.parent().unwrap()).unwrap();
		std::fs::write(path, text).unwrap();
	}

	fn commit(&self, paths: &[&str]) -> MoonResult<GitCommitResult> {
		commit(&self.root, &HERE, &wanted(&whole(paths)))
	}

	#[cfg(unix)]
	fn hook(&self, name: &str, script: &str) {
		use std::os::unix::fs::PermissionsExt;
		let name = format!(".git/hooks/{name}");
		self.write(&name, script);
		std::fs::set_permissions(self.root.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
	}

	#[cfg(unix)]
	fn assert_unlocked(&self) {
		assert!(!self.root.join(".git/index.lock").exists());
	}

	/// The files the last commit changed.
	fn committed(&self) -> Vec<String> {
		let listed = self.git(&["show", "--format=", "--name-status", "--no-renames", "HEAD"]);
		listed.lines().map(|line| line.replace('\t', " ")).collect()
	}

	fn status(&self) -> String {
		self.git(&["status", "--porcelain", "--no-renames"])
	}
}

fn wanted(picks: &[GitPick]) -> Wanted<'_> {
	Wanted {
		message: "mine",
		amend: None,
		picks,
		replace_staged: false,
		new_branch: None,
	}
}

fn whole(paths: &[&str]) -> Vec<GitPick> {
	let pick = |path: &&str| GitPick {
		path: (*path).to_owned(),
		partial: None,
	};
	paths.iter().map(pick).collect()
}

/// An agent that works while the hooks of a commit run.
#[cfg(unix)]
const AGENT: &str = "#!/bin/sh
unset GIT_INDEX_FILE
echo theirs > two
git commit --no-verify -qm theirs two && touch .git/they-committed
git commit --no-verify --amend -qm theirs two && touch .git/they-committed
git switch -q other && touch .git/they-switched
exit 0
";

#[cfg(unix)]
#[test]
fn nobody_can_commit_or_switch_during_a_commit() {
	for (amend, hook) in [(false, "pre-commit"), (true, "pre-commit"), (false, "post-commit")] {
		let scene = Scene::new();
		scene.git(&["switch", "-qc", "other"]);
		scene.write("three", "3\n");
		scene.git(&["add", "three"]);
		scene.git(&["commit", "-qm", "other"]);
		scene.git(&["switch", "-q", "main"]);
		scene.write("one", "mine\n");
		scene.hook(hook, AGENT);
		let picks = whole(&["one"]);
		let head = head_commit(&scene.root, &HERE).unwrap().unwrap().head;
		commit(
			&scene.root,
			&HERE,
			&Wanted {
				amend: amend.then_some(&head),
				..wanted(&picks)
			},
		)
		.unwrap();
		assert!(
			!scene.root.join(".git/they-committed").exists(),
			"{hook}, amend {amend}"
		);
		assert!(!scene.root.join(".git/they-switched").exists(), "{hook}, amend {amend}");
		assert_eq!(scene.git(&["log", "-1", "--format=%s"]), "mine\n");
		assert_eq!(scene.status(), " M two\n", "their edit is still there to commit");
		scene.assert_unlocked();
	}
}

#[test]
fn an_amend_target_must_match_head_and_what_the_commit_was_built_from() {
	let head = |branch: &str, sha: &str| GitHead {
		branch: branch.to_owned(),
		sha: sha.to_owned(),
	};
	let chosen = head("refs/heads/main", "a");
	assert!(is_amend_target(&chosen, Some(&chosen), "a"));
	assert!(!is_amend_target(&chosen, None, "a"));
	assert!(!is_amend_target(&chosen, Some(&head("refs/heads/side", "a")), "a"));
	assert!(!is_amend_target(&chosen, Some(&head("refs/heads/main", "b")), "a"));
	// HEAD moved away while the private index was built, and back.
	assert!(!is_amend_target(&chosen, Some(&chosen), "b"));
}

#[test]
fn an_amend_cannot_also_make_a_branch_and_changes_nothing() {
	let scene = Scene::new();
	scene.write("one", "mine\n");
	scene.git(&["add", "one"]);
	scene.write("two", "unticked\n");
	let chosen = head_commit(&scene.root, &HERE).unwrap().unwrap().head;
	let state = || {
		(
			scene.git(&["symbolic-ref", "HEAD"]),
			scene.git(&["for-each-ref"]),
			scene.git(&["ls-files", "--stage"]),
			scene.status(),
			std::fs::read_to_string(scene.root.join("two")).unwrap(),
		)
	};
	let before = state();
	let picks = whole(&["one"]);
	let both = Wanted {
		amend: Some(&chosen),
		new_branch: Some("side"),
		..wanted(&picks)
	};
	commit(&scene.root, &HERE, &both).unwrap_err();
	assert_eq!(state(), before);
}

#[test]
fn a_detached_head_is_amended_only_where_it_was_keeping_an_unwritten_message() {
	let scene = Scene::new();
	scene.git(&["checkout", "-q", "--detach"]);
	let chosen = head_commit(&scene.root, &HERE).unwrap().unwrap().head;
	assert_eq!(chosen.branch, "");
	scene.write("one", "mine\n");
	let picks = whole(&["one"]);
	let amend = Wanted {
		message: "",
		amend: Some(&chosen),
		..wanted(&picks)
	};
	commit(&scene.root, &HERE, &amend).unwrap();
	assert_eq!(scene.git(&["log", "--format=%s"]), "first\n");
	assert_eq!(scene.git(&["show", "HEAD:one"]), "mine\n");

	// The same request again names a commit that has been replaced.
	scene.write("one", "again\n");
	let before = scene.git(&["rev-parse", "HEAD"]);
	let said = commit(&scene.root, &HERE, &amend).unwrap_err().to_string();
	assert!(said.contains("changed since Amend"), "{said}");
	assert_eq!(scene.git(&["rev-parse", "HEAD"]), before);
}

#[cfg(unix)]
#[test]
fn a_failed_commit_leaves_no_branch_and_no_file_gone() {
	for detached in [false, true] {
		let scene = Scene::new();
		if detached {
			scene.git(&["checkout", "-q", "--detach"]);
		}
		let before = scene.git(&["rev-parse", "HEAD"]);
		scene.write("one", "mine\n");
		scene.write("new", "mine\n");
		scene.write("two", "unticked\n");
		scene.hook("pre-commit", "#!/bin/sh\nrm one new two\nexit 1\n");
		let picks = whole(&["one"]);
		let on_side = Wanted {
			new_branch: Some("side"),
			..wanted(&picks)
		};
		commit(&scene.root, &HERE, &on_side).unwrap_err();
		assert_eq!(scene.git(&["rev-parse", "HEAD"]), before);
		let branch = scene.git(&["branch", "--show-current"]);
		assert_eq!(branch, if detached { "" } else { "main\n" });
		assert_eq!(scene.git(&["branch", "--list", "side"]), "");
		assert_eq!(scene.status(), " M one\n M two\n?? new\n");
		assert_eq!(std::fs::read_to_string(scene.root.join("two")).unwrap(), "unticked\n");
		scene.assert_unlocked();
	}
}

#[cfg(unix)]
#[test]
fn an_edit_made_while_a_commit_fails_is_kept_and_the_old_text_named() {
	let scene = Scene::new();
	scene.write("one", "mine\n");
	scene.write("two", "before\n");
	scene.hook("pre-commit", "#!/bin/sh\necho after > two\nexit 1\n");
	let said = scene.commit(&["one"]).unwrap_err().to_string();
	assert_eq!(std::fs::read_to_string(scene.root.join("two")).unwrap(), "after\n");
	let copy = said.split("--source=").nth(1).unwrap().split(' ').next().unwrap();
	assert_eq!(scene.git(&["show", &format!("{copy}:two")]), "before\n");
}

#[cfg(unix)]
#[test]
fn an_agent_that_starts_a_branch_meanwhile_stays_on_it() {
	let scene = Scene::new();
	scene.write("one", "mine\n");
	// Git takes no lock for a branch at the same commit.
	scene.hook("pre-commit", "#!/bin/sh\ngit switch -qc theirs\nexit 1\n");
	let picks = whole(&["one"]);
	let on_side = Wanted {
		new_branch: Some("side"),
		..wanted(&picks)
	};
	commit(&scene.root, &HERE, &on_side).unwrap_err();
	assert_eq!(scene.git(&["branch", "--show-current"]), "theirs\n");
	assert_eq!(scene.git(&["branch", "--list", "side"]), "");
	assert_eq!(scene.status(), " M one\n");
}

#[cfg(unix)]
#[test]
fn a_branch_moved_without_the_lock_is_not_moved_back() {
	let scene = Scene::new();
	scene.write("one", "mine\n");
	let script = "#!/bin/sh\nset -e\nnew=$(git commit-tree -p HEAD -m theirs HEAD^{tree})\ngit update-ref HEAD $new\n";
	scene.hook("pre-commit", script);
	let said = scene.commit(&["one"]).unwrap_err().to_string();
	assert!(said.contains("in the meantime"), "{said}");
	assert_eq!(scene.git(&["log", "-1", "--format=%s"]), "theirs\n");
	assert_eq!(scene.status(), " M one\n");
}

#[test]
fn a_new_branch_needs_a_free_and_valid_name() {
	let scene = Scene::new();
	scene.write("one", "mine\n");
	scene.git(&["branch", "taken"]);
	let picks = whole(&["one"]);
	for name in ["taken", "main", "not a branch", "@{-1}", ""] {
		let on_it = Wanted {
			new_branch: Some(name),
			..wanted(&picks)
		};
		assert!(commit(&scene.root, &HERE, &on_it).is_err(), "{name}");
		assert_eq!(scene.git(&["branch", "--show-current"]), "main\n");
	}
	assert_eq!(scene.status(), " M one\n");
}

#[test]
fn a_file_kept_off_the_disk_on_purpose_is_not_deleted_later() {
	let scene = Scene::new();
	scene.write("two", "staged\n");
	scene.git(&["add", "two"]);
	scene.git(&["update-index", "--skip-worktree", "two"]);
	std::fs::remove_file(scene.root.join("two")).unwrap();
	let done = scene.commit(&["two"]).unwrap();
	assert_eq!(scene.committed(), ["M two"]);
	assert_eq!(scene.status(), "");
	undo(&scene.root, &HERE, "main", &done.short_sha).unwrap();
	assert_eq!(scene.status(), "");
	assert_eq!(scene.git(&["ls-files", "-t", "two"]), "S two\n");
}

#[cfg(unix)]
#[test]
fn a_hook_does_not_commit_what_the_user_hid_from_git() {
	for mark in ["--skip-worktree", "--assume-unchanged"] {
		let scene = Scene::new();
		scene.git(&["update-index", mark, "two"]);
		scene.write("two", "PRIVATE\n");
		scene.write("one", "mine\n");
		scene.hook("pre-commit", "#!/bin/sh\ngit add -u\n");
		scene.commit(&["one"]).unwrap();
		assert_eq!(scene.committed(), ["M one"], "{mark}");
		assert_eq!(scene.status(), "", "{mark}: it is still hidden");
	}
}

#[cfg(unix)]
#[test]
fn hooks_can_be_turned_off() {
	let scene = Scene::new();
	scene.git(&["config", "core.hooksPath", "/dev/null"]);
	scene.write("one", "mine\n");
	scene.commit(&["one"]).unwrap();
	assert_eq!(scene.committed(), ["M one"]);
}

#[cfg(unix)]
#[test]
fn a_commit_that_lands_on_another_branch_says_so() {
	let scene = Scene::new();
	scene.write("one", "mine\n");
	scene.hook("pre-commit", "#!/bin/sh\ngit switch -qc theirs\n");
	let done = scene.commit(&["one"]).unwrap();
	assert!(done.warning.unwrap().contains("another branch"));
}

#[cfg(unix)]
#[test]
fn a_link_can_take_the_place_of_a_folder() {
	let scene = Scene::new();
	scene.write("d/x", "x\n");
	scene.write("e/x", "x\n");
	scene.git(&["add", "."]);
	scene.git(&["commit", "-qm", "folders"]);
	std::fs::remove_dir_all(scene.root.join("d")).unwrap();
	std::os::unix::fs::symlink("e", scene.root.join("d")).unwrap();
	scene.commit(&["d", "d/x"]).unwrap();
	assert_eq!(scene.committed(), ["A d", "D d/x"]);
	assert_eq!(scene.status(), "");
}

#[test]
fn a_staged_file_that_a_pick_pushes_out_is_asked_about() {
	let scene = Scene::new();
	scene.write("q/x", "only copy\n");
	scene.git(&["add", "q/x"]);
	std::fs::remove_dir_all(scene.root.join("q")).unwrap();
	scene.write("q", "a file\n");
	assert_eq!(staged_apart(&scene.root, &HERE, &["q"]).unwrap(), ["q/x"]);
	assert!(scene.commit(&["q"]).is_err());
	// A file that is only announced has no staged version to lose.
	scene.write("soon", "x\n");
	scene.git(&["add", "-N", "soon"]);
	assert!(staged_apart(&scene.root, &HERE, &["soon"]).unwrap().is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn a_name_that_is_not_text_does_not_mix_up_the_others() {
	use std::os::unix::ffi::OsStrExt;
	let scene = Scene::new();
	std::fs::write(
		scene.root.as_std_path().join(std::ffi::OsStr::from_bytes(b"a\xff")),
		"x\n",
	)
	.unwrap();
	scene.write("one", "2\n");
	scene.git(&["add", "-A"]);
	scene.git(&["commit", "-qm", "both"]);
	let sha = scene.git(&["rev-parse", "--short", "HEAD"]);
	undo(&scene.root, &HERE, "main", sha.trim()).unwrap();
	assert!(scene.status().contains(" M one\n"), "{}", scene.status());
	assert!(!scene.status().contains("100644"), "{}", scene.status());
}

#[test]
fn a_busy_project_is_left_alone() {
	let scene = Scene::new();
	scene.write("one", "mine\n");
	let lock = scene.root.join(".git/index.lock");
	std::fs::write(&lock, "").unwrap();
	assert!(scene.commit(&["one"]).is_err());
	assert_eq!(scene.git(&["log", "-1", "--format=%s"]), "first\n");
	assert!(lock.exists(), "it is somebody else's");
}

#[cfg(unix)]
#[test]
fn trouble_after_the_commit_is_a_warning() {
	let scene = Scene::new();
	scene.write("one", "mine\n");
	scene.hook("post-commit", "#!/bin/sh\ntouch .git/index.lock.lock\n");
	let done = scene.commit(&["one"]).unwrap();
	assert!(done.warning.unwrap().starts_with("Committed"));
	assert_eq!(scene.committed(), ["M one"]);
	scene.assert_unlocked();
}

#[test]
fn what_is_staged_and_the_disk_does_not_show_goes_in() {
	let scene = Scene::new();
	scene.write(".gitignore", "one\nforced\n");
	scene.git(&["rm", "-q", "--cached", "one"]);
	scene.git(&["config", "core.fileMode", "false"]);
	scene.git(&["update-index", "--chmod=+x", "two"]);
	scene.write("forced", "x\n");
	scene.git(&["add", "-f", "forced"]);
	scene.write("gone", "x\n");
	scene.git(&["add", "gone"]);
	std::fs::remove_file(scene.root.join("gone")).unwrap();
	let paths = [".gitignore", "forced", "gone", "one", "two"];
	assert!(scene.commit(&paths).is_err(), "`gone` is only left as staged");
	assert_eq!(staged_apart(&scene.root, &HERE, &paths).unwrap(), ["gone"]);
	let done = commit(
		&scene.root,
		&HERE,
		&Wanted {
			replace_staged: true,
			..wanted(&whole(&paths))
		},
	)
	.unwrap();
	assert_eq!(done.warning, None);
	assert_eq!(scene.committed(), ["A .gitignore", "A forced", "D one", "M two"]);
	assert!(scene.git(&["ls-tree", "HEAD", "two"]).starts_with("100755"));
	assert!(scene.root.join("one").exists(), "it stays on disk");
	assert_eq!(scene.status(), "");
}

#[cfg(unix)]
#[test]
fn a_file_a_hook_changes_is_up_to_date_and_what_others_staged_stays() {
	let scene = Scene::new();
	scene.hook("pre-commit", "#!/bin/sh\necho 2 > version\ngit add version\n");
	scene.write("one", "mine\n");
	scene.write("two", "theirs\n");
	scene.git(&["add", "two"]);
	let done = scene.commit(&["one"]).unwrap();
	assert!(done.warning.unwrap().contains("version"), "the user didn't tick it");
	assert_eq!(scene.committed(), ["M one", "A version"]);
	assert_eq!(scene.status(), "M  two\n");
}

#[test]
fn a_project_can_be_a_folder_in_a_repository() {
	let scene = Scene::new();
	scene.write("app/a", "1\n");
	scene.git(&["add", "."]);
	scene.git(&["commit", "-qm", "app"]);
	let app = scene.root.join("app");
	scene.write("app/a", "2\n");
	scene.write("app/new", "n\n");
	let paths = whole(&["app/a", "app/new"]);
	let done = commit(&app, &HERE, &wanted(&paths)).unwrap();
	assert_eq!(scene.committed(), ["M app/a", "A app/new"]);
	assert_eq!(scene.status(), "");
	undo(&app, &HERE, "main", &done.short_sha).unwrap();
	assert_eq!(scene.status(), " M app/a\n?? app/new\n", "undone and not staged");
}

#[test]
fn a_tick_never_takes_an_unticked_file_along() {
	let scene = Scene::new();
	std::fs::remove_file(scene.root.join("one")).unwrap();
	scene.write("one/x", "x\n");
	scene.commit(&["one"]).unwrap();
	assert_eq!(scene.committed(), ["D one"]);
	assert_eq!(scene.status(), "?? one/\n");

	scene.commit(&["one/x"]).unwrap();
	std::fs::remove_dir_all(scene.root.join("one")).unwrap();
	scene.write("one", "a file again\n");
	assert!(scene.commit(&["one"]).is_err(), "its place is taken by one/x");
	scene.commit(&["one", "one/x"]).unwrap();
	assert_eq!(scene.committed(), ["A one", "D one/x"]);
	assert_eq!(scene.status(), "");
}

#[test]
fn the_first_commit_and_a_new_branch_take_only_what_is_picked() {
	let scene = Scene::new();
	scene.write("one", "mine\n");
	scene.write("later", "not yet\n");
	let picks = whole(&["one"]);
	let on_side = Wanted {
		new_branch: Some("side"),
		..wanted(&picks)
	};
	commit(&scene.root, &HERE, &on_side).unwrap();
	assert_eq!(scene.git(&["branch", "--show-current"]), "side\n");
	assert_eq!(scene.committed(), ["M one"]);
	assert_eq!(scene.status(), "?? later\n");

	scene.git(&["checkout", "-q", "--orphan", "fresh"]);
	scene.git(&["rm", "-rqf", "--cached", "."]);
	scene.commit(&["later"]).unwrap();
	assert_eq!(scene.committed(), ["A later"]);
}

#[test]
fn a_merge_in_a_linked_worktree_is_seen() {
	let scene = Scene::new();
	scene.git(&["checkout", "-q", "-b", "side"]);
	scene.write("one", "side\n");
	scene.git(&["commit", "-qam", "side"]);
	scene.git(&["checkout", "-q", "main"]);
	scene.write("one", "main\n");
	scene.git(&["commit", "-qam", "main"]);
	let place = tempfile::tempdir().unwrap();
	let linked = Utf8PathBuf::from_path_buf(place.path().canonicalize().unwrap().join("linked")).unwrap();
	scene.git(&["worktree", "add", "-q", "-b", "work", linked.as_str()]);
	assert!(!read_git_merge_state(&linked).in_progress);
	let mut merge = Command::new("git");
	merge.current_dir(&linked).args(["merge", "side"]);
	assert!(!merge.output().unwrap().status.success(), "it conflicts");
	let state = read_git_merge_state(&linked);
	assert!(state.in_progress, "{state:?}");
	assert!(!read_git_merge_state(&scene.root).in_progress);
}

#[test]
fn names_that_look_like_options_or_patterns_are_only_names() {
	let scene = Scene::new();
	for name in ["-n", "a*", ":(top)x", "with space", "with\ttab"] {
		scene.write(name, "x\n");
	}
	scene.write("ab", "not picked\n");
	scene
		.commit(&["-n", "a*", ":(top)x", "with space", "with\ttab"])
		.unwrap();
	assert_eq!(scene.committed().len(), 5);
	assert_eq!(scene.status(), "?? ab\n");
}
