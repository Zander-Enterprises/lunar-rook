//! The Forgejo login in `~/.config/forgejo/`, where the owner's `forgejo-api`
//! command keeps it: `url` is the server's address, `token` an access token.
//! Rook only reads them (ADR 0193).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use url::Url;

/// How the folder is named in messages.
const SHOWN: &str = "~/.config/forgejo";

/// The server the login is for. It never carries the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedServer {
	/// Without the port, as git remotes name it.
	pub host: String,
	/// `https://host[:port][/path]`, no trailing slash.
	pub root: String,
}

fn folder() -> Option<PathBuf> {
	folder_of(std::env::var_os("XDG_CONFIG_HOME"), std::env::var_os("HOME"))
}

fn folder_of(config: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
	let set = |path: Option<OsString>| path.filter(|path| !path.is_empty()).map(PathBuf::from);
	let config = set(config).or_else(|| set(home).map(|home| home.join(".config")))?;
	Some(config.join("forgejo"))
}

/// The saved server, or `None` without a usable address.
pub fn server() -> Option<SavedServer> {
	server_in(&folder()?)
}

/// The saved token. The error says what to do and holds nothing secret.
pub fn token() -> Result<String, String> {
	let folder = folder().ok_or("no home folder to read the Forgejo login from")?;
	token_in(&folder)
}

/// The address says where the token goes, so nobody else may change it.
fn server_in(folder: &Path) -> Option<SavedServer> {
	let path = folder.join("url");
	let address = std::fs::read_to_string(&path).ok()?;
	if others_may(0o022, folder) || others_may(0o022, &path) {
		tracing::warn!("other users of this PC can change {SHOWN}/url; ignoring it");
		return None;
	}
	let server = parse_address(&address);
	if server.is_none() {
		tracing::warn!("{SHOWN}/url is not a plain https address; ignoring it");
	}
	server
}

/// Accept only a plain `https` address: the token must not travel unencrypted,
/// and a name or query in the address would end up in every link.
fn parse_address(text: &str) -> Option<SavedServer> {
	let url = Url::parse(text.trim()).ok()?;
	let plain =
		url.username().is_empty() && url.password().is_none() && url.query().is_none() && url.fragment().is_none();
	if url.scheme() != "https" || !plain {
		return None;
	}
	Some(SavedServer {
		host: url.host_str()?.to_owned(),
		root: url.as_str().trim_end_matches('/').to_owned(),
	})
}

fn token_in(folder: &Path) -> Result<String, String> {
	let path = folder.join("token");
	let text =
		std::fs::read_to_string(&path).map_err(|err| format!("no access token in {SHOWN}/token ({})", err.kind()))?;
	if others_may(0o077, &path) {
		return Err(format!(
			"other users of this PC can read {SHOWN}/token. Run `chmod 600 {SHOWN}/token`"
		));
	}
	let token = text.trim();
	if token.is_empty() || !token.chars().all(|character| character.is_ascii_graphic()) {
		return Err(format!("{SHOWN}/token does not hold an access token"));
	}
	Ok(token.to_owned())
}

/// Whether the file gives others any of these rights. One that can't be
/// looked at counts as such, so that it is refused.
#[cfg(unix)]
fn others_may(rights: u32, path: &Path) -> bool {
	use std::os::unix::fs::PermissionsExt;
	std::fs::metadata(path).map_or(true, |found| found.permissions().mode() & rights != 0)
}

/// Windows keeps a user's own folder private by itself.
#[cfg(not(unix))]
fn others_may(_rights: u32, _path: &Path) -> bool {
	false
}

#[cfg(test)]
mod tests {
	use super::*;

	fn address(text: &str) -> Option<(String, String)> {
		parse_address(text).map(|server| (server.host, server.root))
	}

	#[test]
	fn an_address_keeps_its_folder_and_port() {
		let server = |host: &str, root: &str| Some((host.to_owned(), root.to_owned()));
		assert_eq!(
			address("https://git.example.com/git/\n"),
			server("git.example.com", "https://git.example.com/git")
		);
		assert_eq!(
			address("https://Git.Example.com:8443"),
			server("git.example.com", "https://git.example.com:8443")
		);
	}

