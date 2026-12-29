//! The rules on Windows, against real files: its own private and startup
//! places, and the ways only Windows has to write one path as another.
#![cfg(windows)]

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use moon_gate::{Policy, ProjectWrite};

/// A home folder of its own in the folder for temporary files.
struct Scene {
	home: PathBuf,
	project: PathBuf,
	policy: Policy,
}

impl Scene {
	fn new() -> Scene {
		static COUNT: AtomicUsize = AtomicUsize::new(0);
		let count = COUNT.fetch_add(1, Ordering::SeqCst);
		let name = format!("rook-gate-{}-{count}", std::process::id());
		let home = std::env::temp_dir().join(name).join("home");
		let project = home.join(r"Documents\Projects\app");
		fs::create_dir_all(&project).unwrap();
		let own = home.clone();
		let policy = Policy::new(|name| (name == "USERPROFILE").then(|| OsString::from(&own))).unwrap();
		Scene { home, project, policy }
	}

	fn file(&self, below: &str) -> PathBuf {
		let path = self.home.join(below);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(&path, "x").unwrap();
		path
	}

	/// "write", "ask", or why not.
	fn in_project(&self, below: &str) -> String {
		match self.policy.judge_write_in_project(&self.project, below) {
			Ok(ProjectWrite::Write(_)) => "write".into(),
			Ok(ProjectWrite::Ask(_)) => "ask".into(),
			Err(why) => why.to_string(),
		}
	}

	fn outside(&self, path: &Path) -> String {
		match self.policy.judge_write_outside(path) {
			Ok(_) => "ask".into(),
			Err(why) => why.to_string(),
		}
	}
}

impl Drop for Scene {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(self.home.parent().unwrap());
	}
}

/// A link between folders, which needs no administrator.
fn junction(link: &Path, target: &Path) {
	let mut make = Command::new("cmd");
	make.args(["/c", "mklink", "/J"]).arg(link).arg(target);
	assert!(make.output().unwrap().status.success());
}

#[test]
fn a_write_in_the_project_goes_ahead() {
	let scene = Scene::new();
	scene.file(r"Documents\Projects\app\there.txt");
	for below in [
		"there.txt",
		"new.txt",
		r"deep\er\new.txt",
		"with/slashes.txt",
		"THERE.TXT",
	] {
		assert_eq!(scene.in_project(below), "write", "{below}");
	}
}

#[test]
fn what_stays_refused_in_the_project_does_whatever_the_letter_case() {
	let scene = Scene::new();
	fs::create_dir_all(scene.project.join(".git")).unwrap();
	for below in [
		r".git\config",
		r".GIT\config",
		".git/hooks/pre-commit",
		".env",
		r"..\other\a.txt",
		"there.txt:hidden",
		"NUL",
		"C:a.txt",
		".git.",
		r".git \config",
		r"\\?\C:\a.txt",
	] {
		let said = scene.in_project(below);
		assert!(!["write", "ask"].contains(&said.as_str()), "{below}: {said}");
	}
}

#[test]
fn private_and_startup_places_are_refused_and_others_ask() {
	let scene = Scene::new();
	fs::create_dir_all(scene.home.join(r"Documents\elsewhere")).unwrap();
	fs::create_dir_all(scene.home.join(r"AppData\Local\Temp")).unwrap();
	for below in [r"Documents\elsewhere\a.txt", r"AppData\Local\Temp\a.txt"] {
		assert_eq!(scene.outside(&scene.home.join(below)), "ask", "{below}");
	}
	for below in [
		r".ssh\config",
		r"AppData\Roaming\gnupg\a",
		r"AppData\Roaming\Microsoft\Credentials\a",
		r"AppData\Local\Google\Chrome\User Data\a",
		r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\a.cmd",
		r"AppData\Roaming\SomeApp\settings.json",
		r"Documents\PowerShell\profile.ps1",
		r"Documents\WindowsPowerShell\profile.ps1",
		".bashrc",
	] {
		let said = scene.outside(&scene.home.join(below));
		assert_ne!(said, "ask", "{below}");
	}
	for path in [
		r"C:\Windows\a.txt",
		r"C:\Windows\System32\drivers\etc\hosts",
		r"c:\program files\a.txt",
		r"C:\ProgramData\a.txt",
	] {
		assert_ne!(scene.outside(Path::new(path)), "ask", "{path}");
	}
}

#[test]
fn a_junction_out_of_the_project_is_followed_and_refused() {
	let scene = Scene::new();
	scene.file(r".ssh\id");
	fs::create_dir_all(scene.home.join("other")).unwrap();
	junction(&scene.project.join("keys"), &scene.home.join(".ssh"));
	junction(&scene.project.join("out"), &scene.home.join("other"));
	for below in [r"keys\id", r"keys\new", r"out\a.txt"] {
		assert_ne!(scene.in_project(below), "write", "{below}");
	}
}

#[test]
fn another_name_of_a_key_is_known() {
	let scene = Scene::new();
	let key = scene.file(r".ssh\id");
	fs::hard_link(&key, scene.project.join("notes.txt")).unwrap();
	assert_ne!(scene.in_project("notes.txt"), "write");
}

#[test]
fn a_yes_lapses_when_the_folder_was_swapped() {
	let scene = Scene::new();
	scene.file(r".ssh\id");
	let folder = scene.home.join(r"Documents\elsewhere");
	fs::create_dir_all(&folder).unwrap();
	let asked = scene.policy.judge_write_outside(&folder.join("id")).unwrap();
	fs::remove_dir(&folder).unwrap();
	junction(&folder, &scene.home.join(".ssh"));
	assert!(asked.yes(&scene.policy).is_err());
}

/// With this account's real folders, which are larger than a test's.
#[test]
fn judging_is_quick_enough_with_a_real_home_folder() {
	let policy = Policy::new(|name| std::env::var_os(name)).unwrap();
	let scene = Scene::new();
	let started = Instant::now();
	let judged = policy.judge_write_in_project(&scene.project, "a.txt");
	let took = started.elapsed();
	println!("one write judged in {took:?}: {:?}", judged.as_ref().err());
	assert!(judged.is_ok(), "{:?}", judged.err());
	// Every Windows home folder has a link named "Cookies", like a browser's.
	let shouted = PathBuf::from(scene.project.to_str().unwrap().to_uppercase());
	assert!(policy.judge_write_in_project(&shouted, "a.txt").is_ok());
	assert!(took < Duration::from_secs(2), "{took:?}");
}
