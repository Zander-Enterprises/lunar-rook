//! The sandbox that comes with the app: agents' commands run in it without
//! Docker or any setup. It is made with bubblewrap (`bwrap`), which WebKitGTK,
//! and so this app, already needs. See
//! specs/decisions/0148-built-in-sandbox.md.

mod kernel;
#[cfg(test)]
mod tests;

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// By its full path: a `bwrap` found through `PATH` could be anyone's.
const BWRAP: &str = "/usr/bin/bwrap";

/// What programs need of `/etc` to start, to know the user, and to find and
/// trust servers. The rest stays out.
const ETC: [&str; 16] = [
	"alternatives",
	"ca-certificates",
	"crypto-policies",
	"fonts",
	"group",
	"host.conf",
	"hosts",
	"ld.so.cache",
	"ld.so.conf",
	"ld.so.conf.d",
	"localtime",
	"nsswitch.conf",
	"passwd",
	"pki",
	"resolv.conf",
	"ssl",
];

/// Developer tools kept in the home folder, to read only. Folders that hold
/// programs and nothing else: `~/.cargo` itself has a sign-in beside its `bin`.
const HOME_TOOLS: [&str; 11] = [
	".bun/bin",
	".cargo/bin",
	".deno/bin",
	".local/share/fnm",
	".local/share/mise/installs",
	".local/share/uv",
	".nvm/versions",
	".pyenv/versions",
	".rustup",
	".volta/tools",
	"go/bin",
];

/// The Git files that can start a program on the PC, outside the sandbox.
const GIT_STARTERS: [&str; 2] = ["hooks", "config"];

/// The sandbox of one workspace.
#[derive(Clone, Debug)]
pub struct Sandbox {
	/// The owner's home folder. Inside, an empty one stands in its place.
	home: PathBuf,
	/// Where that stand-in and the sandbox's `/tmp` are kept between commands.
	state: PathBuf,
	/// Where programs are looked for, only in folders the sandbox shows.
	path: OsString,
}

/// What one command gets to see and change.
#[derive(Clone, Copy, Debug)]
pub struct Job<'a> {
	/// The project folders. It may write in them.
	pub folders: &'a [&'a Path],
	/// More folders it may only read, where they exist.
	pub readable: &'a [&'a Path],
	/// Names below each project folder that it may not change.
	pub locked: &'a [&'a str],
	/// Where it starts.
	pub cwd: &'a Path,
	pub program: &'a [&'a str],
}

impl Sandbox {
	/// Sets the sandbox up below `state`, and starts a program in it to see
	/// that it works on this PC. `path` is the owner's own `PATH`.
	pub fn set_up(home: &Path, state: &Path, path: &str, git_identity: Option<(&str, &str)>) -> io::Result<Sandbox> {
		for folder in ["home", "tmp"] {
			fs::create_dir_all(state.join(folder))?;
		}
		let git = git_identity.map_or(String::new(), |(name, email)| {
			format!("[user]\n\tname = {}\n\temail = {}\n", quoted(name), quoted(email))
		});
		fs::write(state.join("gitconfig"), git)?;
		let sandbox = Sandbox {
			home: home.to_path_buf(),
			state: state.canonicalize()?,
			path: shown_path(home, path),
		};
		let trial = Job {
			folders: &[],
			readable: &[],
			locked: &[],
			cwd: Path::new("/tmp"),
			program: &["true"],
		};
		let ended = sandbox.command(&trial)?.status()?;
		if !ended.success() {
			return Err(io::Error::other(format!("bwrap could not start a program: {ended}")));
		}
		Ok(sandbox)
	}

	/// The command that starts the sandbox and the job in it.
	pub fn command(&self, job: &Job<'_>) -> io::Result<Command> {
		let mut command = Command::new(BWRAP);
		command.args(self.args(job)?).stdin(Stdio::null());
		kernel::close_off(&mut command);
		Ok(command)
	}

	/// The same as one line of shell, for a program that starts it itself. It
	/// lacks what `kernel` does.
	pub fn shell_line(&self, job: &Job<'_>) -> io::Result<String> {
		let mut line = vec![BWRAP.to_owned()];
		for arg in self.args(job)? {
			let arg = arg.into_string().map_err(|_| io::Error::other("a path is not text"))?;
			line.push(shell_quoted(&arg));
		}
		Ok(line.join(" "))
	}

	fn args(&self, job: &Job<'_>) -> io::Result<Vec<OsString>> {
		let mut args = Args::default();
		// A session of its own keeps it off the terminal the app was started
		// from, and it ends with whoever started it.
		args.flags(&["--unshare-all", "--share-net", "--die-with-parent", "--new-session"]);
		self.system(&mut args);
		self.home_folder(&mut args);
		for folder in job.readable {
			args.mount("--ro-bind-try", folder, folder);
		}
		// An outer folder first, with its locks, or either would cover the one
		// inside it: a worktree can be in a locked folder of its project.
		let mut folders = job.folders.to_vec();
		folders.sort();
		for folder in &folders {
			args.mount("--bind", &folder.canonicalize()?, folder);
			lock(&mut args, folder, job.locked)?;
		}
		self.variables(&mut args);
		args.0.extend(["--remount-ro".into(), "/".into()]);
		args.0.extend(["--chdir".into(), job.cwd.into(), "--".into()]);
		args.flags(job.program);
		Ok(args.0)
	}

