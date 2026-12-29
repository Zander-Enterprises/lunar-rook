//! What the rules ask of the operating system about files. The rules are the
//! same everywhere; each system has its own way to answer, and its own places
//! that are private or start programs.

use std::fs::{self, Metadata};
use std::io;
use std::ops::Deref;
use std::path::Path;

#[cfg(unix)]
mod linux;
#[cfg(unix)]
pub use linux::*;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

/// A file's identity, the same under every name it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Id {
	/// The drive it is on.
	drive: u64,
	/// Its number there.
	file: u64,
}

impl Id {
	pub fn of(details: &Details) -> Id {
		details.id
	}
}

/// What there is to know about a file besides its text.
#[derive(Clone, Debug)]
pub struct Details {
	about: Metadata,
	pub id: Id,
	/// How many names it has.
	pub links: u64,
}

impl Details {
	/// Of what `path` leads to.
	pub fn followed(path: &Path) -> io::Result<Details> {
		details(path, fs::metadata(path)?, true)
	}

	/// Of `path` itself, which can be a link.
	pub fn named(path: &Path) -> io::Result<Details> {
		details(path, fs::symlink_metadata(path)?, false)
	}
}

impl Deref for Details {
	type Target = Metadata;

	fn deref(&self) -> &Metadata {
		&self.about
	}
}
