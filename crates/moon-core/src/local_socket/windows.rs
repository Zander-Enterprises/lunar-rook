//! Named pipes that behave like the socket files the app uses on Linux.

use std::io;
use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions};
use tokio::sync::Mutex;
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY};

/// The pipe that stands for a path. Pipes have one flat list of names for the
/// whole PC, so the path is spelled out in it, without what a name can't have.
pub fn pipe_name(path: &Path) -> String {
	let path = path.to_string_lossy().to_lowercase();
	let name: String = path
		.chars()
		.map(|c| if c.is_alphanumeric() || c == '.' { c } else { '-' })
		.collect();
	// Windows allows 256 characters, and the end tells two paths apart.
	let start = name.char_indices().rev().nth(199).map_or(0, |(at, _)| at);
	format!(r"\\.\pipe\rook-ide-{}", &name[start..])
}

#[derive(Debug)]
pub struct LocalListener {
	name: String,
	/// Waits for the next to connect.
	waiting: Mutex<NamedPipeServer>,
}

impl LocalListener {
	/// Listens at `path`. `AddrInUse` if another process does already.
	pub fn bind(path: impl AsRef<Path>) -> io::Result<LocalListener> {
		let path = path.as_ref();
		let name = pipe_name(path);
		let first = ServerOptions::new()
			.first_pipe_instance(true)
			.reject_remote_clients(true)
			.create(&name)
			.map_err(|err| match err.raw_os_error() {
				Some(code) if code == ERROR_ACCESS_DENIED as i32 => io::ErrorKind::AddrInUse.into(),
				_ => err,
			})?;
		std::fs::write(path, "")?;
		Ok(LocalListener {
			name,
			waiting: Mutex::new(first),
		})
	}

	/// The next to connect. The second value stands for its address, which it
	/// has none of.
	pub async fn accept(&self) -> io::Result<(LocalStream, ())> {
		let mut waiting = self.waiting.lock().await;
		waiting.connect().await?;
		let next = ServerOptions::new().reject_remote_clients(true).create(&self.name)?;
		let connected = std::mem::replace(&mut *waiting, next);
		Ok((LocalStream::Server(connected), ()))
	}
}

#[derive(Debug)]
pub enum LocalStream {
	Server(NamedPipeServer),
	Client(NamedPipeClient),
}

impl LocalStream {
	pub async fn connect(path: impl AsRef<Path>) -> io::Result<LocalStream> {
		let name = pipe_name(path.as_ref());
		loop {
			match ClientOptions::new().open(&name) {
				Ok(client) => return Ok(LocalStream::Client(client)),
				// The listener is about to wait for the next.
				Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
					tokio::time::sleep(Duration::from_millis(20)).await;
				}
				Err(err) => return Err(err),
			}
		}
	}
}

/// Hands a call on to whichever end of the pipe this is.
macro_rules! either {
	($stream:expr, $pipe:ident => $call:expr) => {
		match $stream.get_mut() {
			LocalStream::Server($pipe) => $call,
			LocalStream::Client($pipe) => $call,
		}
	};
}

impl AsyncRead for LocalStream {
	fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
		either!(self, pipe => Pin::new(pipe).poll_read(cx, buf))
	}
}

impl AsyncWrite for LocalStream {
	fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
		either!(self, pipe => Pin::new(pipe).poll_write(cx, buf))
	}

	fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
		either!(self, pipe => Pin::new(pipe).poll_flush(cx))
	}

	fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
		either!(self, pipe => Pin::new(pipe).poll_shutdown(cx))
	}
}
