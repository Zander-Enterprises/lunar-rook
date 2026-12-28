//! Writes paths with `/`, as the app's screens, agents and Linux containers
//! expect them. Windows itself puts `\` between the parts.

use camino::{Utf8Path, Utf8PathBuf};

/// A path below a project's folder, as the rest of the app names it. Elsewhere
/// than on Windows a `\` can be part of a file's name, so it stays.
pub fn forward(path: &str) -> String {
	if cfg!(windows) {
		path.replace('\\', "/")
	} else {
		path.to_owned()
	}
}

/// A path in a Linux container: `below`, which comes from this PC, under
/// `root`, which is the container's.
pub fn in_container(root: &Utf8Path, below: &Utf8Path) -> Utf8PathBuf {
	let root = root.as_str().trim_end_matches('/');
	match below.as_str() {
		"" => root.into(),
		below => format!("{root}/{}", forward(below)).into(),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_container_path_has_the_containers_slashes() {
		let below: Utf8PathBuf = ["server", "src", "main.rs"].iter().collect();
		let whole = in_container("/workspace/app".into(), &below);
		assert_eq!(whole.as_str(), "/workspace/app/server/src/main.rs");
		assert_eq!(
			in_container("/workspace/app".into(), "".into()).as_str(),
			"/workspace/app"
		);
	}

	#[test]
	fn only_windows_reads_a_backslash_as_a_separator() {
		let expected = if cfg!(windows) { "a/b" } else { r"a\b" };
		assert_eq!(forward(r"a\b"), expected);
	}
}
