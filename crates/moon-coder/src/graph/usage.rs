//! Counts how chats use a project's graph, to compare later changes with.

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use camino::Utf8Path;
use moon_core::WorkspaceFolderEntry;
use moon_protocol::coder_graph::{GraphChatUsage, GraphUsage};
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

/// What answers told one chat, and what it read. Kept in memory only: the stored
/// file holds no names. The chat, its sub-agents and its calls in flight share
/// it; `None` once the chat is deleted, for good.
#[derive(Debug, Clone)]
pub(crate) struct ChatFiles(Arc<Mutex<Option<Told>>>);

#[derive(Debug, Default)]
struct Told {
	named: HashMap<PathBuf, NamedFile>,
	/// Tokens shown of each file, also of those read before an answer named them.
	read: HashMap<PathBuf, u32>,
	counts: GraphUsage,
}

#[derive(Debug, Default)]
struct NamedFile {
	/// Since an answer named it.
	is_opened: bool,
	/// The whole file. Zero until measured.
	tokens: u32,
}

/// A file a tool read, and how many bytes of it the agent was shown.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FileRead<'a> {
	pub file: &'a Path,
	pub shown: usize,
}

impl ChatFiles {
	pub(crate) fn new() -> Self {
		Self(Arc::new(Mutex::new(Some(Told::default()))))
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

	/// Changes what is kept. `None`, and nothing done, once closed.
	fn update<T>(&self, change: impl FnOnce(&mut Told) -> T) -> Option<T> {
		self.0.lock().ok()?.as_mut().map(change)
	}

	fn remember(&self, named: impl Iterator<Item = PathBuf>) {
		self.update(|told| {
			for file in named {
				told.named.entry(file).or_default();
			}
		});
	}

	/// True the first time the chat opens a file it was told of.
	fn follow(&self, file: &Path, tokens: u32) -> bool {
		let is_first = self.update(|told| {
			let read = told.read.entry(file.to_owned()).or_default();
			*read = read.saturating_add(tokens);
			let named = told.named.get_mut(file);
			named.is_some_and(|named| !std::mem::replace(&mut named.is_opened, true))
		});
		is_first.unwrap_or(false)
	}

	/// What the chat's header shows.
	pub(crate) fn usage(&self) -> GraphChatUsage {
		let usage = self.update(|told| {
			let (mut named_tokens, mut read_tokens) = (0u32, 0u32);
			for (file, named) in &told.named {
				named_tokens = named_tokens.saturating_add(named.tokens);
				// Reading a file twice, or with line numbers, is no more than all of it.
				let read = told.read.get(file).copied().unwrap_or(0).min(named.tokens);
				read_tokens = read_tokens.saturating_add(read);
			}
			GraphChatUsage {
				counts: told.counts,
				named_tokens,
				read_tokens,
			}
		});
		usage.unwrap_or_default()
	}

	/// How many names are held; `None` once closed.
	#[cfg(test)]
	pub(crate) fn held(&self) -> Option<usize> {
		self.0.lock().unwrap().as_ref().map(|told| told.named.len())
	}
}

/// A count being stored. Only tests wait for it.
type Stored = Option<JoinHandle<()>>;

impl CodeGraphs {
	/// Counts one `code_graph` lookup. `None` is one that failed.
	pub(crate) fn count_lookup(&self, chat: &Chat, answer: Option<&Value>) -> Stored {
		let Some(answer) = answer else {
			return self.add(
				chat,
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
		let counted = GraphUsage {
			answered: u32::from(!is_empty),
			empty: u32::from(is_empty),
			without_used_by: u32::from(!is_empty && !has_used_by),
			answer_tokens: tokens_in(answer.to_string().len()),
			..GraphUsage::default()
		};
		self.add(chat, counted)
	}

	/// Notes how large the files are that `answer` named. One whose size the
	/// host can't tell counts as empty, so it never adds to what was avoided.
	pub(crate) async fn measure(&self, chat: &Chat, folder: &WorkspaceFolderEntry, answer: &Value) {
		let root = Path::new(&chat.root);
		for name in index::files_named(answer) {
			let Some(file) = identity(&root.join(&name)) else {
				continue;
			};
			let Ok(found) = folder.host.stat(Utf8Path::new(&name)).await else {
				continue;
			};
			let tokens = tokens_in(usize::try_from(found.size).unwrap_or(usize::MAX));
			chat.files.update(|told| {
				if let Some(named) = told.named.get_mut(&file) {
					named.tokens = tokens;
				}
			});
		}
	}

	/// Counts a tool that worked, if it searched or read a file. `read` is the
	/// file that a read opened. A shell command that does either is not seen.
	pub(crate) fn count_tool(&self, chat: &Chat, tool: &str, read: Option<FileRead>) -> Stored {
		let counted = match tool {
			"grep" | "Glob" | "glob" => GraphUsage {
				searches: 1,
				..GraphUsage::default()
			},
			"read_file" => GraphUsage {
				reads: 1,
				followed: u32::from(read.is_some_and(|read| follow(chat, read))),
				..GraphUsage::default()
			},
			_ => return None,
		};
		self.add(chat, counted)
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

	/// Adds to the chat's counts and to the project's. Those are stored off to the
	/// side, so that no chat waits for the disk.
	fn add(&self, chat: &Chat, counted: GraphUsage) -> Stored {
		chat.files.update(|told| told.counts = sum(told.counts, counted));
		let file = self.usage_path(&chat.project);
		Some(tokio::task::spawn_blocking(move || {
			if let Err(err) = store(&file, counted) {
				tracing::warn!(%err, "a use of the graph couldn't be counted");
			}
		}))
	}
}

fn follow(chat: &Chat, read: FileRead) -> bool {
	identity(read.file).is_some_and(|file| chat.files.follow(&file, tokens_in(read.shown)))
}

/// About four bytes make a token.
pub(super) fn tokens_in(bytes: usize) -> u32 {
	u32::try_from(bytes.div_ceil(4)).unwrap_or(u32::MAX)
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
