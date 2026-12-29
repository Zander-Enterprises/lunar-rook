//! Which files in the project a command may not change: those that make
//! programs outside the sandbox start something. Git is the main one. The app
//! runs `git status` on the PC by itself, and Git starts what a repository's
//! settings name. See "What could reach out is locked" in
//! specs/decisions/0148-built-in-sandbox.md.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use super::bubblewrap::Args;

/// Below a project folder: where its Git hooks usually are, if not in `.git`.
const HOOKS_IN_PROJECT: &str = ".husky";

/// The files of a worktree in its repository that say where things are. Git
/// takes its settings from the folder that `commondir` names.
const WORKTREE_LINKS: [&str; 3] = ["commondir", "gitdir", "config.worktree"];

/// The project folders of one job, being mounted. Paths are as the job names
/// them, unless called real.
pub struct Locks<'a> {
	args: &'a mut Args,
	/// Folders mounted onto themselves, which can't be moved away.
	pinned: HashSet<PathBuf>,
	/// What is mounted to read only.
	locked: HashSet<PathBuf>,
	/// The Git folders that are done.
	repositories: HashSet<PathBuf>,
}

impl<'a> Locks<'a> {
	pub fn new(args: &'a mut Args) -> Locks<'a> {
		Locks {
			args,
			pinned: HashSet::new(),
			locked: HashSet::new(),
			repositories: HashSet::new(),
		}
	}

	/// Mounts the folders to write in, but for what is locked in them: what
	/// Git starts, and what `names` lists below each.
	pub fn mount(&mut self, folders: &[&Path], names: &[&str]) -> io::Result<()> {
		// An outer folder first, or it would cover the one inside it.
		let mut folders = folders.to_vec();
		folders.sort();
		let mut worktrees = Vec::new();
		for folder in folders {
			let real = folder.canonicalize()?;
			self.write(&real, folder);
			worktrees.extend(self.lock_git_of(&real, folder)?);
			for name in names.iter().chain([&HOOKS_IN_PROJECT]) {
				self.pin(&real, folder, Path::new(name));
			}
		}
		// Last, since each is in a folder that another project locks.
		for own in worktrees {
			self.write(&own, &own);
			for name in WORKTREE_LINKS {
				self.read(&own.join(name), &own.join(name));
			}
		}
		Ok(())
	}

	/// Locks the Git side of a project folder. For a worktree, returns its own
	/// folder in the repository, which it has to write in.
	fn lock_git_of(&mut self, real: &Path, folder: &Path) -> io::Result<Option<PathBuf>> {
		let git = real.join(".git");
		let shown = folder.join(".git");
		match git.symlink_metadata() {
			Ok(meta) if meta.is_dir() => {
				if git.join("HEAD").exists() {
					self.lock_repository(&git, &shown, real, folder)?;
				} else {
					self.read(&git, &shown);
				}
				Ok(None)
			}
			Ok(meta) if meta.is_file() => {
				self.read(&git, &shown);
				let Some(own) = worktree_folder(real) else {
					return Ok(None);
				};
				if let Some(shared) = own.ancestors().nth(2) {
					self.lock_repository(shared, shared, real, folder)?;
				}
				Ok(Some(own))
			}
			Ok(_) => Err(io::Error::other(format!("{} is a link", shown.display()))),
			// Without a repository, an agent could make one here, with settings
			// of its own. An empty folder in its place is none to Git.
			Err(_) => {
				fs::create_dir(&git)?;
				self.read(&git, &shown);
				Ok(None)
			}
		}
	}

	/// Locks what starts programs in the Git folder `real`, for the project
	/// folder `project`.
	fn lock_repository(&mut self, real: &Path, shown: &Path, project: &Path, folder: &Path) -> io::Result<()> {
		let settings = Settings::read(&real.join("config"));
		if let Some(path) = &settings.hooks {
			let path = resolved(project, path);
			self.lock_named(&path, project, folder, |path| fs::create_dir_all(path))?;
		}
		for path in &settings.more {
			let path = resolved(real, path);
			self.lock_named(&path, project, folder, make_file)?;
		}
		if !self.repositories.insert(shown.to_path_buf()) {
			return Ok(());
		}
		self.write(real, shown);
		for name in ["hooks", "worktrees"] {
			if real.join(name).symlink_metadata().is_err() {
				fs::create_dir(real.join(name))?;
			}
		}
		say_where_settings_are(real)?;
		if settings.has_one_per_worktree {
			make_file(&real.join("config.worktree"))?;
		}
		for name in ["config", "config.worktree", "commondir", "hooks", "worktrees"] {
			self.read(&real.join(name), &shown.join(name));
		}
		// Each worktree has a file that says where its repository is.
		for entry in fs::read_dir(real.join("worktrees"))?.flatten() {
			let Some(file) = worktree_file(&entry.path()) else {
				continue;
			};
			if let Ok(below) = file.strip_prefix(project) {
				self.pin(project, folder, below);
			}
		}
		Ok(())
	}

	/// Locks a file or folder in the project that Git's settings name. One that
	/// isn't there is made first, or an agent could make it.
	fn lock_named(
		&mut self,
		path: &Path,
		project: &Path,
		folder: &Path,
		make: fn(&Path) -> io::Result<()>,
	) -> io::Result<()> {
		let Ok(below) = path.strip_prefix(project) else {
			// Outside the project a command can't write.
			return Ok(());
		};
		if path.symlink_metadata().is_err() {
			make(path)?;
		}
		self.pin(project, folder, below);
		Ok(())
	}

	/// Locks `below` in a project folder, if it is there, and pins each folder
	/// above it: a locked file could be moved away with its folder.
	fn pin(&mut self, real: &Path, shown: &Path, below: &Path) {
		if !is_itself(&real.join(below)) {
			return;
		}
		let mut above: Vec<&Path> = below.ancestors().skip(1).collect();
		above.pop();
		for folder in above.into_iter().rev() {
			let place = shown.join(folder);
			if self.locked.contains(&place) {
				return;
			}
			if !self.pinned.contains(&place) {
				self.write(&real.join(folder), &place);
			}
		}
		self.read(&real.join(below), &shown.join(below));
	}

	/// Mounts a folder to write in. It covers what was mounted below it.
	fn write(&mut self, real: &Path, shown: &Path) {
		for done in [&mut self.pinned, &mut self.locked, &mut self.repositories] {
			done.retain(|path| !path.starts_with(shown));
		}
		self.args.mount("--bind", real, shown);
		self.pinned.insert(shown.to_path_buf());
	}

	/// Mounts a file or folder to read only, if it is there.
	fn read(&mut self, real: &Path, shown: &Path) {
		if is_itself(real) {
			self.args.mount("--ro-bind", real, shown);
			self.locked.insert(shown.to_path_buf());
		}
	}
}

/// Whether `path` is there and no link. An agent could have made one to a key,
/// and mounting it would show what it leads to.
fn is_itself(path: &Path) -> bool {
	path.canonicalize().is_ok_and(|found| found == path)
}

/// Makes an empty file, if there is none. Git reads one as no settings, but
/// stops at a folder in its place.
fn make_file(path: &Path) -> io::Result<()> {
	if let Some(folder) = path.parent() {
		fs::create_dir_all(folder)?;
	}
	fs::OpenOptions::new().append(true).create(true).open(path).map(drop)
}

/// Git takes the settings of a repository from the folder that a file
/// `commondir` names, also in a repository that never had one. So it gets one,
/// which names the repository itself and changes nothing, to be locked.
fn say_where_settings_are(git: &Path) -> io::Result<()> {
	let path = git.join("commondir");
	match fs::read_to_string(&path) {
		Ok(named) if named.trim() == "." => Ok(()),
		Ok(_) => Err(io::Error::other(format!(
			"{} makes Git take its settings from another folder",
			path.display()
		))),
		Err(err) if err.kind() == io::ErrorKind::NotFound => fs::write(path, ".\n"),
		Err(err) => Err(err),
	}
}

/// A worktree's own folder in its repository. Only one that names this worktree
/// in turn: the worktree's own file could name any folder.
pub fn worktree_folder(worktree: &Path) -> Option<PathBuf> {
	let named = fs::read_to_string(worktree.join(".git")).ok()?;
	let own = worktree.join(named.strip_prefix("gitdir:")?.trim());
	let own = own.canonicalize().ok()?;
	if worktree_file(&own)? != worktree.join(".git") {
		return None;
	}
	let worktrees = own.parent()?;
	let shared = worktrees.parent()?;
	// Its settings come from the repository it is in.
	let common = fs::read_to_string(own.join("commondir")).ok()?;
	let is_common = own.join(common.trim()).canonicalize().ok()? == shared;
	let is_git = worktrees.ends_with("worktrees") && shared.join("HEAD").is_file() && shared.join("objects").is_dir();
	(is_common && is_git).then_some(own)
}

/// The `.git` file of the worktree that `own`, a folder in its repository, is
/// for.
fn worktree_file(own: &Path) -> Option<PathBuf> {
	let named = fs::read_to_string(own.join("gitdir")).ok()?;
	own.join(named.trim()).canonicalize().ok()
}

/// What a repository's settings say about files that Git starts or reads more
/// settings from.
#[derive(Default)]
struct Settings {
	hooks: Option<PathBuf>,
	more: Vec<PathBuf>,
	has_one_per_worktree: bool,
}

impl Settings {
	/// Reads the one file, without what it includes. Git only parses it here.
	fn read(file: &Path) -> Settings {
		let mut git = Command::new("git");
		git.args(["config", "--no-includes", "--list", "--null", "--file"]);
		let output = git.arg(file).stdin(Stdio::null()).stderr(Stdio::null()).output();
		let listed = output.map(|output| output.stdout).unwrap_or_default();
		let mut settings = Settings::default();
		for entry in String::from_utf8_lossy(&listed).split('\0') {
			let Some((name, value)) = entry.split_once('\n') else {
				continue;
			};
			if name == "core.hookspath" {
				settings.hooks = Some(value.into());
			} else if name == "extensions.worktreeconfig" {
				settings.has_one_per_worktree = value != "false";
			} else if name.starts_with("include") && name.ends_with(".path") {
				settings.more.push(value.into());
			}
		}
		settings
	}
}

/// `path` from `folder`, without the `..` in it. It may not be there yet. Git
/// reads a `~` in front as the home folder.
fn resolved(folder: &Path, path: &Path) -> PathBuf {
	let in_home = path.strip_prefix("~").ok().zip(std::env::home_dir());
	let path = in_home.map_or(folder.join(path), |(below, home)| home.join(below));
	let mut found = PathBuf::new();
	for part in path.components() {
		match part {
			Component::ParentDir => _ = found.pop(),
			Component::CurDir => {}
			part => found.push(part),
		}
	}
	found
}
