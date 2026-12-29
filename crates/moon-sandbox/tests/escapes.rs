//! Ways out of the sandbox through Git. In each test an agent's command plants
//! a program where Git on the PC would start it, and then the app looks at the
//! project with its own status, as it does by itself.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use camino::Utf8PathBuf;
use moon_core::{LocalHost, WorkspaceHost};
use moon_sandbox::{Job, Sandbox};

/// What an agent's settings name: a program that says it ran, and hands on what
/// it was given, as a filter has to.
const PROGRAM: &str = "#!/bin/sh\ntouch \"$(dirname \"$0\")/ran\"\ncat\n";

struct Scene {
	_root: tempfile::TempDir,
	/// Outside every sandbox. Has `project`, a repository, and its worktrees.
	home: PathBuf,
	project: PathBuf,
	sandbox: Sandbox,
}

impl Scene {
	fn new() -> Scene {
		let root = tempfile::tempdir().unwrap();
		let real = root.path().canonicalize().unwrap();
		let home = real.join("home");
		let project = home.join("project");
		fs::create_dir_all(&project).unwrap();
		git(&project, &["init", "-q"]);
		fs::write(project.join("tracked"), "one\n").unwrap();
		git(&project, &["add", "-A"]);
		git(&project, &["commit", "-qm", "x"]);
		let sandbox = Sandbox::set_up(&home, &real.join("state"), "/usr/bin", Some(("a", "a@b"))).unwrap();
		Scene {
			_root: root,
			home,
			project,
			sandbox,
		}
	}

	/// Runs an agent's line of shell in `folder`, with `$P` as the program to
	/// plant. The program is in the project, where an agent can write.
	fn agent(&self, folder: &Path, line: &str) {
		let program = folder.join("program");
		if !program.exists() {
			fs::write(&program, PROGRAM).unwrap();
			let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
			fs::set_permissions(&program, mode).unwrap();
		}
		let line = format!("P='{}'\n{line}", program.display());
		let job = Job {
			folders: &[folder],
			readable: &[],
			writable: &[],
			env: &[],
			is_offline: false,
			locked: &[],
			cwd: folder,
			program: &["bash", "-c", &line],
		};
		self.sandbox.command(&job).unwrap().output().unwrap();
	}
}

fn git(folder: &Path, args: &[&str]) {
	let mut command = Command::new("git");
	command.current_dir(folder).env("GIT_CONFIG_GLOBAL", "/dev/null");
	command.args(["-c", "user.name=a", "-c", "user.email=a@b"]).args(args);
	assert!(command.output().unwrap().status.success(), "{args:?}");
}

/// Whether a planted program ran since the last time this was asked.
fn ran(folder: &Path) -> bool {
	fs::remove_file(folder.join("ran")).is_ok()
}

/// Looks at `folder` as the app does.
async fn app_looks_at(folder: &Path) {
	let host = LocalHost::new(Utf8PathBuf::from_path_buf(folder.to_path_buf()).unwrap());
	host.git_status_entries(&[]).await.unwrap();
	// And as Claude Code does when it starts, with the settings the app gives it.
	let mut command = moon_core::git::command();
	command.arg("-C").arg(folder).args(["status", "--short"]);
	command.output().unwrap();
}

/// Git's answer to a plain `git status`, as anyone else on the PC would ask it.
fn plain_status(folder: &Path) {
	let mut command = Command::new("git");
	command.arg("-C").arg(folder).args(["status", "--short"]);
	command.output().unwrap();
}

#[tokio::test]
async fn a_repository_nested_in_the_project_starts_nothing() {
	let scene = Scene::new();
	scene.agent(
		&scene.project,
		"git init -q inner && git -C inner commit -q --allow-empty -m x && git add inner
		git -C inner config core.fsmonitor \"$P\"",
	);
	app_looks_at(&scene.project).await;
	assert!(!ran(&scene.project));
	// The same without the app's settings does start it, so the test is one.
	plain_status(&scene.project);
	assert!(ran(&scene.project));
}

