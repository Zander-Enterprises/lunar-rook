//! Gathers what the map of a project's work is made of (ADR 0196): each
//! chat's changed files, and the graph of the checkout it works in.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use futures_util::future::join_all;
use moon_protocol::coder_graph::ProjectGraph;
use moon_protocol::work_map::WorkMap;

use super::session_state::RecentChat;
use super::*;
use crate::work_map::{below, join, Work, MOST_SESSIONS};

/// A commit with slow hooks holds Git up for longer than anyone waits here.
const GIT_LIMIT: Duration = Duration::from_secs(3);

/// The files a chat changed that aren't merged. `unlanded` is what Git says of
/// its checkout, if it can tell, and `is_alone` that no other chat works there.
fn files_of(chat: &RecentChat, root: &str, unlanded: Option<&BTreeSet<String>>, is_alone: bool) -> BTreeSet<String> {
	let recorded = below(root, &chat.past.files);
	match unlanded {
		None => recorded,
		// All of a worktree is its only chat's work, shell edits too.
		Some(unlanded) if is_alone && chat.summary.worktree_root.is_some() => unlanded.clone(),
		// Nothing says whose the others are. In the project's own checkout they
		// can be the user's.
		Some(unlanded) => recorded.intersection(unlanded).cloned().collect(),
	}
}

impl CoderHandle {
	/// Which chats of a folder changed what, what that affects, and where they
	/// meet.
	pub async fn work_map_in(&self, folder: Option<&str>) -> Result<WorkMap, CoderError> {
		let (_, project) = self.state.folder_session_or_active(folder).await?;
		let root_of = |chat: &RecentChat| {
			chat
				.summary
				.worktree_root
				.clone()
				.unwrap_or_else(|| project.to_string())
		};
		let mut chats = self.recent_chats(folder, &HashSet::new()).await?;
		// A worktree that is gone was landed or given up.
		chats.retain(|chat| Path::new(&root_of(chat)).is_dir());
		// A chat that changed files by shell alone has no time of a change.
		let changed_at = |chat: &RecentChat| chat.past.changed_at_ms.unwrap_or(chat.summary.updated_at_ms);
		chats.sort_by_key(|chat| std::cmp::Reverse(changed_at(chat)));

		let mut chats_at: HashMap<String, usize> = HashMap::new();
		for chat in &chats {
			*chats_at.entry(root_of(chat)).or_default() += 1;
		}
		let unlanded = join_all(chats_at.keys().map(|root| self.unlanded_in(root))).await;
		let unlanded: HashMap<&String, Option<BTreeSet<String>>> = chats_at.keys().zip(unlanded).collect();

		let mut graphs: HashMap<String, Arc<ProjectGraph>> = HashMap::new();
		let mut works = Vec::new();
		let mut more_sessions = 0;
		for chat in chats {
			let root = root_of(&chat);
			let in_git = unlanded.get(&root).and_then(Option::as_ref);
			let files = files_of(&chat, &root, in_git, chats_at[&root] == 1);
			if files.is_empty() {
				continue;
			}
			if works.len() == MOST_SESSIONS {
				more_sessions += 1;
				continue;
			}
			if !graphs.contains_key(&root) {
				let graph = self.graph_of_checkout(&root, project.as_str()).await;
				graphs.insert(root.clone(), graph);
			}
			let branch = chat.summary.worktree_branch;
			works.push(Work::new(
				&chat.summary.title,
				chat.facts,
				branch,
				files,
				&graphs[&root],
			));
		}
		Ok(WorkMap {
			has_graph: graphs.values().any(|graph| !graph.files.is_empty()),
			sessions: join(&works),
			more_sessions,
		})
	}

	/// What the checkout at `root` changed that isn't merged. `None` when Git
	/// can't tell in time.
	async fn unlanded_in(&self, root: &str) -> Option<BTreeSet<String>> {
		let entry = self.state.workspaces.folder_for_path(root).await?;
		match tokio::time::timeout(GIT_LIMIT, entry.host.git_unlanded_files()).await {
			Ok(Ok(files)) => files.map(|files| files.into_iter().collect()),
			Ok(Err(err)) => {
				tracing::warn!(%err, "work map: Git can't say what isn't merged");
				None
			}
			Err(_) => {
				tracing::warn!("work map: Git took too long");
				None
			}
		}
	}

	/// The graph of `root`, or the project's while a worktree has none.
	/// Nothing is indexed here: Canopy would wait for it.
	async fn graph_of_checkout(&self, root: &str, project: &str) -> Arc<ProjectGraph> {
		for path in [root, project] {
			let Some(entry) = self.state.workspaces.folder_for_path(path).await else {
				continue;
			};
			let graphs = self.graphs().clone();
			// It reads many megabytes.
			let read = tokio::task::spawn_blocking(move || graphs.stored_files(&entry)).await;
			match read {
				Ok(Ok(graph)) if !graph.files.is_empty() => return Arc::new(graph),
				Ok(Ok(_)) => {}
				Ok(Err(err)) => tracing::warn!(%err, "work map: a graph can't be read"),
				Err(err) => tracing::warn!(%err, "work map: reading a graph broke off"),
			}
		}
		Arc::default()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::progress::Progress;
	use moon_protocol::assistant::RookFacts;

	fn chat(worktree: Option<&str>) -> RecentChat {
		let summary = json!({ "id": "a", "title": "A", "created_at_ms": 1, "updated_at_ms": 1, "worktree_root": worktree });
		RecentChat {
			summary: serde_json::from_value(summary).unwrap(),
			past: Arc::new(Progress {
				files: vec!["/p/mine".into(), "merged".into()],
				..Progress::default()
			}),
			facts: RookFacts::default(),
		}
	}

	#[test]
	fn git_says_what_counts_and_a_shared_checkout_counts_only_the_chats_own() {
		let set = |files: &[&str]| files.iter().map(|file| (*file).to_owned()).collect::<BTreeSet<_>>();
		let unlanded = set(&["mine", "by_shell"]);
		assert_eq!(files_of(&chat(Some("/p")), "/p", Some(&unlanded), true), unlanded);
		// Another chat in that worktree may have made the rest.
		assert_eq!(
			files_of(&chat(Some("/p")), "/p", Some(&unlanded), false),
			set(&["mine"])
		);
		assert_eq!(files_of(&chat(None), "/p", Some(&unlanded), true), set(&["mine"]));
		assert_eq!(files_of(&chat(None), "/p", None, true), set(&["mine", "merged"]));
	}
}
