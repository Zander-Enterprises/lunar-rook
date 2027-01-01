//! The code graph: which files and functions of a project use which (ADR
//! 0158). Graphify, a program of others, reads the code. It runs in the app's
//! sandbox without the network, sees the project read-only, and writes only in
//! a folder of the app's own.

mod godot;
mod index;
mod possible;
mod usage;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use camino::Utf8Path;
use moon_core::WorkspaceFolderEntry;
use moon_protocol::coder_graph::{FileGraph, ProjectGraph};
use serde_json::Value;

use crate::error::CoderError;
use crate::sandbox::{Extras, WorkspaceSandbox};
use index::Index;
pub(crate) use usage::{Chat, ChatFiles, FileRead};

/// Weeks old when it was chosen, so that a bad release would have been found.
const VERSION: &str = "0.9.128";
/// Nothing newer is installed with it either.
const NO_NEWER_THAN: &str = "2026-12-08T00:00:00Z";
const INSTALL_LIMIT: Duration = Duration::from_secs(300);
const INDEX_LIMIT: Duration = Duration::from_secs(600);

#[derive(Clone)]
pub struct CodeGraphs {
	/// Holds the program and an index for each project.
	root: PathBuf,
	sandbox: WorkspaceSandbox,
	/// One at a time, on the whole PC as far as this window can tell.
	working: Arc<tokio::sync::Mutex<()>>,
}

impl CodeGraphs {
	pub(crate) fn new(root: PathBuf, sandbox: WorkspaceSandbox) -> CodeGraphs {
		CodeGraphs {
			root,
			sandbox,
			working: Arc::default(),
		}
	}

	pub fn is_on(&self, folder: &WorkspaceFolderEntry) -> bool {
		self.obstacle(folder).is_none()
	}

	/// A workspace may open before its sandbox has finished starting.
	pub async fn wait_for_sandbox(&self) {
		self.sandbox.wait_for_setup().await;
	}

	fn obstacle(&self, folder: &WorkspaceFolderEntry) -> Option<String> {
		if !self.sandbox.takes(folder) {
			return Some("It needs the built-in sandbox, which doesn't work for this folder on this PC.".into());
		}
		if !Path::new("/usr/bin/uv").exists() {
			return Some("It needs the program uv, which isn't installed.".into());
		}
		None
	}

	fn place(&self, folder: &str) -> PathBuf {
		self.root.join(crate::sessions::project_slug(Utf8Path::new(folder)))
	}

	fn index_path(&self, folder: &str) -> PathBuf {
		self.place(folder).join("graphify-out/graph.json")
	}

	fn read(&self, folder: &str) -> Result<Index, CoderError> {
		Index::read(&self.index_path(folder)).map_err(|err| failed(format!("the index can't be read: {err}")))
	}

	/// The files of the project and what uses what.
	pub fn files(&self, folder: &WorkspaceFolderEntry) -> Result<ProjectGraph, CoderError> {
		if let Some(obstacle) = self.obstacle(folder) {
			return Ok(ProjectGraph {
				obstacle: Some(obstacle),
				..ProjectGraph::default()
			});
		}
		self.stored_files(folder)
	}

	/// The same from the index that is there. Only making one needs the sandbox.
	pub(crate) fn stored_files(&self, folder: &WorkspaceFolderEntry) -> Result<ProjectGraph, CoderError> {
		let mut index = self.read(&folder.folder.path)?;
		index.add_links(godot::links(Path::new(&folder.folder.path)));
		let (files, links) = index.files();
		Ok(ProjectGraph {
			is_on: true,
			obstacle: None,
			files,
			links,
		})
	}

	/// The functions and types in one file.
	pub fn inside(&self, folder: &WorkspaceFolderEntry, file: &str) -> Result<FileGraph, CoderError> {
		Ok(self.read(&folder.folder.path)?.inside(file))
	}

	/// What an agent asks: where something is, and what uses it.
	pub(crate) async fn answer(&self, folder: &WorkspaceFolderEntry, name: &str) -> Result<Value, CoderError> {
		self.ensure_index(folder).await?;
		let mut index = self.read(&folder.folder.path)?;
		index.add_links(godot::links(Path::new(&folder.folder.path)));
		let mut told = index.describe(name);
		if let Some(word) = index.word(name) {
			let found = possible::mentions(&folder.folder.path, &word).await;
			possible::add(&mut told, &index, &word, found);
		}
		Ok(told)
	}

	/// Brings the index up to date. Only what changed is read again.
	pub async fn refresh(&self, folder: &WorkspaceFolderEntry) -> Result<(), CoderError> {
		self.build(folder, false).await
	}

	/// The tab or a chat can be first, before the watcher has run.
	pub async fn ensure_index(&self, folder: &WorkspaceFolderEntry) -> Result<(), CoderError> {
		self.build(folder, true).await
	}

