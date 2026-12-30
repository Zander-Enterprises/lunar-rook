//! Counts how chats use a project's graph, to compare later changes with.

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use moon_protocol::coder_graph::GraphUsage;
use serde_json::Value;
use tokio::task::JoinHandle;

use super::{index, CodeGraphs};

/// Who a count is for.
#[derive(Debug, Clone)]
pub(crate) struct Chat {
	/// The project the chat is filed under, which gets the totals.
	pub project: String,
	/// The folder it works in, which the files of an answer are below.
	pub root: String,
	pub files: ChatFiles,
}

/// The files answers named to one chat, and whether it opened each since. Kept
/// in memory only: the stored file holds no names. The chat, its sub-agents and
/// its calls in flight share it; `None` once the chat is deleted, for good.
#[derive(Debug, Clone)]
pub(crate) struct ChatFiles(Arc<Mutex<Option<HashMap<PathBuf, bool>>>>);

impl ChatFiles {
	pub(crate) fn new() -> Self {
		Self(Arc::new(Mutex::new(Some(HashMap::new()))))
	}

	/// One that keeps nothing, so that nothing counts as a follow-up.
	pub(crate) fn closed() -> Self {
		Self(Arc::new(Mutex::new(None)))
	}

	/// Drops the names and takes no more.
	pub(crate) fn close(&self) {
		if let Ok(mut files) = self.0.lock() {
			*files = None;
		}
	}

	fn remember(&self, named: impl Iterator<Item = PathBuf>) {
		let Ok(mut files) = self.0.lock() else {
			return;
		};
		let Some(files) = files.as_mut() else {
			return;
		};
		for file in named {
			files.entry(file).or_insert(false);
		}
	}

	/// True the first time the chat opens a file it was told of.
	fn follow(&self, file: &Path) -> bool {
		let Ok(mut files) = self.0.lock() else {
			return false;
		};
		let opened = files.as_mut().and_then(|files| files.get_mut(file));
		opened.is_some_and(|opened| !std::mem::replace(opened, true))
	}

	/// How many names are held; `None` once closed.
	#[cfg(test)]
	pub(crate) fn held(&self) -> Option<usize> {
		self.0.lock().unwrap().as_ref().map(HashMap::len)
	}
}

/// A count being stored. Only tests wait for it.
type Stored = Option<JoinHandle<()>>;

impl CodeGraphs {
	/// Counts one `code_graph` lookup. `None` is one that failed.
	pub(crate) fn count_lookup(&self, chat: &Chat, answer: Option<&Value>) -> Stored {
		let Some(answer) = answer else {
			return self.add(
				&chat.project,
				GraphUsage {
					failed: 1,
					..GraphUsage::default()
				},
			);
		};
		let named = index::files_named(answer);
		let root = Path::new(&chat.root);
		chat
			.files
			.remember(named.iter().filter_map(|file| identity(&root.join(file))));
		let is_empty = answer["found"] == 0;
		let mut matches = answer["matches"].as_array().into_iter().flatten();
		let has_used_by = matches.any(|found| found["used_by"].as_array().is_some_and(|users| !users.is_empty()));
		// About four characters make a token.
		let tokens = u32::try_from(answer.to_string().len().div_ceil(4)).unwrap_or(u32::MAX);
		let counted = GraphUsage {
			answered: u32::from(!is_empty),
			empty: u32::from(is_empty),
			without_used_by: u32::from(!is_empty && !has_used_by),
			answer_tokens: tokens,
			..GraphUsage::default()
		};
		self.add(&chat.project, counted)
	}

	/// Counts a tool that worked, if it searched or read a file. `read` is the
	/// file that a read opened. A shell command that does either is not seen.
	pub(crate) fn count_tool(&self, chat: &Chat, tool: &str, read: Option<&Path>) -> Stored {
		let counted = match tool {
			"grep" | "Glob" | "glob" => GraphUsage {
				searches: 1,
				..GraphUsage::default()
			},
			"read_file" => GraphUsage {
				reads: 1,
				followed: u32::from(read.and_then(identity).is_some_and(|file| chat.files.follow(&file))),
				..GraphUsage::default()
			},
			_ => return None,
		};
		self.add(&chat.project, counted)
	}

	/// The totals of a project.
	pub fn usage(&self, project: &str) -> GraphUsage {
		read(&self.usage_path(project)).unwrap_or_else(|err| {
			tracing::warn!(%err, "the graph's totals can't be read");
			GraphUsage::default()
		})
	}

	pub(super) fn usage_path(&self, project: &str) -> PathBuf {
		self.place(project).join("usage.json")
	}

	/// Stores off to the side, so that no chat waits for the disk.
	fn add(&self, project: &str, counted: GraphUsage) -> Stored {
		let file = self.usage_path(project);
		Some(tokio::task::spawn_blocking(move || {
			if let Err(err) = store(&file, counted) {
				tracing::warn!(%err, "a use of the graph couldn't be counted");
			}
		}))
	}
}

/// A path as a name for a file, from its text alone: the files are the host's to
/// read. `None` with `..` in it, which after a link may lead anywhere, so such a
/// path is never a follow-up.
fn identity(path: &Path) -> Option<PathBuf> {
	let parts = path.components().filter(|part| *part != Component::CurDir);
	let plain = !path.components().any(|part| part == Component::ParentDir);
	plain.then(|| parts.collect())
}

/// Nothing stored, or something damaged, counts from zero.
fn read(file: &Path) -> io::Result<GraphUsage> {
	let stored = match std::fs::read(file) {
		Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(GraphUsage::default()),
		stored => stored?,
	};
	Ok(serde_json::from_slice(&stored).unwrap_or_else(|_| {
		tracing::warn!("the graph's totals are damaged and start from zero");
		GraphUsage::default()
	}))
}

/// Adds to the stored totals. The lock keeps chats, also of other windows,
/// from writing over each other's counts.
fn store(file: &Path, counted: GraphUsage) -> io::Result<()> {
	let place = file.parent().ok_or(io::ErrorKind::NotFound)?;
	std::fs::create_dir_all(place)?;
	let lock = File::create(place.join("usage.lock"))?;
	lock.lock()?;
	let total = sum(read(file)?, counted);
	// Renamed into place, so that no one reads half a file.
	let next = file.with_extension("next");
	std::fs::write(&next, serde_json::to_vec(&total)?)?;
	std::fs::rename(next, file)
}

pub(super) fn sum(one: GraphUsage, other: GraphUsage) -> GraphUsage {
	GraphUsage {
		answered: one.answered.saturating_add(other.answered),
		empty: one.empty.saturating_add(other.empty),
		failed: one.failed.saturating_add(other.failed),
		without_used_by: one.without_used_by.saturating_add(other.without_used_by),
		answer_tokens: one.answer_tokens.saturating_add(other.answer_tokens),
		followed: one.followed.saturating_add(other.followed),
		searches: one.searches.saturating_add(other.searches),
		reads: one.reads.saturating_add(other.reads),
	}
}
