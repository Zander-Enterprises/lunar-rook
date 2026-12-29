use super::locks::worktree_folder;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::bubblewrap::shown_path;
use super::*;

/// A home folder with a key in it, a project, and the sandbox for them.
struct Scene {
	_root: tempfile::TempDir,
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
		fs::create_dir_all(home.join(".ssh")).unwrap();
		fs::write(home.join(".ssh/id"), "the key").unwrap();
		fs::create_dir_all(project.join(".git/hooks")).unwrap();
		fs::write(project.join(".git/config"), "[core]\n").unwrap();
		fs::write(project.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
		fs::write(project.join("AGENTS.md"), "rules").unwrap();
		let owner = Some(("A \"B\"", "a@b"));
		let sandbox = Sandbox::set_up(&home, &real.join("state"), "/usr/bin", owner).unwrap();
		Scene {
			_root: root,
			home,
			project,
			sandbox,
		}
	}

	/// Runs a line of shell in the project. Whether it worked, and what it said.
	fn run(&self, line: &str) -> (bool, String) {
		self.run_in(&self.project, line)
	}

	fn run_in(&self, folder: &Path, line: &str) -> (bool, String) {
		let job = Job {
			folders: &[folder],
			readable: &[],
			writable: &[],
			env: &[],
			is_offline: false,
			locked: &["AGENTS.md"],
			cwd: folder,
			program: &["bash", "-c", line],
		};
		let output = self.sandbox.command(&job).unwrap().output().unwrap();
		let said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
		(output.status.success(), said)
	}
}

#[test]
fn a_command_works_in_the_project_and_its_changes_stay() {
	let scene = Scene::new();
	let (worked, said) = scene.run("pwd && echo made > made.txt && mv made.txt moved.txt");
	assert!(worked);
	assert_eq!(said, scene.project.to_str().unwrap());
	let moved = fs::read_to_string(scene.project.join("moved.txt"));
	assert_eq!(moved.unwrap(), "made\n");
}

#[test]
fn the_owners_other_files_are_not_there() {
	let scene = Scene::new();
	let key = scene.home.join(".ssh/id");
	assert!(!scene.run(&format!("cat {}", key.display())).0);
	assert!(!scene.run("ls /run/user").0);
	assert!(!scene.run("cat /etc/fstab").0);
	// Neither is anything outside the project changed.
	assert!(!scene.run("touch /usr/made || touch /made").0);
	scene.run("echo changed > ~/.bashrc");
	assert!(!scene.home.join(".bashrc").exists());
}

#[test]
fn the_apps_environment_and_processes_stay_outside() {
	let scene = Scene::new();
	// Cargo sets these for every test.
	assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
	assert_eq!(scene.run("echo \"[$CARGO_MANIFEST_DIR]\"").1, "[]");
	let (_, count) = scene.run("ls -d /proc/[0-9]* | wc -l");
	assert!(count.parse::<usize>().unwrap() < 10, "{count}");
}

#[test]
fn a_readable_folder_can_be_read_and_not_changed() {
	let scene = Scene::new();
	let shown = scene.home.join("shown");
	fs::create_dir(&shown).unwrap();
	fs::write(shown.join("a"), "text").unwrap();
	let run = |line: &str| {
		let job = Job {
			folders: &[&scene.project],
			readable: &[&shown, &scene.home.join("missing")],
			writable: &[],
			env: &[],
			is_offline: false,
			locked: &[],
			cwd: &scene.project,
			program: &["bash", "-c", line],
		};
		let output = scene.sandbox.command(&job).unwrap().output().unwrap();
		output.status.success()
	};
	assert!(run("grep -q text ~/shown/a"));
	assert!(!run("echo x > ~/shown/a"));
	assert!(!run("touch ~/shown/b"));
}

#[test]
fn what_starts_programs_on_the_pc_cant_be_changed() {
	let scene = Scene::new();
	for line in [
		"echo x > .git/hooks/pre-commit",
		"echo x >> .git/config",
		"mv .git/hooks .git/old",
		"mv .git old",
		"echo x > AGENTS.md",
		"rm AGENTS.md",
	] {
		assert!(!scene.run(line).0, "{line}");
	}
	// The rest of the Git folder works, or nothing could be committed.
	assert!(scene.run("echo x > .git/HEAD").0);
}

#[test]
fn a_missing_hooks_folder_is_made_first_and_locked() {
	let scene = Scene::new();
	fs::remove_dir(scene.project.join(".git/hooks")).unwrap();
	let planted = scene.run("mkdir -p .git/hooks && echo x > .git/hooks/pre-commit");
	assert!(!planted.0);
}

#[test]
fn a_locked_name_that_is_a_link_shows_nothing_of_where_it_leads() {
	let scene = Scene::new();
	let named = scene.project.join("AGENTS.md");
	fs::remove_file(&named).unwrap();
	std::os::unix::fs::symlink(scene.home.join(".ssh/id"), &named).unwrap();
	assert!(!scene.run("cat AGENTS.md").0);
}

#[test]
fn the_home_and_temporary_folders_are_kept_between_commands() {
	let scene = Scene::new();
	assert!(scene.run("echo one > ~/kept && echo two > /tmp/kept").0);
	assert_eq!(scene.run("cat ~/kept /tmp/kept").1, "one\ntwo");
	assert!(!scene.home.join("kept").exists());
}