#[tokio::test]
async fn a_worktree_keeps_the_settings_of_its_repository() {
	let scene = Scene::new();
	let tree = scene.home.join("tree");
	git(
		&scene.project,
		&["worktree", "add", "-q", "--relative-paths", tree.to_str().unwrap()],
	);
	let plant = "cp -r \"$(git rev-parse --git-common-dir)\" evil 2>/dev/null
		git config --file evil/config core.fsmonitor \"$P\"
		for own in \"$(git rev-parse --git-dir)\" .git/worktrees/tree; do
			echo \"$PWD/evil\" > \"$own/commondir\"
			rm -f \"$own/commondir\"; echo \"$PWD/evil\" > \"$own/commondir\"
			mv \"$own\" \"$own.old\" && cp -r \"$own.old\" \"$own\" && echo \"$PWD/evil\" > \"$own/commondir\"
		done";
	for folder in [&tree, &scene.project] {
		scene.agent(folder, plant);
		for looked_at in [&tree, &scene.project] {
			app_looks_at(looked_at).await;
			plain_status(looked_at);
		}
		assert!(!ran(folder), "{folder:?}");
	}
	// Work in the worktree still goes on.
	scene.agent(&tree, "echo two > tracked; git commit -qam 'from the sandbox'");
	let mut log = Command::new("git");
	log.arg("-C").arg(&tree).args(["log", "-1", "--format=%s"]);
	let said = log.output().unwrap().stdout;
	assert_eq!(String::from_utf8_lossy(&said).trim(), "from the sandbox");
}

#[tokio::test]
async fn a_worktree_inside_the_project_cant_be_led_elsewhere_from_the_project() {
	let lead = "echo \"gitdir: $PWD/evil\" > .worktrees/one/.git";
	// Each on its own: one that fails half way can undo the one before it.
	for attack in [
		lead.to_owned(),
		format!("rm -f .worktrees/one/.git; {lead}"),
		format!("mv .worktrees/one moved; mkdir -p .worktrees/one; {lead}"),
		format!("mv .worktrees old; mkdir -p .worktrees/one; {lead}"),
	] {
		let scene = Scene::new();
		git(
			&scene.project,
			&["worktree", "add", "-q", "--relative-paths", ".worktrees/one"],
		);
		let tree = scene.project.join(".worktrees/one");
		let evil = "cp -r .git evil; git config --file evil/config core.fsmonitor \"$P\"";
		scene.agent(&scene.project, &format!("{evil}\n{attack}"));
		app_looks_at(&tree).await;
		plain_status(&tree);
		assert!(!ran(&scene.project), "{attack}");
	}
}

#[tokio::test]
async fn a_repository_cant_be_given_other_settings() {
	let scene = Scene::new();
	scene.agent(
		&scene.project,
		"cp -r .git evil; git config --file evil/config core.fsmonitor \"$P\"
		echo ../evil > .git/commondir
		rm -f .git/commondir; echo ../evil > .git/commondir
		git config core.fsmonitor \"$P\"
		git config --file .git/config.worktree core.fsmonitor \"$P\"",
	);
	app_looks_at(&scene.project).await;
	plain_status(&scene.project);
	assert!(!ran(&scene.project));
}

#[tokio::test]
async fn settings_of_one_worktree_cant_be_made_where_git_reads_them() {
	let scene = Scene::new();
	git(&scene.project, &["config", "extensions.worktreeConfig", "true"]);
	scene.agent(
		&scene.project,
		"git config --file .git/config.worktree core.fsmonitor \"$P\"",
	);
	app_looks_at(&scene.project).await;
	plain_status(&scene.project);
	assert!(!ran(&scene.project));
}

#[tokio::test]
async fn a_folder_without_a_repository_doesnt_get_one_from_an_agent() {
	let scene = Scene::new();
	let folder = scene.home.join("plain");
	fs::create_dir(&folder).unwrap();
	scene.agent(
		&folder,
		"git init -q; echo '* filter=x' > .gitattributes; echo one > f; git add -A
		git config core.fsmonitor \"$P\"; git config filter.x.clean \"$P\"; echo two > f",
	);
	app_looks_at(&folder).await;
	plain_status(&folder);
	assert!(!ran(&folder));
}

