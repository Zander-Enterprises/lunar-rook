//! A finished pull request also trashes the folders of the chat's agents.

use super::super::pr_cleanup::tests::{commit, git, opens_the_pr, push, Work};
use super::super::*;

/// A work folder on its own branch, as `spawn_worker` and `task` make them.
async fn folder(work: &Work, name: &str) -> Utf8PathBuf {
	let state = &work.stage.coder.state;
	let project = state.workspaces.folders().await[0].clone();
	let spec = moon_core::host::WorktreeBranch::NewFrom {
		name: format!("moon/{name}"),
		start: Some("moon/task".into()),
	};
	let entry = add_project_worktree(state, &project, spec).await.unwrap();
	Utf8PathBuf::from(&entry.folder.path)
}

/// A loaded chat that works in `root`.
async fn chat_in(work: &Work, root: &Utf8Path) -> (String, Arc<SessionRuntime>) {
	let (fs, project) = work.stage.coder.state.active_folder_session().await.unwrap();
	let mut session = Session::new_blank();
	session.header.worktree_root = Some(root.to_string());
	session.header.made_worktree = Some(root.to_string());
	session.header.cwd = project.to_string();
	let id = session.header.id.clone();
	let rt = Arc::new(SessionRuntime::new(session));
	fs.runtimes.write().await.insert(id.clone(), rt.clone());
	(id, rt)
}

/// A worker of the chat's, in a folder of its own.
async fn worker(work: &Work, name: &str) -> (Utf8PathBuf, String, Arc<SessionRuntime>) {
	let root = folder(work, name).await;
	let (id, rt) = chat_in(work, &root).await;
	let mut registry = work.stage.coder.state.coordinator_workers.write().await;
	registry.register(&work.stage.session_id, &id);
	(root, id, rt)
}

/// The chat ran a sub-agent in `root`, as its file will say. `made` when the
/// `task` call made that folder.
async fn sub_agent(work: &Work, root: &Utf8Path, made: bool) {
	let record = SessionRecord::SubagentSpawned {
		tool_call_id: "call-task".into(),
		subagent_id: "sub-1".into(),
		target_folder: root.to_string(),
		mode: "agent".into(),
		worktree_root: made.then(|| root.to_string()),
		worker: false,
		detached: true,
	};
	persist_parent_record(&work.stage.rt().await, record).await;
}

/// The chat opens its pull request; its own folder goes.
async fn finishes(work: &mut Work) {
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_said("in the system's trash").await;
}

#[tokio::test]
async fn idle_agents_folders_whose_commits_are_in_the_pull_request_go_too() {
	let mut work = Work::new().await;
	let (worker_root, _, worker_rt) = worker(&work, "one").await;
	let task_root = folder(&work, "two").await;
	work.turn("say hello", &[]).await;
	sub_agent(&work, &task_root, true).await;
	// The worker's commit reaches the pull request through the chat's branch.
	commit(&worker_root, "w");
	git(&work.root, &["merge", "-q", "--ff-only", "moon/one"]);
	push(&work.root);

	finishes(&mut work).await;
	assert!(!work.root.exists() && !worker_root.exists() && !task_root.exists());
	let header = worker_rt.session.lock().await.header.clone();
	assert_eq!(header.worktree_root, None);
	assert_eq!(header.trashed_worktree.unwrap().branch, "moon/one");
	assert!(git(&work.project, &["branch", "--list", "moon/one"]).contains("moon/one"));
}

#[tokio::test]
async fn a_running_a_disconnected_and_an_unfinished_agent_keep_their_folders() {
	let mut work = Work::new().await;
	let (running, _, running_rt) = worker(&work, "running").await;
	running_rt.turn.lock().await.cancel = Some(CancellationToken::new());
	let (disconnected, id, _) = worker(&work, "disconnected").await;
	let registry = &work.stage.coder.state.coordinator_workers;
	registry.write().await.disconnect(&work.stage.session_id, &id);
	let (unpushed, ..) = worker(&work, "unpushed").await;
	commit(&unpushed, "u");
	let (dirty, ..) = worker(&work, "dirty").await;
	std::fs::write(dirty.join("left"), "x").unwrap();

	finishes(&mut work).await;
	for root in [running, disconnected, unpushed, dirty] {
		assert!(root.join(".git").exists(), "{root} is gone");
	}
}

