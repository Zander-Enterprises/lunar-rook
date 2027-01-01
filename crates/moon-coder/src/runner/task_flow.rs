//! What Rook tells a top-level project chat about taking a task to a pull request.

use std::sync::Arc;

use camino::Utf8Path;

use super::{is_scratch_root, review, CoderHandle, CoderState};

/// How an agent gets a work folder of its own.
#[derive(Clone, Copy)]
pub(super) enum WorkFolder {
	/// Rook's own agent, which has `enter_worktree`.
	Tool,
	/// Claude Code and OpenCode, which only have git.
	Git,
}

/// Whether the owner has to say yes to the plan first.
#[derive(Clone, Copy, Default)]
pub(super) enum Plan {
	#[default]
	NeedsYes,
	/// They pressed Start on the chat's issue, which is that yes.
	HasYes,
}

/// What the owner has said to the plan of `session_id`.
pub(super) async fn plan_of(state: &Arc<CoderState>, session_id: &str) -> Plan {
	match (CoderHandle { state: state.clone() }).has_yes_to_plan(session_id).await {
		true => Plan::HasYes,
		false => Plan::NeedsYes,
	}
}

pub(super) fn section(work_folder: WorkFolder, plan: Plan) -> String {
	let how = match work_folder {
		WorkFolder::Tool => "call `enter_worktree`",
		WorkFolder::Git => "`git worktree add .worktrees/<name> -b <branch>` in the project, and work there",
	};
	let first = match plan {
		Plan::NeedsYes => {
			"Plan it, and wait for the owner's yes. If the app keeps you on a goal, wait by reporting it as `blocked`, with the plan."
		}
		Plan::HasYes => {
			"Plan it for yourself and go on. The owner pressed Start on your issue, which is their yes to the plan: don't wait for another, even where other instructions, such as AGENTS.md, say to. Stop only for a product question that the issue doesn't answer, and report your goal as `blocked` with it. A later task that is not your issue needs a plan and a yes of its own."
		}
	};
	format!(
		"## From task to pull request\n\n\
A task that changes files in the project goes this way:\n\n\
1. {first}\n\
2. Work in a work folder of your own, on its own branch: {how}. A chat that already is in one stays there.\n\
3. Review and finish everything: tests, checks, commits.\n\
4. Only then push your branch and open the pull request. Opening it says the work is finished, and the app then moves a work folder made this way to the system's trash.\n\n\
The owner's yes to the plan covers those commits, pushing your own branch and opening its pull request: do not ask for them again, even where other instructions list them as things to ask first. Merging, and pushing to the main branch, still need a yes of their own.\n\n\
A question, or a task that changes no files, needs no plan and no pull request.\n"
	)
}

/// The section for a chat run by an outside agent. A worker or a reviewer keeps to its task.
pub(super) async fn of_outside_agent(
	state: &Arc<CoderState>,
	session_id: &str,
	routing_path: &Utf8Path,
) -> Option<String> {
	let coder = CoderHandle { state: state.clone() };
	let is_owners =
		coder.attached_coordinator_of(session_id).await.is_none() && !review::is_reviewer(state, session_id).await;
	if !is_owners || is_scratch_root(routing_path).await {
		return None;
	}
	Some(section(WorkFolder::Git, plan_of(state, session_id).await))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::runner::job_tests::Stage;

	#[test]
	fn the_flow_says_what_the_plans_yes_covers_and_how_to_get_a_work_folder() {
		let own = section(WorkFolder::Tool, Plan::NeedsYes);
		let outside = section(WorkFolder::Git, Plan::NeedsYes);
		assert!(own.contains("call `enter_worktree`"));
		assert!(outside.contains("git worktree add") && !outside.contains("enter_worktree"));
		for flow in [own, outside] {
			assert!(flow.contains("to the system's trash"));
			assert!(flow.contains("wait for the owner's yes"));
			assert!(flow.contains("Merging, and pushing to the main branch, still need a yes"));
		}
	}

	#[test]
	fn start_on_an_issue_is_the_yes_to_the_plan_but_not_to_the_merge() {
		for work_folder in [WorkFolder::Tool, WorkFolder::Git] {
			let flow = section(work_folder, Plan::HasYes);
			assert!(!flow.contains("wait for the owner's yes"), "{flow}");
			assert!(flow.contains("which is their yes to the plan: don't wait for another"));
			assert!(flow.contains("Stop only for a product question"));
			assert!(flow.contains("Merging, and pushing to the main branch, still need a yes"));
		}
	}

	#[tokio::test]
	async fn only_a_chat_of_the_owners_in_a_project_hears_the_flow() {
		let stage = Stage::new().await;
		let state = &stage.coder.state;
		let project = Utf8Path::new("/proj");
		let chat = of_outside_agent(state, &stage.session_id, project).await;
		assert!(chat.is_some_and(|flow| flow.contains("git worktree add")));

		let home = crate::cloud::home_folder().unwrap();
		assert_eq!(of_outside_agent(state, &stage.session_id, &home).await, None);

		state
			.coordinator_workers
			.write()
			.await
			.register(&stage.session_id, "worker");
		assert_eq!(of_outside_agent(state, "worker", project).await, None);
	}
}
