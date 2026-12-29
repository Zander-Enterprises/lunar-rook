//! Agents' commands in the sandbox that comes with the app (ADR 0148). It
//! takes the place of the workspace container wherever none is running.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};

use camino::Utf8Path;
use moon_core::WorkspaceFolderEntry;
use moon_gate::Policy;
use moon_sandbox::{Job, Sandbox};

/// The sandbox of a workspace, once it is set up. Until then, and where it
/// doesn't work, there is none, and commands run on the PC after a yes.
#[derive(Clone, Default)]
pub(crate) struct WorkspaceSandbox {
	made: Arc<OnceLock<Sandbox>>,
	starting: Arc<OnceLock<tokio::sync::watch::Receiver<()>>>,
	/// Whether each folder may be shown in it, once asked.
	fit: Arc<Mutex<HashMap<String, bool>>>,
	/// Folders of the app's own that commands may read.
	shown: Arc<Vec<PathBuf>>,
}

/// What a program of the app's own gets besides what every command does.
#[derive(Default)]
pub(crate) struct Extras<'a> {
	pub readable: &'a [&'a Path],
	pub writable: &'a [&'a Path],
	pub env: &'a [(&'a str, &'a Path)],
}

impl WorkspaceSandbox {
	/// One that shows `folder`, which holds what agents are told to use.
	pub fn showing(folder: PathBuf) -> WorkspaceSandbox {
		WorkspaceSandbox {
			shown: Arc::new(vec![folder]),
			..WorkspaceSandbox::default()
		}
	}

	/// Dropping the sender wakes graph readers on both success and failure.
	pub fn start(&self, state: PathBuf) {
		let (done, starting) = tokio::sync::watch::channel(());
		if self.starting.set(starting).is_err() {
			return;
		}
		let sandbox = self.clone();
		std::thread::spawn(move || {
			sandbox.set_up(&state);
			drop(done);
		});
	}

	pub async fn wait_for_setup(&self) {
		if let Some(starting) = self.starting.get() {
			let _ = starting.clone().changed().await;
		}
	}

	/// Makes the sandbox, with its own files below `state`. It starts programs,
	/// so call it off the async runtime.
	pub fn set_up(&self, state: &Path) {
		let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
			tracing::warn!("no home folder is set, so commands run without the sandbox");
			return;
		};
		let path = login_path();
		let owner = git_owner();
		let owner = owner.as_ref().map(|(name, email)| (name.as_str(), email.as_str()));
		match Sandbox::set_up(&home, state, &path, owner) {
			Ok(sandbox) => _ = self.made.set(sandbox),
			Err(err) => tracing::warn!(%err, "the built-in sandbox doesn't work here, so commands ask"),
		}
	}

	/// Whether commands of `folder` run in it.
	pub fn takes(&self, folder: &WorkspaceFolderEntry) -> bool {
		self.made.get().is_some() && self.is_fit(&folder.folder.path)
	}

	/// The command that runs `program` in it, started in `folder`. None where
	/// `takes` says no.
	pub fn command(
		&self,
		folder: &WorkspaceFolderEntry,
		bound: &[Arc<WorkspaceFolderEntry>],
		program: &[&str],
	) -> Option<std::io::Result<Command>> {
		self.command_with(folder, bound, program, &Extras::default())
	}

	/// The same with more shown to it.
	pub fn command_with(
		&self,
		folder: &WorkspaceFolderEntry,
		bound: &[Arc<WorkspaceFolderEntry>],
		program: &[&str],
		extras: &Extras<'_>,
	) -> Option<std::io::Result<Command>> {
		self.with_job(folder, bound, program, extras, |sandbox, job| sandbox.command(job))
	}

	/// The same as a line of shell, for Claude Code to start.
	pub fn shell_line(
		&self,
		folder: &WorkspaceFolderEntry,
		bound: &[Arc<WorkspaceFolderEntry>],
		program: &[&str],
	) -> Option<std::io::Result<String>> {
		self.with_job(folder, bound, program, &Extras::default(), |sandbox, job| {
			sandbox.shell_line(job)
		})
	}

	/// Runs a program of the app's own, which gets no project but what `extras`
	/// shows it. None while there is no sandbox.
	pub fn apart(
		&self,
		cwd: &Path,
		program: &[&str],
		extras: &Extras<'_>,
		is_offline: bool,
	) -> Option<std::io::Result<Command>> {
		let job = Job {
			folders: &[],
			readable: extras.readable,
			writable: extras.writable,
			env: extras.env,
			is_offline,
			locked: &[],
			cwd,
			program,
		};
		Some(self.made.get()?.command(&job))
	}

	fn with_job<T>(
		&self,
		folder: &WorkspaceFolderEntry,
		bound: &[Arc<WorkspaceFolderEntry>],
		program: &[&str],
		extras: &Extras<'_>,
		run: impl FnOnce(&Sandbox, &Job<'_>) -> T,
	) -> Option<T> {
		if !self.takes(folder) {
			return None;
		}
		let cwd = Path::new(&folder.folder.path);
		let mut folders = vec![cwd];
		for other in bound {
			let path = Path::new(&other.folder.path);
			if path != cwd && path.is_dir() && self.is_fit(&other.folder.path) {
				folders.push(path);
			}
		}
		let locked: Vec<&str> = moon_gate::agent_files().collect();
		let shown = self.shown.iter().map(PathBuf::as_path);
		let readable: Vec<&Path> = shown.chain(extras.readable.iter().copied()).collect();
		let job = Job {
			folders: &folders,
			readable: &readable,
			writable: extras.writable,
			env: extras.env,
			is_offline: false,
			locked: &locked,
			cwd,
			program,
		};
		Some(run(self.made.get()?, &job))
	}

	/// A folder that holds the home folder or something private isn't shown:
	/// the sandbox would show all of it.
	fn is_fit(&self, folder: &str) -> bool {
		if let Some(fit) = self.fit.lock().ok().and_then(|fit| fit.get(folder).copied()) {
			return fit;
		}
		let judged = Policy::new(|name| std::env::var_os(name)).and_then(|policy| {
			let real = policy.session_folder(Path::new(folder))?;
			Ok(!policy.holds_home(&real))
		});
		let fit = judged.unwrap_or(false);
		if let Ok(mut known) = self.fit.lock() {
			known.insert(folder.to_owned(), fit);
		}
		fit
	}
}

/// Whether the sandbox keeps its own copy of `path`: only `/tmp`. Everything
/// else outside the project is either the same there or not there at all.
pub(crate) fn has_its_own(path: &Utf8Path) -> bool {
	path.starts_with("/tmp")
}

/// The owner's `PATH`, as their login shell sets it: an app started from the
/// desktop has a shorter one, without their developer tools.
fn login_path() -> String {
	said_by(Command::new("bash").args(["-lc", "printf %s \"$PATH\""]))
		.or_else(|| std::env::var("PATH").ok())
		.unwrap_or_default()
}

/// Who the owner's commits are by, wherever a project doesn't say.
fn git_owner() -> Option<(String, String)> {
	let setting = |name| said_by(Command::new("git").args(["config", "--global", name]));
	Some((setting("user.name")?, setting("user.email")?))
}

fn said_by(command: &mut Command) -> Option<String> {
	let output = command.stdin(std::process::Stdio::null()).output().ok()?;
	let said = String::from_utf8(output.stdout).ok()?.trim().to_owned();
	(output.status.success() && !said.is_empty()).then_some(said)
}
