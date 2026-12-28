//! The Trilium server process. One serves every window: whoever finds it
//! gone starts it again.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use tokio::net::UnixStream;

/// A first start also creates the database.
const START_TIMEOUT: Duration = Duration::from_secs(30);

/// `trustedReverseProxy`: a socket has no client address, so the gate says
/// who is calling.
const CONFIG: &str = "[General]\nnoAuthentication=true\n\n[Network]\ntrustedReverseProxy=true\n";

pub struct Engine {
	/// The built server: `main.mjs` with its own `node`.
	app: PathBuf,
	/// Its database, attachments and logs. Not the desktop app's: two
	/// servers must not share one database. They meet through sync.
	data: PathBuf,
	socket: PathBuf,
}

impl Engine {
	/// `runtime` holds the socket; a socket path must stay short, which a
	/// path under the data folder may not.
	pub fn new(app: PathBuf, data: PathBuf, runtime: &Path) -> Self {
		Self {
			app,
			data,
			socket: runtime.join("notes.sock"),
		}
	}

	/// A connection to the server, starting it if needed.
	pub async fn connect(&self) -> io::Result<UnixStream> {
		if let Ok(stream) = UnixStream::connect(&self.socket).await {
			return Ok(stream);
		}
		let (app, data, socket) = (self.app.clone(), self.data.clone(), self.socket.clone());
		tokio::task::spawn_blocking(move || start(&app, &data, &socket))
			.await
			.map_err(io::Error::other)??;
		UnixStream::connect(&self.socket).await
	}
}

/// Starts the server and waits until it listens. The lock makes windows
/// that notice it missing at the same moment start only one.
fn start(app: &Path, data: &Path, socket: &Path) -> io::Result<()> {
	for dir in [Some(data), socket.parent()].into_iter().flatten() {
		private_dir(dir)?;
	}
	let lock = File::create(data.join("lunar.lock"))?;
	lock.lock()?;
	if std::os::unix::net::UnixStream::connect(socket).is_ok() {
		return Ok(());
	}
	// Left by a server that was cut off; it would refuse to listen there.
	match fs::remove_file(socket) {
		Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
		_ => {}
	}
	write_config(data)?;

	let log = data.join("lunar-start.log");
	let exited = launch(app, data, socket, &log)?;
	let deadline = Instant::now() + START_TIMEOUT;
	while Instant::now() < deadline {
		if std::os::unix::net::UnixStream::connect(socket).is_ok() {
			return Ok(());
		}
		if exited.recv_timeout(Duration::from_millis(50)) != Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
			return Err(io::Error::other(format!(
				"the notes program stopped while starting; see {}",
				log.display()
			)));
		}
	}
	Err(io::Error::other(format!(
		"the notes program did not start in time; see {}",
		log.display()
	)))
}

/// Runs the server from a thread that lives as long as it does. Asking the
/// kernel to end the server with us is tied to the *thread* that started
/// it, so a pooled one would take it down when the pool shrinks. The
/// returned channel closes when the server exits.
fn launch(app: &Path, data: &Path, socket: &Path, log: &Path) -> io::Result<std::sync::mpsc::Receiver<()>> {
	let output = OpenOptions::new()
		.create(true)
		.write(true)
		.truncate(true)
		.mode(0o600)
		.open(log)?;
	let mut command = Command::new(app.join("node/bin/node"));
	command
		.arg("main.mjs")
		.current_dir(app)
		.env("TRILIUM_DATA_DIR", data)
		.env("TRILIUM_HOST", socket)
		// Port 0 is how it is told to listen on `TRILIUM_HOST` as a file.
		.env("TRILIUM_PORT", "0")
		.env("TRILIUM_ENV", "production")
		.stdin(Stdio::null())
		.stdout(output.try_clone()?)
		.stderr(output);
	#[cfg(target_os = "linux")]
	{
		let parent = std::process::id();
		// SAFETY: only async-signal-safe calls between fork and exec.
		unsafe {
			command.pre_exec(move || {
				if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
					return Err(io::Error::last_os_error());
				}
				// We may have gone before the line above took effect.
				if u32::try_from(libc::getppid()) != Ok(parent) {
					return Err(io::Error::other("started too late"));
				}
				Ok(())
			});
		}
	}
	let (started_tx, started_rx) = std::sync::mpsc::channel();
	let (exited_tx, exited_rx) = std::sync::mpsc::channel::<()>();
	std::thread::Builder::new().name("notes-engine".into()).spawn(move || {
		let _exited = exited_tx;
		match command.spawn() {
			Ok(mut child) => {
				let _ = started_tx.send(Ok(()));
				let status = child.wait();
				tracing::info!(?status, "notes program ended");
			}
			Err(err) => {
				let _ = started_tx.send(Err(err));
			}
		}
	})?;
	started_rx.recv().map_err(io::Error::other)??;
	Ok(exited_rx)
}

fn private_dir(dir: &Path) -> io::Result<()> {
	fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
	use std::os::unix::fs::PermissionsExt;
	fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

/// Written once, so what the user changes in it later stays.
fn write_config(data: &Path) -> io::Result<()> {
	let path = data.join("config.ini");
	if path.exists() {
		return Ok(());
	}
	fs::write(path, CONFIG)
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::os::unix::fs::PermissionsExt;

	fn app(dir: &Path, script: &str) -> PathBuf {
		let bin = dir.join("app/node/bin");
		fs::create_dir_all(&bin).unwrap();
		fs::write(bin.join("node"), script).unwrap();
		fs::set_permissions(bin.join("node"), fs::Permissions::from_mode(0o755)).unwrap();
		dir.join("app")
	}

	#[tokio::test]
	async fn a_program_that_dies_is_reported_at_once() {
		let dir = tempfile::TempDir::new().unwrap();
		let app = app(dir.path(), "#!/bin/sh\necho broken\nexit 3\n");
		let engine = Engine::new(app, dir.path().join("data"), &dir.path().join("run"));
		let began = Instant::now();
		let err = engine.connect().await.unwrap_err();
		assert!(err.to_string().contains("stopped while starting"), "{err}");
		assert!(began.elapsed() < Duration::from_secs(5));
	}

	#[tokio::test]
	async fn a_missing_program_is_an_error() {
		let dir = tempfile::TempDir::new().unwrap();
		let engine = Engine::new(
			dir.path().join("none"),
			dir.path().join("data"),
			&dir.path().join("run"),
		);
		assert!(engine.connect().await.is_err());
	}

	#[test]
	fn folders_are_private_and_the_config_is_the_users_to_change() {
		let dir = tempfile::TempDir::new().unwrap();
		let data = dir.path().join("data");
		fs::create_dir(&data).unwrap();
		private_dir(&data).unwrap();
		assert_eq!(fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
		write_config(&data).unwrap();
		assert!(fs::read_to_string(data.join("config.ini"))
			.unwrap()
			.contains("noAuthentication=true"));
		fs::write(data.join("config.ini"), "mine").unwrap();
		write_config(&data).unwrap();
		assert_eq!(fs::read_to_string(data.join("config.ini")).unwrap(), "mine");
	}
}