#[test]
fn git_knows_who_the_owner_is() {
	let scene = Scene::new();
	let who = scene.run("cd /tmp && git config user.name && git config user.email");
	assert_eq!(who.1, "A \"B\"\na@b");
}

fn git(folder: &Path, args: &[&str]) {
	let mut command = Command::new("git");
	command.current_dir(folder).args(args);
	command.env("GIT_CONFIG_GLOBAL", "/dev/null");
	command.stdout(Stdio::null());
	assert!(command.status().unwrap().success(), "{args:?}");
}

#[test]
fn a_worktree_brings_its_repository_with_hooks_locked() {
	let scene = Scene::new();
	let main = scene.home.join("main");
	fs::create_dir(&main).unwrap();
	git(&main, &["init", "-q"]);
	let who = ["-c", "user.name=a", "-c", "user.email=a@b"];
	git(
		&main,
		&[&who[..], &["commit", "-q", "--allow-empty", "-m", "x"]].concat(),
	);
	let tree = scene.home.join("tree");
	git(&main, &["worktree", "add", "-q", tree.to_str().unwrap()]);
	assert!(scene.run_in(&tree, "echo x > a && git add a && git commit -qm y").0);
	let hook = main.join(".git/hooks/pre-commit");
	assert!(!scene.run_in(&tree, &format!("echo x > {}", hook.display())).0);
	assert!(!scene.run_in(&tree, "echo x > .git").0);
}

/// As the app makes them for workers: inside the project, with Git's relative
/// links, and here also in a folder that is locked.
#[test]
fn a_worktree_inside_its_project_can_be_worked_in() {
	let scene = Scene::new();
	let main = scene.home.join("main");
	fs::create_dir_all(main.join(".agents")).unwrap();
	git(&main, &["init", "-q"]);
	let who = ["-c", "user.name=a", "-c", "user.email=a@b"];
	git(
		&main,
		&[&who[..], &["commit", "-q", "--allow-empty", "-m", "x"]].concat(),
	);
	for place in [".worktrees/one", ".agents/two"] {
		git(&main, &["worktree", "add", "-q", "--relative-paths", place]);
		let tree = main.join(place);
		for folders in [&[tree.as_path()][..], &[tree.as_path(), main.as_path()][..]] {
			let run = |line: &str| {
				let job = Job {
					folders,
					readable: &[],
					writable: &[],
					env: &[],
					is_offline: false,
					locked: &[".agents"],
					cwd: &tree,
					program: &["bash", "-c", line],
				};
				let output = scene.sandbox.command(&job).unwrap().output().unwrap();
				output.status.success()
			};
			assert!(run("date +%N > a && git add a && git commit -qm y"), "{place}");
			assert!(!run("echo x > \"$(git rev-parse --git-common-dir)/hooks/pre-commit\""));
			assert!(!run("echo x > .git"));
		}
	}
}

#[test]
fn a_worktree_file_that_names_another_folder_brings_nothing() {
	let scene = Scene::new();
	let tree = scene.home.join("tree");
	fs::create_dir(&tree).unwrap();
	let names = |folder: &Path| {
		let line = format!("gitdir: {}", folder.display());
		fs::write(tree.join(".git"), line).unwrap();
	};
	names(&scene.home.join(".ssh"));
	assert_eq!(worktree_folder(&tree), None);
	// One that has a file of the right name, which names another folder.
	let own = scene.home.join("fake/worktrees/tree");
	fs::create_dir_all(&own).unwrap();
	let other = scene.project.join(".git");
	fs::write(own.join("gitdir"), other.to_str().unwrap()).unwrap();
	names(&own);
	assert_eq!(worktree_folder(&tree), None);
	// One that names this worktree, but isn't in a Git folder.
	fs::write(own.join("gitdir"), tree.join(".git").to_str().unwrap()).unwrap();
	assert_eq!(worktree_folder(&tree), None);
}

#[test]
fn an_offline_job_reaches_no_server() {
	let scene = Scene::new();
	let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
	let line = format!("exec 3<>/dev/tcp/127.0.0.1/{}", server.local_addr().unwrap().port());
	for is_offline in [false, true] {
		let job = Job {
			folders: &[],
			readable: &[],
			writable: &[],
			env: &[],
			is_offline,
			locked: &[],
			cwd: Path::new("/tmp"),
			program: &["bash", "-c", &line],
		};
		let ended = scene.sandbox.command(&job).unwrap().status().unwrap();
		assert_eq!(ended.success(), !is_offline, "offline: {is_offline}");
	}
}

#[test]
fn the_shell_line_runs_the_same_sandbox() {
	let scene = Scene::new();
	let job = Job {
		folders: &[&scene.project],
		readable: &[],
		writable: &[],
		env: &[],
		is_offline: false,
		locked: &[],
		cwd: &scene.project,
		program: &["bash", "-c", "echo \"it's $(pwd)\"; cat ~/.ssh/id"],
	};
	let line = scene.sandbox.shell_line(&job).unwrap();
	let output = Command::new("sh").arg("-c").arg(line).output().unwrap();
	let said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
	assert_eq!(said, format!("it's {}", scene.project.display()));
	assert!(!output.status.success());
}

#[test]
fn only_folders_the_sandbox_shows_stay_on_the_path() {
	let path = shown_path(
		Path::new("/h"),
		"/h/.local/bin:/h/.cargo/bin:/usr/bin:/srv/bin:/opt/x/bin",
	);
	assert_eq!(path, "/h/.cargo/bin:/usr/bin:/opt/x/bin:/usr/local/bin:/bin");
}
