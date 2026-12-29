//! How the app's processes on one PC talk to each other: by a path that one of
//! them listens at. On Linux that is a socket file. On Windows it is a named
//! pipe, with a file at the path so that `exists` means the same.

#[cfg(unix)]
pub use tokio::net::{UnixListener as LocalListener, UnixStream as LocalStream};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{LocalListener, LocalStream};

use std::io::{self, Read, Write};
use std::path::Path;

/// A connection for code that can wait.
pub trait Blocking: Read + Write {}
impl<T: Read + Write> Blocking for T {}

/// Connects without async. On Linux reads and writes give up after `patience`.
#[cfg(unix)]
pub fn connect_blocking(path: &Path, patience: std::time::Duration) -> io::Result<Box<dyn Blocking>> {
	let stream = std::os::unix::net::UnixStream::connect(path)?;
	stream.set_read_timeout(Some(patience))?;
	stream.set_write_timeout(Some(patience))?;
	Ok(Box::new(stream))
}

#[cfg(windows)]
pub fn connect_blocking(path: &Path, _patience: std::time::Duration) -> io::Result<Box<dyn Blocking>> {
	let pipe = std::fs::OpenOptions::new()
		.read(true)
		.write(true)
		.open(windows::pipe_name(path))?;
	Ok(Box::new(pipe))
}

#[cfg(test)]
mod tests {
	use tokio::io::{AsyncReadExt, AsyncWriteExt};

	use super::*;

	#[tokio::test]
	async fn one_listens_others_connect_and_a_second_listener_is_told() {
		let folder = tempfile::tempdir().unwrap();
		let path = folder.path().join("a.sock");
		assert!(LocalStream::connect(&path).await.is_err());
		let listener = LocalListener::bind(&path).unwrap();
		assert!(path.exists());
		let second = LocalListener::bind(&path).unwrap_err();
		assert_eq!(second.kind(), io::ErrorKind::AddrInUse);

		// Two at once, each with its own answer.
		let server = tokio::spawn(async move {
			for _ in 0..2 {
				let (mut stream, _) = listener.accept().await.unwrap();
				tokio::spawn(async move {
					let mut asked = [0u8; 1];
					stream.read_exact(&mut asked).await.unwrap();
					stream.write_all(&[asked[0] + 1]).await.unwrap();
					stream.flush().await.unwrap();
					// Until the other side has read it and gone.
					let _ = stream.read(&mut asked).await;
				});
			}
		});
		let mut one = LocalStream::connect(&path).await.unwrap();
		let mut two = LocalStream::connect(&path).await.unwrap();
		for (stream, asked) in [(&mut two, 20u8), (&mut one, 10)] {
			stream.write_all(&[asked]).await.unwrap();
			stream.flush().await.unwrap();
			let mut answer = [0u8; 1];
			stream.read_exact(&mut answer).await.unwrap();
			assert_eq!(answer[0], asked + 1);
		}
		server.await.unwrap();
	}
}
