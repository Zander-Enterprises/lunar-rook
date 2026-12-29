//! The sandbox that comes with the app: agents' commands run in it without
//! Docker or any setup. Each system has its own way to make one.

use std::path::Path;

#[cfg(unix)]
mod bubblewrap;
#[cfg(unix)]
mod kernel;
#[cfg(unix)]
mod locks;
#[cfg(not(unix))]
mod none;
#[cfg(all(test, unix))]
mod tests;

#[cfg(unix)]
pub use bubblewrap::Sandbox;
#[cfg(not(unix))]
pub use none::Sandbox;

/// What one command gets to see and change.
#[derive(Clone, Copy, Debug)]
pub struct Job<'a> {
	/// The project folders. It may write in them.
	pub folders: &'a [&'a Path],
	/// More folders it may only read, where they exist.
	pub readable: &'a [&'a Path],
	/// Folders of the app's own that it may also write in.
	pub writable: &'a [&'a Path],
	/// Variables besides the usual ones.
	pub env: &'a [(&'a str, &'a Path)],
	/// Without the network.
	pub is_offline: bool,
	/// Names below each project folder that it may not change.
	pub locked: &'a [&'a str],
	/// Where it starts.
	pub cwd: &'a Path,
	pub program: &'a [&'a str],
}
