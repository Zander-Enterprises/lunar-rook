use std::time::Duration;

use moon_protocol::fs::CodeGraphUpdate;
use tokio::sync::watch;
use tokio::time::timeout;

use crate::{emit, AppCore};

// A watch channel retains changes during an index run without queuing
// a new subprocess for every save. Bound the delay on busy checkouts.
async fn next_batch(changes: &mut watch::Receiver<()>, quiet: Duration) -> bool {
	if changes.changed().await.is_err() {
		return false;
	}
	let drain = async {
		while let Ok(next) = timeout(quiet, changes.changed()).await {
			if next.is_err() {
				return false;
			}
		}
		true
	};
	timeout(Duration::from_secs(10), drain).await.unwrap_or(true)
}

pub(crate) fn spawn(app: &AppCore) {
	let Some(id) = app.workspace_id.clone() else {
		return;
	};
	let mut changes = app.fs_watcher.graph_changes();
	let registry = app.workspaces.clone();
	let dir = app.workspaces_dir.clone();
	let events = app.events.clone();
	tokio::spawn(async move {
		// Remote startup may have attached the watcher before the pumps.
		changes.mark_changed();
		while next_batch(&mut changes, Duration::from_millis(1200)).await {
			let Some(entry) = registry.active_folder().await else {
				continue;
			};
			let result = match moon_core::session::load(&dir, &id).await {
				Ok(session) if session.coder_mcp.is_enabled("graphify") => entry.host.refresh_code_graph(false).await,
				Ok(_) => continue,
				Err(err) => Err(err),
			};
			let folder = entry.folder.path.clone();
			let error = result.err().map(|err| {
				tracing::warn!(%folder, %err, "Graphify update failed");
				err.to_string()
			});
			emit(&*events, "graph:updated", &CodeGraphUpdate { folder, error });
		}
	});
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

	#[tokio::test]
	#[ignore = "requires uvx and Graphify"]
	async fn graph_tracks_real_edits_without_a_feedback_loop() {
		use std::sync::Arc;
		use tokio::sync::mpsc;

		struct Updates(mpsc::UnboundedSender<serde_json::Value>);
		impl crate::EventSink for Updates {
			fn emit(&self, name: &str, value: serde_json::Value) {
				if name == "graph:updated" {
					self.0.send(value).unwrap();
				}
			}
		}

		let (tx, mut rx) = mpsc::unbounded_channel();
		let (app, _data) = crate::tests::app_with_events(Arc::new(Updates(tx)));
		let project = tempfile::tempdir().unwrap();
		let root = project.path().canonicalize().unwrap();
		let file = root.join("main.rs");
		std::fs::write(&file, "fn before_edit() {}").unwrap();
		let entry = app
			.workspaces
			.add_folder(root.clone().try_into().unwrap())
			.await
			.unwrap();
		spawn(&app);
		app.fs_watcher.set_root(Some(root));
		for symbol in ["before_edit", "after_edit"] {
			let update = timeout(Duration::from_secs(60), rx.recv()).await.unwrap().unwrap();
			assert!(update["error"].is_null(), "{update}");
			let graph = entry.host.code_graph(false).await.unwrap().unwrap();
			assert!(graph.nodes.iter().any(|node| node.label.contains(symbol)));
			if symbol == "before_edit" {
				std::fs::write(&file, "fn after_edit() {}").unwrap();
			}
		}
		assert!(timeout(Duration::from_secs(3), rx.recv()).await.is_err());
	}
}
