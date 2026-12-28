//! Where this program is on disk.

use std::io;
use std::path::PathBuf;

/// The path to start another window from. An update replaces the file while
/// this copy runs; Linux then reports the old one as `<path> (deleted)`,
/// and what is at that path now is the new version.
pub fn own_exe() -> io::Result<PathBuf> {
	std::env::current_exe().map(at_its_place)
}

fn at_its_place(path: PathBuf) -> PathBuf {
	if path.exists() {
		return path;
	}
	match path.to_str().and_then(|text| text.strip_suffix(" (deleted)")) {
		Some(original) => PathBuf::from(original),
		None => path,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_replaced_program_is_found_at_its_old_path() {
		let replaced = PathBuf::from("/opt/app/moon-desktop (deleted)");
		assert_eq!(at_its_place(replaced), PathBuf::from("/opt/app/moon-desktop"));
		let running = std::env::current_exe().unwrap();
		assert_eq!(at_its_place(running.clone()), running);
	}
}
