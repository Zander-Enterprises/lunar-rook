//! The work folders of the workers and sub-agents a chat started go to the trash
//! with its finished pull request ([ADR 0200](../../../../specs/decisions/0200-pull-request-clean-up.md)).

use moon_core::worktree::current_branch;

use super::pr_cleanup::{free_claimants, project_of_worktree, read_unsaved, trash_folder, Claimant};
use super::resume_goals::latest_goal;
use super::*;
use crate::goal::Goal;
use crate::sessions::PullRequestWork;

/// What was moved, and what should have been but could not.
#[derive(Default)]
pub(super) struct Swept {
	pub trashed: Vec<String>,
	pub failed: Vec<String>,
}

/// Trashes the folders of the chat's agents that are idle and hold nothing but
/// what the pull request's branch has on the remote.
pub(super) async fn sweep(state: &Arc<CoderState>, rt: &Arc<SessionRuntime>, work: &PullRequestWork) -> Swept {
	let (id, own, dir) = {
		let session = rt.session.lock().await;
		let header = &session.header;
		(
			header.id.clone(),
			header.worktree_root.clone(),
			session.session_dir.clone(),
		)
	};
	let registry = state.coordinator_workers.read().await.workers_of(&id);
	// One the user disconnected is theirs, and so is its folder.
	let workers: Vec<String> = registry
		.into_iter()
		.filter_map(|(worker, attached)| attached.then_some(worker))
		.collect();
	let mut roots = Vec::new();
	for worker in &workers {
		roots.extend(folder_of(state, worker).await);
	}
	roots.extend(sub_agent_folders(dir.as_deref(), &id).await);
	roots.sort();
	roots.dedup();
	roots.retain(|root| Some(root) != own.as_ref());

	let mut started: HashSet<String> = workers.into_iter().collect();
	started.insert(id.clone());
	let mut swept = Swept::default();
	for root in roots {
		let Some((branch, claimants)) = idle_and_pushed(state, &root, work, &started, &id).await else {
			continue;
		};
		match trash_folder(state, &root, &branch, &claimants).await {
			Ok(()) => swept.trashed.push(root),
			Err(err) => swept.failed.push(format!("Kept the work folder `{root}`: {err}")),
		}
	}
	swept
}

/// The folder Rook made for a worker, loaded or not. One that only works in a
/// folder that was there already has none.
async fn folder_of(state: &CoderState, worker: &str) -> Option<String> {
	let header = match state.runtime_for_session(worker).await {
		Some((rt, _)) => rt.session.lock().await.header.clone(),
		None => {
			let folder = find_session_folder(state, worker).await?;
			let dir = sessions_dir(&state.coder_sessions_dir, &folder);
			sessions::load(&dir, worker).await.ok()?.header
		}
	};
	header.made_worktree
}

/// The folders made for the chat's `task` sub-agents, as its file has them.
async fn sub_agent_folders(dir: Option<&Utf8Path>, id: &str) -> Vec<String> {
	let Some(dir) = dir else {
		return Vec::new();
	};
	let Ok(loaded) = sessions::load(dir, id).await else {
		return Vec::new();
	};
	let folders = loaded.records.into_iter().filter_map(|record| match record {
		SessionRecord::SubagentSpawned {
			worktree_root,
			worker: false,
			..
		} => worktree_root,
		_ => None,
	});
	folders.collect()
}

/// The branch of `root` and the chats in it, when it may go: every chat in it is
/// one of `started` and at rest, and its work is on the pull request's branch.
async fn idle_and_pushed(
	state: &CoderState,
	root: &str,
	work: &PullRequestWork,
	started: &HashSet<String>,
	asking: &str,
) -> Option<(String, Vec<Claimant>)> {
	project_of_worktree(state, root).await?;
	let claimants = free_claimants(state, root, asking).await.ok()??;
	if !claimants.iter().all(|claimant| started.contains(claimant.id())) {
		return None;
	}
	// A worker that isn't loaded may still have a goal to be taken up again.
	for claimant in claimants.iter().filter(|claimant| !claimant.is_loaded()) {
		if saved_goal(state, claimant).await.is_some_and(|goal| goal.is_active()) {
			return None;
		}
	}
	let branch = current_branch(Utf8Path::new(root))?;
	let unsaved = read_unsaved(root, work).await.ok()?;
	unsaved.is_clean().then_some((branch, claimants))
}

async fn saved_goal(state: &CoderState, claimant: &Claimant) -> Option<Goal> {
	let dir = sessions_dir(&state.coder_sessions_dir, claimant.project());
	let loaded = sessions::load(&dir, claimant.id()).await.ok()?;
	latest_goal(&loaded.records)
}

#[cfg(all(test, unix))]
#[path = "agent_folders_tests.rs"]
mod tests;
