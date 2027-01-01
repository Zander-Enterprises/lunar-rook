//! Keeps the code graph of the open project up to date (ADR 0158), and gives it
//! to the Graph tab.

use std::sync::Arc;
use std::time::Duration;

use moon_core::WorkspaceFolderEntry;
use moon_protocol::coder_graph::{FileGraph, GraphChatUsage, GraphUpdate, GraphUsage, ProjectGraph};
use moon_protocol::work_map::WorkMap;
use moon_protocol::MoonError;
use tokio::sync::watch;
use tokio::time::timeout;

use crate::{emit, AppCore};

const QUIET: Duration = Duration::from_millis(1500);
/// On a project that is never quiet.
const LONGEST_WAIT: Duration = Duration::from_secs(15);

/// Waits for a change and then for a pause in them. False when no more come.
async fn next_batch(changes: &mut watch::Receiver<()>, quiet: Duration) -> bool {
	if changes.changed().await.is_err() {
		return false;
	}
	let pause = async { while let Ok(Ok(())) = timeout(quiet, changes.changed()).await {} };
	let _ = timeout(LONGEST_WAIT, pause).await;
	true
}

pub(crate) fn spawn(app: &AppCore) {
	let mut changes = app.fs_watcher.graph_changes();
	// The remote host can attach its root before starting the event pumps.
	changes.mark_changed();
	let (registry, coder, events) = (app.workspaces.clone(), app.coder.clone(), app.events.clone());
	tokio::spawn(async move {
		coder.graphs().wait_for_sandbox().await;
		while next_batch(&mut changes, QUIET).await {
			let Some(entry) = registry.active_folder().await else {
				continue;
			};
			if !coder.graphs().is_on(&entry) {
				continue;
			}
			let tell = |is_done: bool, error: Option<String>| {
				let folder = entry.folder.path.clone();
				emit(&*events, "graph:updated", &GraphUpdate { folder, is_done, error });
			};
			tell(false, None);
			let refreshed = coder.graphs().refresh(&entry).await;
			tell(true, refreshed.err().map(|err| err.to_string()));
		}
	});
}

async fn folder(app: &AppCore, path: &str) -> Result<Arc<WorkspaceFolderEntry>, MoonError> {
	let found = app.workspaces.folder_for_path(path).await;
	found.ok_or_else(|| MoonError::invalid("that project isn't open"))
}

/// Reading an index of many megabytes would hold other work up.
async fn aside<T: Send + 'static>(
	work: impl FnOnce() -> Result<T, moon_coder::CoderError> + Send + 'static,
) -> Result<T, MoonError> {
	let done = tokio::task::spawn_blocking(work).await;
	done
		.map_err(|err| MoonError::Internal(err.to_string()))?
		.map_err(MoonError::from)
}

pub async fn graph_files(app: &AppCore, path: String) -> Result<ProjectGraph, MoonError> {
	let (entry, graphs) = (folder(app, &path).await?, app.coder.graphs().clone());
	graphs.wait_for_sandbox().await;
	if graphs.is_on(&entry) {
		graphs.ensure_index(&entry).await?;
	}
	aside(move || graphs.files(&entry)).await
}

pub async fn graph_inside(app: &AppCore, path: String, file: String) -> Result<FileGraph, MoonError> {
	let (entry, graphs) = (folder(app, &path).await?, app.coder.graphs().clone());
	graphs.ensure_index(&entry).await?;
	aside(move || graphs.inside(&entry, &file)).await
}

pub async fn graph_usage(app: &AppCore, path: String) -> Result<GraphUsage, MoonError> {
	let (entry, graphs) = (folder(app, &path).await?, app.coder.graphs().clone());
	aside(move || Ok(graphs.usage(&entry.folder.path))).await
}

pub async fn graph_chat_usage(app: &AppCore, session_id: String) -> Result<GraphChatUsage, MoonError> {
	Ok(app.coder.graph_chat_usage(&session_id).await)
}

pub async fn graph_work(app: &AppCore, path: String) -> Result<WorkMap, MoonError> {
	Ok(app.coder.work_map_in(Some(&path)).await?)
}

crate::commands! {
	graph_files([app] path: String),
	graph_inside([app] path: String, file: String),
	graph_usage([app] path: String),
	graph_chat_usage([app] session_id: String),
	graph_work([app] path: String),
}

#[cfg(test)]
mod tests {
	use super::*;

	#[tokio::test]
	async fn edits_during_a_build_collapse_into_one_follow_up() {
		let (tx, mut rx) = watch::channel(());
		let quiet = Duration::from_millis(5);
		tx.send_replace(());
		assert!(next_batch(&mut rx, quiet).await);
		for _ in 0..10 {
			tx.send_replace(());
		}
		assert!(next_batch(&mut rx, quiet).await);
		assert!(!rx.has_changed().unwrap());
		drop(tx);
		assert!(!next_batch(&mut rx, quiet).await);
	}
}