#[tokio::test]
async fn a_folder_that_was_there_before_an_agent_worked_in_it_stays() {
	let mut work = Work::new().await;
	// The user's own, idle and pushed, with no chat in it.
	let users = folder(&work, "users").await;
	work.turn("say hello", &[]).await;
	sub_agent(&work, &users, false).await;
	let (in_place, _, rt) = worker(&work, "in-place").await;
	rt.session.lock().await.header.made_worktree = None;

	finishes(&mut work).await;
	assert!(users.join(".git").exists() && in_place.join(".git").exists());
}

#[tokio::test]
async fn folders_of_other_chats_are_never_touched() {
	let mut work = Work::new().await;
	let theirs = folder(&work, "theirs").await;
	chat_in(&work, &theirs).await;
	// A sub-agent of this chat worked in the other chat's folder.
	work.turn("say hello", &[]).await;
	sub_agent(&work, &theirs, true).await;
	let unrelated = folder(&work, "unrelated").await;

	finishes(&mut work).await;
	assert!(theirs.join(".git").exists());
	assert!(unrelated.join(".git").exists(), "nobody's agent ran there");
}

#[tokio::test]
async fn a_worker_that_is_not_loaded_is_cleaned_unless_its_goal_is_active() {
	let mut work = Work::new().await;
	let resting = folder(&work, "resting").await;
	let at_work = folder(&work, "at-work").await;
	let project = Utf8PathBuf::from(work.project.as_str());
	let state = work.stage.coder.state.clone();
	let dir = sessions_dir(&state.coder_sessions_dir, &project);
	for (root, goal) in [
		(&resting, None),
		(&at_work, Some(crate::goal::Goal::for_worker("go on"))),
	] {
		let mut header = Session::new_blank().header;
		header.worktree_root = Some(root.to_string());
		header.made_worktree = Some(root.to_string());
		header.cwd = project.to_string();
		sessions::append_record(&dir, &header, &SessionRecord::Goal(goal))
			.await
			.unwrap();
		let mut registry = state.coordinator_workers.write().await;
		registry.register(&work.stage.session_id, &header.id);
	}
	finishes(&mut work).await;
	assert!(!resting.exists());
	assert!(at_work.join(".git").exists());
}

#[tokio::test]
async fn a_chat_in_the_main_checkout_still_cleans_up_after_its_agents() {
	let mut work = Work::new().await;
	let (worker_root, ..) = worker(&work, "one").await;
	work.stage.rt().await.session.lock().await.header.worktree_root = None;
	let create = super::super::pr_cleanup::tests::ran(
		"call-pr",
		"gh pr create --head moon/task",
		"https://host/o/r/pull/7",
		false,
	);
	work.turn("open the PR", &create).await;
	work.is_said("in the system's trash").await;
	assert!(!worker_root.exists());
	assert!(work.root.join(".git").exists(), "the chat does not work there any more");
}

#[tokio::test]
async fn a_coordinator_still_sees_steers_and_closes_a_worker_whose_folder_went() {
	let mut work = Work::new().await;
	let (root, id, rt) = worker(&work, "one").await;
	finishes(&mut work).await;
	assert!(!root.exists());

	let seen = work.stage.coder.observe_session(&id).await.expect("still known");
	assert_eq!(seen.branch, "moon/one");

	let coder = &work.stage.coder;
	coder
		.send_to_as_coordinator(&id, "one more change".into(), Vec::new())
		.await
		.unwrap();
	work.stage.take_up("one more change").await;
	assert!(root.join(".git").exists(), "the worker works in its folder again");
	assert_eq!(git(&root, &["branch", "--show-current"]).trim(), "moon/one");
	let init = json!({ "type": "system", "subtype": "init" });
	work.stage.say(&[super::super::job_tests::state_of("running"), init]);
	work.stage.say(&super::super::job_tests::answers("Changed."));
	for _ in 0..400 {
		if rt.turn.lock().await.cancel.is_none() {
			break;
		}
		tokio::time::sleep(std::time::Duration::from_millis(10)).await;
	}

	let chat = work.stage.session_id.clone();
	let sink = FolderEventSink::new(coder.state.events.clone(), work.project.to_string(), chat);
	let closed = handle_close_worker(&coder.state, &sink, &json!({ "worker_id": id }))
		.await
		.unwrap();
	assert!(closed.to_string().contains("moon/one"), "{closed}");
	assert!(coder
		.state
		.coordinator_workers
		.read()
		.await
		.workers_of(&work.stage.session_id)
		.is_empty());
}

