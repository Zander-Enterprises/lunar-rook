//! Finds the `bash` that agents' commands run in on the user's PC. On Windows
//! it is the one that comes with Git, which the app needs anyway. Agents write
//! the same commands everywhere that way.

use std::path::PathBuf;

/// Where bash is, or what the user can do about it.
#[cfg(unix)]
pub fn find() -> Result<PathBuf, &'static str> {
	Ok("bash".into())
}

/// Never the `bash.exe` in Windows' own folder: that one starts a Linux system,
/// where the project lies at another path.
#[cfg(windows)]
pub fn find() -> Result<PathBuf, &'static str> {
	let beside_git = which::which("git").ok().into_iter().flat_map(|git| beside(&git));
	let usual = [
		("ProgramFiles", r"Git\bin\bash.exe"),
		("LOCALAPPDATA", r"Programs\Git\bin\bash.exe"),
	];
	let usual = usual
		.into_iter()
		.filter_map(|(variable, path)| Some(PathBuf::from(std::env::var_os(variable)?).join(path)));
	beside_git
		.chain(usual)
		.find(|bash| bash.is_file())
		.ok_or("commands need Git for Windows, which isn't installed. It is at https://git-scm.com")
}

/// Where Git's own bash is, going by a `git.exe`: that is in `cmd`, `bin` or
/// `mingw64\bin` of Git's folder.
#[cfg(any(windows, test))]
fn beside(git: &std::path::Path) -> Vec<PathBuf> {
	let above = git.ancestors().skip(2).take(2);
	above.map(|folder| folder.join("bin").join("bash.exe")).collect()
}

#[cfg(test)]
mod tests {
	use std::path::Path;

	use super::*;

	#[test]
	fn gits_bash_is_found_from_each_place_git_can_be_in() {
		let bash = PathBuf::from("Git/bin/bash.exe");
		for git in ["Git/cmd/git.exe", "Git/bin/git.exe", "Git/mingw64/bin/git.exe"] {
			assert!(beside(Path::new(git)).contains(&bash), "{git}");
		}
	}

	#[test]
	fn the_one_found_runs_a_command_in_the_folder_it_is_started_in() {
		let bash = match find() {
			Ok(bash) => bash,
			Err(why) => return eprintln!("skipped: {why}"),
		};
		let folder = tempfile::tempdir().unwrap();
		std::fs::write(folder.path().join("here"), "").unwrap();
		let mut command = std::process::Command::new(bash);
		command.args(["-lc", "ls"]).env("CHERE_INVOKING", "1");
		let output = command.current_dir(folder.path()).output().unwrap();
		assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "here");
	}
}
