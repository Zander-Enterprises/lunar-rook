//! Work folders a chat adds with `git worktree add`, as Claude Code and OpenCode
//! do: their tools stay put, so nothing else ties the folder to the chat (ADR 0200).

use std::time::{Duration, SystemTime};

use moon_core::worktree::current_branch;

use super::pr_cleanup::{edit_header, project_of_worktree};
use super::*;
use crate::sessions::AddedWorktree;

/// File times come from a coarser clock than the one the turn's start is read from.
const CLOCK_SLACK: Duration = Duration::from_secs(1);

/// Notes when the turn began, and tells the agent with its newest message of a
/// folder of its own that has gone to the trash.
pub(super) async fn start_turn(rt: &SessionRuntime) {
	*rt.turn_started.lock().unwrap_or_else(|err| err.into_inner()) = Some(SystemTime::now());
	notice_made_again(rt).await;
	let mut session = rt.session.lock().await;
	let session = &mut *session;
	// Only what the model reads: the transcript keeps the message as typed.
	let Some(ChatMessage::User { content, .. }) = session.messages.last_mut() else {
		return;
	};
	// Once for as long as the chat is loaded: after a restart it is told again.
	let mut told = rt.told_trashed.lock().unwrap_or_else(|err| err.into_inner());
	for added in &session.header.added_worktrees {
		let Some(note) = note_of(added) else {
			continue;
		};
		if told.insert(added.path.clone()) {
			content.push_str(&note);
		}
	}
}

/// A trashed folder that is there again is the chat's as before.
async fn notice_made_again(rt: &SessionRuntime) {
	let is_back = |added: &AddedWorktree| added.trashed_branch.is_some() && Utf8Path::new(&added.path).exists();
	if !rt.session.lock().await.header.added_worktrees.iter().any(is_back) {
		return;
	}
	edit_header(rt, |header| {
		for added in header.added_worktrees.iter_mut().filter(|added| is_back(added)) {
			added.trashed_branch = None;
			rt.told_trashed
				.lock()
				.unwrap_or_else(|err| err.into_inner())
				.remove(&added.path);
		}
	})
	.await;
}

fn note_of(added: &AddedWorktree) -> Option<String> {
	let AddedWorktree { path, trashed_branch } = added;
	let branch = trashed_branch.as_ref()?;
	Some(format!(
		"\n\n(Rook: the work folder `{path}` you added is in the system's trash, its pull request being complete. Before \
		 you edit anything there, make it again: `git worktree add \"{path}\" {branch}`.)"
	))
}

/// Records the folders a finished command of the chat's has added to its project.
pub(super) async fn note_added(rt: &SessionRuntime, tool: &str, arguments: &str) {
	// A command that failed may still have added one; what is on disk decides.
	if !matches!(tool, "bash" | "Bash") {
		return;
	}
	let Some(command) = crate::progress::command_in(arguments) else {
		return;
	};
	let project = {
		let session = rt.session.lock().await;
		// A reviewer makes none of its own.
		if session.header.review.is_some() {
			return;
		}
		session.header.cwd.clone()
	};
	let Some(started) = *rt.turn_started.lock().unwrap_or_else(|err| err.into_inner()) else {
		return;
	};
	let made: Vec<String> = paths_added(&command, &project)
		.into_iter()
		.filter(|path| is_made_since(Utf8Path::new(path), started))
		.collect();
	if made.is_empty() {
		return;
	}
	edit_header(rt, |header| {
		for path in made {
			header.added_worktrees.retain(|added| added.path != path);
			header.added_worktrees.push(AddedWorktree {
				path,
				trashed_branch: None,
			});
		}
	})
	.await;
}

/// The folders under the project's `.worktrees/` that `command` asks git to add.
fn paths_added(command: &str, project: &str) -> Vec<String> {
	let adds = command.split("worktree add").skip(1);
	let lines = adds.filter_map(|rest| rest.split(['\n', ';', '&', '|', '>']).next());
	lines.filter_map(|args| path_in(args, project)).collect()
}

fn path_in(args: &str, project: &str) -> Option<String> {
	let (before, after) = args.split_once(".worktrees/")?;
	let before_relative = before.strip_suffix("./").unwrap_or(before);
	let is_relative = before_relative.ends_with([' ', '"', '\'']);
	let is_absolute = before.strip_suffix('/').is_some_and(|dir| dir.ends_with(project));
	let is_plain = |c: &char| c.is_ascii_alphanumeric() || "._-".contains(*c);
	let name: String = after.chars().take_while(is_plain).collect();
	let is_ours = (is_relative || is_absolute) && !project.is_empty();
	let is_name = !name.is_empty() && !name.starts_with('.');
	(is_ours && is_name).then(|| format!("{project}/{}/{name}", moon_core::WORKTREES_DIR_NAME))
}

/// Whether a linked worktree appeared at `path` after `started`. A folder that
/// was there before is not the command's, whatever the command says.
fn is_made_since(path: &Utf8Path, started: SystemTime) -> bool {
	let Ok(link) = std::fs::metadata(path.join(".git")) else {
		return false;
	};
	let since = started.checked_sub(CLOCK_SLACK).unwrap_or(started);
	link.is_file() && link.modified().is_ok_and(|made| made >= since)
}

/// The folder the chat added that is on `branch`, bound so it can be cleaned.
pub(super) async fn on_branch(state: &CoderState, header: &SessionHeader, branch: &str) -> Option<String> {
	if header.added_worktrees.is_empty() {
		return None;
	}
	state.workspaces.adopt_disk_worktrees().await;
	let present = header
		.added_worktrees
		.iter()
		.filter(|added| added.trashed_branch.is_none());
	for added in present {
		let is_on = current_branch(Utf8Path::new(&added.path)).as_deref() == Some(branch);
		if is_on && project_of_worktree(state, &added.path).await.is_some() {
			return Some(added.path.clone());
		}
	}
	None
}

/// The branch of the one folder the chat added, for a pull request opened
/// without naming one.
pub(super) fn only_branch(header: &SessionHeader) -> Option<String> {
	let mut present = header
		.added_worktrees
		.iter()
		.filter(|added| added.trashed_branch.is_none());
	let (Some(added), None) = (present.next(), present.next()) else {
		return None;
	};
	current_branch(Utf8Path::new(&added.path))
}

/// Marks an added folder as gone, for the chat to be told.
pub(super) async fn note_trashed(rt: &SessionRuntime, path: &str, branch: &str) {
	edit_header(rt, |header| {
		for added in header.added_worktrees.iter_mut().filter(|added| added.path == path) {
			added.trashed_branch = Some(branch.to_owned());
		}
	})
	.await;
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_a_folder_of_the_projects_own_worktrees_is_read_from_a_command() {
		let project = "/home/u/a project";
		let path = format!("{project}/.worktrees/x");
		let absolute = format!("git worktree add \"{path}\" moon/x");
		for command in [
			"git worktree add .worktrees/x -b moon/x",
			"git worktree add -b moon/x ./.worktrees/x origin/main",
			"cd . && git worktree add '.worktrees/x/' moon/x",
			absolute.as_str(),
		] {
			assert_eq!(paths_added(command, project), [path.as_str()], "{command}");
		}
		for command in [
			"git worktree add ../x",
			"git worktree add /elsewhere/.worktrees/x",
			"git worktree add other/.worktrees/x",
			"git worktree add .worktrees/..",
			"git worktree add ../y && rm .worktrees/x",
			"ls .worktrees/x",
		] {
			assert_eq!(paths_added(command, project), Vec::<String>::new(), "{command}");
		}
	}
}