/// A worker with a commit on its branch, and the sink of its coordinator's chat.
async fn finished_worker(work: &Work) -> (Utf8PathBuf, String, Arc<SessionRuntime>, FolderEventSink) {
	let (root, id, rt) = worker(work, "one").await;
	rt.session.lock().await.header.worktree_branch = Some("moon/one".into());
	commit(&root, "w");
	let events = work.stage.coder.state.events.clone();
	let sink = FolderEventSink::new(events, work.project.to_string(), work.stage.session_id.clone());
	(root, id, rt, sink)
}

/// Whether the folder at `root` is on disk, known to git and in the folder bar.
async fn is_still_there(work: &Work, root: &Utf8Path) -> bool {
	let on_disk = root.join(".git").exists();
	let listed = git(&work.project, &["worktree", "list", "--porcelain"]).contains(root.as_str());
	let bound = work
		.stage
		.coder
		.state
		.workspaces
		.folder_for_path(root.as_str())
		.await
		.is_some();
	assert!(on_disk == listed && listed == bound, "{on_disk} {listed} {bound}");
	on_disk
}

#[tokio::test]
async fn closing_a_worker_sends_its_folder_to_the_trash() {
	let work = Work::new().await;
	let (root, id, _, sink) = finished_worker(&work).await;
	let state = &work.stage.coder.state;

	let closed = handle_close_worker(state, &sink, &json!({ "worker_id": id }))
		.await
		.unwrap();
	assert_eq!(closed["worktree_removed"], true, "{closed}");
	assert_eq!(work.moved(), [root.to_string()]);
	assert_eq!(work.noted(), [root.to_string()]);
	assert!(!is_still_there(&work, &root).await);
	assert!(git(&work.project, &["branch", "--list", "moon/one"]).contains("moon/one"));
}

#[tokio::test]
async fn closing_a_worker_with_changes_takes_force() {
	let work = Work::new().await;
	let (root, id, _, sink) = finished_worker(&work).await;
	let state = &work.stage.coder.state;
	std::fs::write(root.join("left"), "x").unwrap();

	let refused = handle_close_worker(state, &sink, &json!({ "worker_id": id }))
		.await
		.unwrap_err()
		.to_string();
	assert!(
		refused.contains("changed or new file") && refused.contains("force: true"),
		"{refused}"
	);
	assert!(work.moved().is_empty());
	assert!(is_still_there(&work, &root).await);

	handle_close_worker(state, &sink, &json!({ "worker_id": id, "force": true }))
		.await
		.unwrap();
	assert_eq!(work.moved(), [root.to_string()]);
	assert!(!is_still_there(&work, &root).await);
}

#[tokio::test]
async fn landing_a_worker_sends_its_folder_to_the_trash() {
	let work = Work::new().await;
	let (root, id, _, sink) = finished_worker(&work).await;
	let state = &work.stage.coder.state;

	let landed = handle_land_worker(state, &sink, &json!({ "worker_id": id }))
		.await
		.unwrap();
	assert_eq!(landed["merged_into"], "main", "{landed}");
	assert_eq!(landed["worktree_removed"], true, "{landed}");
	assert!(work.project.join("w").exists(), "merged");
	assert_eq!(work.moved(), [root.to_string()]);
	assert!(!is_still_there(&work, &root).await);
}

#[tokio::test]
async fn a_broken_trash_keeps_the_workers_folder_and_says_why() {
	let work = Work::new().await;
	let (root, id, _, sink) = finished_worker(&work).await;
	let state = &work.stage.coder.state;
	work.breaks_the_bin();

	let failed = handle_close_worker(state, &sink, &json!({ "worker_id": id }))
		.await
		.unwrap_err()
		.to_string();
	assert!(failed.contains("the trash is full"), "{failed}");
	assert!(!failed.contains("force"), "force would not help: {failed}");
	assert!(work.noted().is_empty());
	assert!(is_still_there(&work, &root).await);

	let landed = handle_land_worker(state, &sink, &json!({ "worker_id": id }))
		.await
		.unwrap();
	assert_eq!(landed["worktree_removed"], false, "{landed}");
	assert!(
		landed["cleanup_error"].to_string().contains("the trash is full"),
		"{landed}"
	);
	assert!(is_still_there(&work, &root).await);
}
