use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use camino::Utf8Path;
use moon_protocol::local_rook::{LocalRookReply, LocalRookRequest};
use moon_protocol::{MoonError, MoonResult};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

const NOT_INSTALLED: &str =
	"Local Rook is not installed on this PC. Run ./rook install-lunar in the models-rook checkout, then try again.";

pub(super) async fn run(root: &Utf8Path, request: LocalRookRequest) -> MoonResult<LocalRookReply> {
	let home = std::env::home_dir().ok_or_else(|| MoonError::invalid("No home directory."))?;
	let install = home.join(".local/lib/rook-local");
	run_installed(&home, &install, root, request).await
}

async fn run_installed(
	home: &Path,
	install: &Path,
	root: &Utf8Path,
	request: LocalRookRequest,
) -> MoonResult<LocalRookReply> {
	let python = install.join(".venv/bin/python");
	if !python.is_file() {
		return Err(MoonError::HostUnavailable(NOT_INSTALLED.into()));
	}
	let input = serde_json::to_vec(&request).map_err(MoonError::io)?;
	if input.len() > 16000 {
		return Err(MoonError::invalid("Shorten the Local Rook request."));
	}
	// Never resolve an executable or Python import relative to a project.
	let mut child = Command::new(python)
		.current_dir(install)
		.env_clear()
		.env("HOME", home)
		.env("PATH", "/usr/bin:/bin")
		.args(["-I", "lunar.py", root.as_str()])
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.kill_on_drop(true)
		.spawn()
		.map_err(|err| MoonError::HostUnavailable(format!("{NOT_INSTALLED} ({err})")))?;
	let mut stdin = child
		.stdin
		.take()
		.ok_or_else(|| MoonError::internal("No input pipe."))?;
	stdin.write_all(&input).await?;
	drop(stdin);
	let output = tokio::time::timeout(Duration::from_secs(1800), child.wait_with_output())
		.await
		.map_err(|_| MoonError::HostUnavailable("Local Rook timed out. Retry to resume indexing.".into()))??;
	if !output.status.success() {
		let message = String::from_utf8_lossy(&output.stderr);
		return Err(MoonError::HostUnavailable(
			message.lines().last().unwrap_or("Local Rook stopped.").to_owned(),
		));
	}
	serde_json::from_slice(&output.stdout).map_err(MoonError::io)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::host::{LocalHost, WorkspaceHost};

	#[tokio::test]
	async fn a_missing_helper_says_how_to_install_it() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		let missing = temp.path().join("not-installed");
		let err = run_installed(temp.path(), &missing, root, LocalRookRequest::Ask { query: "x".into() })
			.await
			.unwrap_err();
		assert!(matches!(&err, MoonError::HostUnavailable(text) if text.contains("./rook install-lunar")));
	}

	#[tokio::test]
	#[ignore = "requires ./rook install-lunar on this host"]
	async fn installed_local_rook_finds_a_symbol_in_the_active_checkout() {
		let temp = tempfile::tempdir().unwrap();
		let root = temp.path();
		std::fs::write(root.join("demo.py"), "def read_cart(): pass\n").unwrap();
		for args in [["init", "-q"], ["add", "demo.py"]] {
			assert!(std::process::Command::new("git")
				.current_dir(root)
				.args(args)
				.status()
				.unwrap()
				.success());
		}
		let host = LocalHost::new(Utf8Path::from_path(root).unwrap().to_owned());
		let reply = host
			.local_rook(LocalRookRequest::Graph {
				query: "read_cart".into(),
			})
			.await
			.unwrap();
		assert_eq!(reply.text, "definition demo.py:1 read_cart");
		assert!(reply.ticket.is_none());
	}
}