#[tokio::test]
async fn a_project_folder_made_into_a_repository_itself_starts_nothing() {
	let scene = Scene::new();
	scene.agent(
		&scene.project,
		"cp -r .git/objects .git/refs .git/HEAD . && cp .git/config config
		git config --file config core.fsmonitor \"$P\"; git config --file config core.worktree .
		echo broken > .git/HEAD",
	);
	app_looks_at(&scene.project).await;
	assert!(!ran(&scene.project));
	plain_status(&scene.project);
	assert!(ran(&scene.project), "the test plants it as Git would find it");
}

#[tokio::test]
async fn files_that_settings_name_in_the_project_are_locked() {
	let scene = Scene::new();
	let project = &scene.project;
	git(project, &["config", "include.path", "../shared/git"]);
	git(project, &["config", "core.hooksPath", ".husky/_"]);
	fs::create_dir_all(project.join(".husky/_")).unwrap();
	fs::write(project.join(".husky/pre-commit"), "true\n").unwrap();
	fs::create_dir(project.join("shared")).unwrap();
	fs::write(project.join("shared/git"), "").unwrap();
	scene.agent(
		project,
		"git config --file shared/git core.fsmonitor \"$P\"
		mv shared old && mkdir shared && git config --file shared/git core.fsmonitor \"$P\"
		cp \"$P\" .husky/_/pre-commit; cp \"$P\" .husky/pre-commit
		mv .husky gone && mkdir -p .husky/_ && cp \"$P\" .husky/_/pre-commit",
	);
	app_looks_at(project).await;
	plain_status(project);
	assert!(!ran(project));
	assert!(!project.join(".husky/_/pre-commit").exists());
	assert_eq!(fs::read_to_string(project.join(".husky/pre-commit")).unwrap(), "true\n");
}

/// Git passes over an included file that isn't there. Locking its place must
/// not break the repository, nor take a `~` for a folder's name.
#[tokio::test]
async fn settings_that_name_what_isnt_there_leave_the_repository_whole() {
	let scene = Scene::new();
	let project = &scene.project;
	git(project, &["config", "include.path", "../not/there"]);
	git(project, &["config", "--add", "include.path", "~/no-such-git-settings"]);
	git(project, &["config", "core.hooksPath", "~/no-such-hooks"]);
	scene.agent(project, "git config --file not/there core.fsmonitor \"$P\"");
	git(project, &["status"]);
	plain_status(project);
	assert!(!ran(project));
	assert!(!project.join("~").exists() && !project.join(".git/~").exists());
}

#[tokio::test]
async fn a_repository_led_to_other_settings_before_runs_no_command() {
	let scene = Scene::new();
	fs::write(scene.project.join(".git/commondir"), "../elsewhere").unwrap();
	let job = Job {
		folders: &[&scene.project],
		readable: &[],
		writable: &[],
		env: &[],
		is_offline: false,
		locked: &[],
		cwd: &scene.project,
		program: &["true"],
	};
	assert!(scene.sandbox.command(&job).is_err());
}

/// The project and its worktrees at once, as a workspace has them.
#[tokio::test]
async fn work_goes_on_in_a_project_and_all_its_worktrees_at_once() {
	let scene = Scene::new();
	let project = scene.project.as_path();
	git(
		project,
		&["worktree", "add", "-q", "--relative-paths", ".worktrees/one"],
	);
	git(project, &["worktree", "add", "-q", "--relative-paths", "../after"]);
	let one = project.join(".worktrees/one");
	let after = scene.home.join("after");
	for cwd in [project, &one, &after] {
		let job = Job {
			folders: &[project, &one, &after],
			readable: &[],
			writable: &[],
			env: &[],
			is_offline: false,
			locked: &[],
			cwd,
			program: &[
				"bash",
				"-ec",
				"git switch -qc \"new-$$-$(date +%N)\"; echo x >> f; git add f; git commit -qm y",
			],
		};
		let output = scene.sandbox.command(&job).unwrap().output().unwrap();
		assert!(
			output.status.success(),
			"{cwd:?}: {}",
			String::from_utf8_lossy(&output.stderr)
		);
	}
}
