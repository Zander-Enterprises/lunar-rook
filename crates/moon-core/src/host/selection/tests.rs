//! Real repositories in the states that agents, hooks and people leave them in.

use camino::Utf8PathBuf;

use super::super::{read_git_merge_state, run_git_commit_on_new_branch};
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
		commit(&self.root, &HERE, "mine", false, &whole(paths), false)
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

fn whole(paths: &[&str]) -> Vec<GitPick> {
	let pick = |path: &&str| GitPick {
		path: (*path).to_owned(),
		partial: None,
	};
	paths.iter().map(pick).collect()
}

#[test]
fn a_commit_made_at_the_same_moment_is_not_undone() {
	for amend in [false, true] {
		let scene = Scene::new();
		scene.write("one", "mine\n");
		let done = with_selection(&scene.root, &HERE, &whole(&["one"]), |index| {
			// An agent commits after the selection was put together.
			scene.write("two", "theirs\n");
			scene.git(&["commit", "-qm", "theirs", "two"]);
			index.commit("mine", amend)
		});
		assert!(done.is_err(), "amend {amend}");
		assert_eq!(scene.git(&["log", "-1", "--format=%s"]), "theirs\n", "amend {amend}");
		assert_eq!(scene.git(&["show", "HEAD:two"]), "theirs\n");
		assert_eq!(scene.status(), " M one\n", "nothing of mine is lost");
		scene.commit(&["one"]).unwrap();
		assert_eq!(scene.git(&["show", "HEAD:two"]), "theirs\n");
	}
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
	let done = commit(&scene.root, &HERE, "mine", false, &whole(&paths), true).unwrap();
	assert_eq!(done.warning, None);
	assert_eq!(scene.committed(), ["A .gitignore", "A forced", "D one", "M two"]);
	assert!(scene.git(&["ls-tree", "HEAD", "two"]).starts_with("100755"));
	assert!(scene.root.join("one").exists(), "it stays on disk");
	assert_eq!(scene.status(), "");
}

#[test]
fn a_file_a_hook_changes_is_up_to_date_and_what_others_staged_stays() {
	let scene = Scene::new();
	let hook = scene.root.join(".git/hooks/pre-commit");
	std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
	std::fs::write(&hook, "#!/bin/sh\necho 2 > version\ngit add version\n").unwrap();
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
	}
	scene.write("one", "mine\n");
	scene.write("two", "theirs\n");
	scene.git(&["add", "two"]);
	scene.commit(&["one"]).unwrap();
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
	let done = commit(&app, &HERE, "mine", false, &paths, false).unwrap();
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
fn a_busy_index_does_not_make_a_commit_look_failed() {
	let scene = Scene::new();
	scene.write("one", "mine\n");
	std::fs::write(scene.root.join(".git/index.lock"), "").unwrap();
	let done = scene.commit(&["one"]).unwrap();
	assert!(done.warning.unwrap().starts_with("Committed"));
	assert_eq!(scene.committed(), ["M one"]);
}

#[test]
fn the_first_commit_and_a_new_branch_take_only_what_is_picked() {
	let scene = Scene::new();
	scene.write("one", "mine\n");
	scene.write("later", "not yet\n");
	run_git_commit_on_new_branch(&scene.root, "side", "mine", &HERE, Some(&whole(&["one"]))).unwrap();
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