	async fn build(&self, folder: &WorkspaceFolderEntry, only_missing: bool) -> Result<(), CoderError> {
		self.wait_for_sandbox().await;
		if let Some(obstacle) = self.obstacle(folder) {
			return Err(failed(obstacle));
		}
		let _one_at_a_time = self.working.lock().await;
		if only_missing && self.index_path(&folder.folder.path).is_file() {
			return Ok(());
		}
		self.install().await?;
		let place = self.place(&folder.folder.path);
		std::fs::create_dir_all(&place).map_err(|err| failed(err.to_string()))?;
		let project = Path::new(&folder.folder.path);
		let program = self.tool().join("bin/graphify");
		let (program, out) = (text(&program)?, text(&place)?);
		let command = [
			"nice",
			"-n",
			"15",
			program,
			"extract",
			".",
			"--code-only",
			"--no-cluster",
			"--max-workers",
			"2",
			"--out",
			out,
		];
		let tool = self.tool();
		let extras = Extras {
			readable: &[project, &tool],
			writable: &[&place],
			env: &[
				("GRAPHIFY_BACKEND", Path::new("none")),
				("GRAPHIFY_QUERY_LOG_DISABLE", Path::new("1")),
				("PYTHONDONTWRITEBYTECODE", Path::new("1")),
			],
		};
		self
			.run(project, &command, &extras, true, INDEX_LIMIT)
			.await
			.map_err(|why| failed(format!("the code couldn't be read: {why}")))
	}

	/// Where this version of the program is.
	fn tool(&self) -> PathBuf {
		self.root.join(format!("graphify-{VERSION}"))
	}

	/// Installs the program, the first time and when the system's Python it was
	/// installed for is gone. This is the only step with the network, and it
	/// sees no project.
	async fn install(&self) -> Result<(), CoderError> {
		let tool = self.tool();
		let is_ready = tool.join("ready").exists() && tool.join("tools/graphifyy/bin/python").exists();
		if is_ready {
			return Ok(());
		}
		let _ = std::fs::remove_dir_all(&tool);
		std::fs::create_dir_all(&tool).map_err(|err| failed(err.to_string()))?;
		let package = format!("graphifyy=={VERSION}");
		let command = [
			"uv",
			"tool",
			"install",
			"--no-config",
			"--no-python-downloads",
			"--link-mode",
			"copy",
			"--exclude-newer",
			NO_NEWER_THAN,
			&package,
		];
		let (tools, bin, cache) = (tool.join("tools"), tool.join("bin"), tool.join("cache"));
		let extras = Extras {
			readable: &[],
			writable: &[&tool],
			env: &[
				("UV_TOOL_DIR", &tools),
				("UV_TOOL_BIN_DIR", &bin),
				("UV_CACHE_DIR", &cache),
			],
		};
		self
			.run(&tool, &command, &extras, false, INSTALL_LIMIT)
			.await
			.map_err(|why| failed(format!("Graphify couldn't be installed: {why}")))?;
		let _ = std::fs::remove_dir_all(cache);
		std::fs::write(tool.join("ready"), VERSION).map_err(|err| failed(err.to_string()))
	}

	async fn run(
		&self,
		cwd: &Path,
		program: &[&str],
		extras: &Extras<'_>,
		is_offline: bool,
		limit: Duration,
	) -> Result<(), String> {
		let command = self
			.sandbox
			.apart(cwd, program, extras, is_offline)
			.ok_or("the built-in sandbox doesn't work on this PC")?
			.map_err(|err| err.to_string())?;
		let mut command = tokio::process::Command::from(command);
		command.stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true);
		let output = tokio::time::timeout(limit, command.output())
			.await
			.map_err(|_| "it took too long".to_owned())?
			.map_err(|err| err.to_string())?;
		if output.status.success() {
			return Ok(());
		}
		let said = String::from_utf8_lossy(&output.stderr);
		let last: Vec<&str> = said.lines().rev().take(3).collect();
		Err(last.into_iter().rev().collect::<Vec<_>>().join("\n"))
	}
}

fn text(path: &Path) -> Result<&str, CoderError> {
	path.to_str().ok_or_else(|| failed("a folder's name is not text"))
}

/// Set only by `scripts/measure-graph`, which compares chats with and without
/// the tool. Not a setting: the graph is always on for users.
const HIDDEN_FOR_MEASURING: &str = "ROOK_MEASURE_WITHOUT_GRAPH";

pub(crate) fn is_hidden() -> bool {
	std::env::var_os(HIDDEN_FOR_MEASURING).is_some_and(|value| value == "1")
}

/// What every agent that has `code_graph` is told (ADR 0195). Not in the base
/// instructions, where the user's own text would replace it.
pub(crate) const RULE: &str = "\n## Finding your way\n\nTo find code or see how it relates (\"what uses X\", \"where is Y\", \"what does this change affect\"), always call `code_graph` first, then read only the lines it points to. Reading or grepping whole files costs context. Use grep for plain text, or when `code_graph` has no answer or says that the index is unavailable.\n";

/// `told` without the lines about a tool that isn't there.
pub(crate) fn without_mentions(told: &str) -> String {
	let lines = told.lines().filter(|line| !line.contains("`code_graph`"));
	lines.collect::<Vec<_>>().join("\n")
}

fn failed(why: impl Into<String>) -> CoderError {
	CoderError::tool_failed("code_graph", why)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod usage_tests;