	fn system(&self, args: &mut Args) {
		args.mount("--ro-bind", Path::new("/usr"), Path::new("/usr"));
		for name in ["/bin", "/sbin", "/lib", "/lib64"] {
			let name = Path::new(name);
			match fs::read_link(name) {
				Ok(target) => args.mount("--symlink", &target, name),
				Err(_) => args.mount("--ro-bind-try", name, name),
			}
		}
		args.mount("--ro-bind-try", Path::new("/opt"), Path::new("/opt"));
		for name in ETC {
			let path = Path::new("/etc").join(name);
			args.mount("--ro-bind-try", &path, &path);
		}
		args.flags(&["--proc", "/proc", "--dev", "/dev"]);
		args.mount("--bind", &self.state.join("tmp"), Path::new("/tmp"));
	}

	fn home_folder(&self, args: &mut Args) {
		args.mount("--bind", &self.state.join("home"), &self.home);
		args.mount(
			"--ro-bind",
			&self.state.join("gitconfig"),
			&self.home.join(".gitconfig"),
		);
		for tool in HOME_TOOLS {
			let tool = self.home.join(tool);
			args.mount("--ro-bind-try", &tool, &tool);
		}
	}

	/// Nothing of the app's own environment goes in: it can hold keys.
	fn variables(&self, args: &mut Args) {
		args.flags(&["--clearenv"]);
		args.variable("PATH", &self.path);
		args.variable("HOME", self.home.as_os_str());
		args.variable("TMPDIR", "/tmp".as_ref());
		for name in ["LANG", "LC_ALL", "USER", "LOGNAME", "TZ"] {
			if let Some(value) = std::env::var_os(name) {
				args.variable(name, &value);
			}
		}
	}
}

#[derive(Default)]
struct Args(Vec<OsString>);

impl Args {
	fn flags(&mut self, flags: &[&str]) {
		self.0.extend(flags.iter().map(OsString::from));
	}

	fn mount(&mut self, how: &str, from: &Path, to: &Path) {
		self.0.extend([how.into(), from.into(), to.into()]);
	}

	fn variable(&mut self, name: &str, value: &OsStr) {
		self.0.extend(["--setenv".into(), name.into(), value.into()]);
	}
}

/// Makes what could reach out of the sandbox unwritable in `folder`: what Git
/// starts on the PC, and the files named in `locked`.
fn lock(args: &mut Args, folder: &Path, locked: &[&str]) -> io::Result<()> {
	let real = folder.canonicalize()?;
	let git = folder.join(".git");
	match git.symlink_metadata() {
		Ok(meta) if meta.is_dir() => lock_git(args, &real.join(".git"), &git)?,
		Ok(meta) if meta.is_file() => {
			// A worktree: its repository is elsewhere, and this file says where.
			args.mount("--ro-bind", &real.join(".git"), &git);
			if let Some(shared) = shared_git_folder(&real) {
				lock_git(args, &shared, &shared)?;
			}
		}
		_ => {}
	}
	for name in locked {
		read_only(args, &real, folder, name);
	}
	Ok(())
}

/// Mounts the Git folder onto itself, so that it can't be moved away with its
/// locked files in it and a new one put in its place.
fn lock_git(args: &mut Args, real: &Path, shown: &Path) -> io::Result<()> {
	args.mount("--bind", real, shown);
	let hooks = real.join("hooks");
	if hooks.symlink_metadata().is_err() {
		fs::create_dir(&hooks)?;
	}
	for name in GIT_STARTERS {
		read_only(args, real, shown, name);
	}
	Ok(())
}

/// Locks `name` in `real`, if it is there. Not through a link: an agent could
/// have made one to a key, and mounting it would show what it leads to.
fn read_only(args: &mut Args, real: &Path, shown: &Path, name: &str) {
	let path = real.join(name);
	if path.canonicalize().is_ok_and(|found| found == path) {
		args.mount("--ro-bind", &path, &shown.join(name));
	}
}

/// The Git folder a worktree shares with its repository. Only one that names
/// this worktree in turn: the worktree's own file could name any folder.
fn shared_git_folder(worktree: &Path) -> Option<PathBuf> {
	let named = fs::read_to_string(worktree.join(".git")).ok()?;
	let own = worktree.join(named.strip_prefix("gitdir:")?.trim());
	let own = own.canonicalize().ok()?;
	let back = fs::read_to_string(own.join("gitdir")).ok()?;
	let back = own.join(back.trim()).canonicalize().ok()?;
	if back != worktree.join(".git") {
		return None;
	}
	let worktrees = own.parent()?;
	let shared = worktrees.parent()?;
	let is_git = worktrees.ends_with("worktrees") && shared.join("HEAD").is_file() && shared.join("objects").is_dir();
	is_git.then(|| shared.to_path_buf())
}

/// The folders of `path` that the sandbox shows, and the system's own.
fn shown_path(home: &Path, path: &str) -> OsString {
	let shown = |folder: &Path| {
		folder.starts_with("/usr")
			|| folder.starts_with("/opt")
			|| HOME_TOOLS.iter().any(|tool| folder.starts_with(home.join(tool)))
	};
	let mut folders: Vec<PathBuf> = std::env::split_paths(path).filter(|folder| shown(folder)).collect();
	let usual = [
		home.join(".cargo/bin"),
		"/usr/local/bin".into(),
		"/usr/bin".into(),
		"/bin".into(),
	];
	for folder in usual {
		if !folders.contains(&folder) {
			folders.push(folder);
		}
	}
	std::env::join_paths(folders).unwrap_or_else(|_| "/usr/bin:/bin".into())
}

/// A value for a Git settings file.
fn quoted(value: &str) -> String {
	let value = value.replace(['\n', '\r'], " ");
	format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn shell_quoted(text: &str) -> String {
	format!("'{}'", text.replace('\'', r"'\''"))
}
