//! Work folders Rook trashed, commits it saved and branches it removed are
//! deleted for good after 7 days. Folders are noted as they go; a daily look
//! deletes what is due.

use std::sync::atomic::Ordering;
use std::sync::Weak;
use std::time::Duration;

use moon_core::trashed::{self, Note};
use moon_core::worktree::drop_expired_refs;
use moon_core::WorkspaceHost;
use moon_protocol::workspace::FolderOrigin;
use moon_protocol::MoonResult;

use super::*;

/// How long until the next look. A sleeping PC only makes it later.
const BETWEEN_LOOKS: Duration = Duration::from_secs(24 * 60 * 60);

impl CoderHandle {
	/// Moves a work folder to the system's trash and notes it, to delete it there later.
	pub async fn trash_work_folder(&self, host: &dyn WorkspaceHost, path: &Utf8Path) -> MoonResult<()> {
		trash_work_folder(&self.state, host, path).await
	}

	/// Looks for what has expired, now and then daily. Once per process.
	pub fn expire_old_work(&self) {
		if self.state.overseer.get().is_some() || self.state.expiry_started.swap(true, Ordering::SeqCst) {
			return;
		}
		tokio::spawn(look_daily(Arc::downgrade(&self.state)));
	}
}

/// The one way a work folder goes to the trash.
pub(super) async fn trash_work_folder(state: &CoderState, host: &dyn WorkspaceHost, path: &Utf8Path) -> MoonResult<()> {
	// The trash keeps the full name, which can't be read once the folder is gone.
	let full_path = moon_core::canonical(path.as_std_path());
	let before = trashed::now();
	move_to_trash(state, host, path).await?;
	let after = trashed::now();
	let dir = state.coder_sessions_dir.with_file_name(trashed::DIR_NAME);
	let noted = full_path.and_then(|path| trashed::write_note(&dir, &Note { path, before, after }));
	if let Err(err) = noted {
		tracing::warn!(error = %err, folder = %path, "could not note a trashed folder, so it stays in the trash");
	}
	Ok(())
}

async fn move_to_trash(state: &CoderState, host: &dyn WorkspaceHost, path: &Utf8Path) -> MoonResult<()> {
	// Tests never touch the user's trash.
	#[cfg(test)]
	{
		let _ = host;
		let moved = match state.test_trash.get() {
			Some(trash) => trash(path),
			None => Err("this test has no trash".to_owned()),
		};
		moved.map_err(moon_protocol::MoonError::IoError)
	}
	#[cfg(not(test))]
	{
		let _ = state;
		host.trash_path(path).await
	}
}

async fn look_daily(state: Weak<CoderState>) {
	while let Some(alive) = state.upgrade() {
		look(&alive).await;
		// Not held while asleep.
		drop(alive);
		tokio::time::sleep(BETWEEN_LOOKS).await;
	}
}

/// Drops the expired commits of every open project, and the expired folders.
async fn look(state: &CoderState) {
	let folders = state.workspaces.folders().await;
	let projects: Vec<Utf8PathBuf> = folders
		.iter()
		.filter(|entry| !matches!(entry.folder.origin, FolderOrigin::Worktree { .. }))
		.map(|entry| Utf8PathBuf::from(&entry.folder.path))
		.collect();
	let notes = state.coder_sessions_dir.with_file_name(trashed::DIR_NAME);
	let looked = tokio::task::spawn_blocking(move || {
		trashed::look(&notes, trashed::now(), |due_at| {
			for project in projects {
				if let Err(err) = drop_expired_refs(&project, due_at) {
					tracing::warn!(error = %err, project = %project, "could not look for expired commits");
				}
			}
			trashed::expire_system_trash(&notes, due_at);
		});
	});
	if let Err(err) = looked.await {
		tracing::warn!(error = %err, "the look for expired work broke off");
	}
}