	#[test]
	fn an_address_that_could_leak_the_token_is_refused() {
		for text in [
			"http://git.example.com",
			"ssh://git.example.com",
			"https://name@git.example.com",
			"https://name:word@git.example.com",
			"https://git.example.com/?to=elsewhere",
			"https://git.example.com/#part",
			"git.example.com",
			"",
		] {
			assert_eq!(address(text), None, "{text}");
		}
	}

	#[test]
	fn the_folder_follows_the_settings_of_the_desktop() {
		let folder = |config: Option<&str>, home: Option<&str>| folder_of(config.map(Into::into), home.map(Into::into));
		assert_eq!(folder(Some("/c"), Some("/h")), Some("/c/forgejo".into()));
		for config in [None, Some("")] {
			assert_eq!(folder(config, Some("/h")), Some("/h/.config/forgejo".into()));
			assert_eq!(folder(config, None), None);
			assert_eq!(folder(config, Some("")), None);
		}
	}

	#[cfg(unix)]
	mod files {
		use std::os::unix::fs::PermissionsExt;

		use super::super::{others_may, server_in, token_in};

		fn allow(path: &std::path::Path, mode: u32) {
			std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
		}

		#[test]
		fn an_address_that_others_can_change_is_ignored() {
			let folder = tempfile::tempdir().unwrap();
			let url = folder.path().join("url");
			assert_eq!(server_in(folder.path()), None, "no file");
			std::fs::write(&url, "https://git.example.com/git\n").unwrap();
			allow(&url, 0o644);
			assert!(server_in(folder.path()).is_some());
			for mode in [0o646, 0o664] {
				allow(&url, mode);
				assert_eq!(server_in(folder.path()), None, "the file, {mode:o}");
			}
			allow(&url, 0o644);
			for mode in [0o707, 0o770] {
				allow(folder.path(), mode);
				assert_eq!(server_in(folder.path()), None, "the folder, {mode:o}");
			}
			allow(folder.path(), 0o700);
			std::fs::write(&url, "http://git.example.com").unwrap();
			assert_eq!(server_in(folder.path()), None, "not https");
		}

		#[test]
		fn a_file_that_cannot_be_looked_at_is_refused() {
			assert!(others_may(0o077, std::path::Path::new("/no/such/file")));
		}

		fn saved(text: &str, mode: u32) -> Result<String, String> {
			let folder = tempfile::tempdir().unwrap();
			let path = folder.path().join("token");
			std::fs::write(&path, text).unwrap();
			allow(&path, mode);
			token_in(folder.path())
		}

		#[test]
		fn a_private_token_is_read_without_its_line_break() {
			assert_eq!(saved("abc123\n", 0o600), Ok("abc123".to_owned()));
		}

		#[test]
		fn a_token_that_others_can_read_is_refused_without_naming_it() {
			for mode in [0o640, 0o604, 0o660] {
				let err = saved("abc123", mode).unwrap_err();
				assert!(err.contains("chmod 600"), "{err}");
				assert!(!err.contains("abc123"), "{err}");
			}
		}

		#[test]
		fn a_file_without_one_token_is_refused_without_quoting_it() {
			for text in ["", "  \n", "two words", "two\nlines", "caf\u{e9}"] {
				let err = saved(text, 0o600).unwrap_err();
				assert!(err.ends_with("does not hold an access token"), "{err}");
			}
		}

		#[test]
		fn a_missing_token_says_where_it_belongs() {
			let folder = tempfile::tempdir().unwrap();
			assert!(token_in(folder.path()).unwrap_err().contains("~/.config/forgejo/token"));
			// Not text at all.
			std::fs::write(folder.path().join("token"), [0xff, 0xfe]).unwrap();
			assert!(token_in(folder.path()).is_err());
		}
	}
}
