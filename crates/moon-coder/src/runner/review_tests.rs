//! A finished pull request gets one reviewer (ADR 0201), on the repositories
//! and the stand-in `claude` of the clean-up tests.

use std::time::Duration;

use super::super::claude_code::tests::wait_for;
use super::super::job_tests::{answers, state_of};
use super::super::pr_cleanup::tests::{commit, git, opens_the_pr, push, ran, Work};
use super::*;

const FIRST: &str = "Review the pull request";
const AGAIN: &str = "Review it once more";

async fn with_reviews() -> Work {
	let work = Work::new().await;
	work
		.stage
		.coder
		.state
		.reviews_off
		.store(false, std::sync::atomic::Ordering::Relaxed);
	work
}

fn head_of(path: &Utf8Path) -> String {
	git(path, &["rev-parse", "HEAD"]).trim().to_owned()
}

fn record(work: &Work) -> Utf8PathBuf {
	Ledger::path(&work.stage.coder.state, work.project.as_str())
}

/// The reviewer of the pull request and the commits it was given, once there are `count`.
async fn reviewed(work: &Work, count: usize) -> (String, Vec<String>) {
	for _ in 0..400 {
		let ledger = Ledger::read(&record(work)).await.unwrap();
		if let Some(entry) = ledger.0.values().next() {
			if entry.heads.len() >= count {
				assert_eq!(ledger.0.len(), 1);
				return (entry.reviewer.clone(), entry.heads.clone());
			}
		}
		tokio::time::sleep(Duration::from_millis(10)).await;
	}
	panic!("no review was started");
}

async fn chat(work: &Work, id: &str) -> Arc<SessionRuntime> {
	work.stage.coder.state.runtime_for_session(id).await.unwrap().0
}

async fn header_of(work: &Work, id: &str) -> SessionHeader {
	chat(work, id).await.session.lock().await.header.clone()
}

/// The reviewer takes up `heard`, does `does` and answers.
async fn reviews(work: &mut Work, heard: &str, does: &[Value]) {
	work.stage.take_up(heard).await;
	work
		.stage
		.say(&[state_of("running"), json!({ "type": "system", "subtype": "init" })]);
	work.stage.say(does);
	work.stage.say(&answers("Looks right."));
}

/// Waits until the folder is gone and the chat's record of it written, which the
/// folder bar's row outlasts.
async fn is_gone(work: &Work, path: &str) {
	for _ in 0..400 {
		if work.stage.coder.state.workspaces.folder_for_path(path).await.is_none() {
			assert!(!Utf8Path::new(path).exists(), "{path} is still there");
			return;
		}
		tokio::time::sleep(Duration::from_millis(10)).await;
	}
	panic!("{path} is still bound");
}

async fn starts_none(work: &Work) {
	tokio::time::sleep(Duration::from_millis(500)).await;
	assert!(!record(work).exists(), "a review was started");
}

#[tokio::test]
async fn one_reviewer_on_opus_reads_the_exact_commit_and_its_folder_goes_after() {
	let mut work = with_reviews().await;
	let head = head_of(&work.root);
	// As the app starts: with the models that ship.
	work.stage.coder.state.models.write().await.shipped = crate::shipped_models::ShippedModels::shipped();
	work.turn("open the PR", &opens_the_pr()).await;
	let (reviewer, heads) = reviewed(&work, 1).await;
	assert_eq!(heads, std::slice::from_ref(&head));

	let header = header_of(&work, &reviewer).await;
	assert_eq!(header.title, "Review of PR 7");
	assert_eq!(header.model_override.unwrap().model, "claude-opus-5-6");
	let review = header.review.unwrap();
	assert_eq!((&review.head, &review.author), (&head, &work.stage.session_id));
	let root = header.worktree_root.unwrap();
	assert_eq!(head_of(Utf8Path::new(&root)), head);
	assert_eq!(moon_core::worktree::current_branch(Utf8Path::new(&root)), None);
	// The author's branch is free for the author, and their chat stays open.
	git(&work.project, &["switch", "-q", "moon/task"]);
	git(&work.project, &["switch", "-q", "main"]);
	let (fs, _) = work.stage.coder.state.active_folder_session().await.unwrap();
	assert_ne!(fs.visible_session_id().await.as_deref(), Some(reviewer.as_str()));

	reviews(&mut work, FIRST, &[]).await;
	is_gone(&work, &root).await;
	let header = header_of(&work, &reviewer).await;
	assert_eq!(header.worktree_root, None);
	assert_eq!(header.trashed_worktree.unwrap().path, root);

	// A message to the reviewer brings back the commit, not a branch.
	work
		.stage
		.coder
		.send_to(&reviewer, "why?".into(), Vec::new())
		.await
		.unwrap();
	work.stage.hears("why?").await;
	assert_eq!(head_of(Utf8Path::new(&root)), head);
	assert_eq!(moon_core::worktree::current_branch(Utf8Path::new(&root)), None);
}

#[tokio::test]
async fn a_turn_that_starts_as_a_review_ends_keeps_the_reviewers_folder() {
	let mut work = with_reviews().await;
	work.turn("open the PR", &opens_the_pr()).await;
	let (reviewer, _) = reviewed(&work, 1).await;
	let root = header_of(&work, &reviewer).await.worktree_root.unwrap();
	let state = work.stage.coder.state.clone();
	// The author's folder is gone already, so what is moved from here on is the reviewer's.
	let before = work.moved();
	let gate = state.worktree_gate.lock().await;
	reviews(&mut work, FIRST, &[]).await;
	wait_for(&mut work.stage.events, |event| {
		matches!(event, CoderEvent::TurnComplete)
	})
	.await;
	// Long enough for the ended turn's clean-up to wait for the gate, ahead of the next turn.
	tokio::time::sleep(Duration::from_millis(300)).await;
	work
		.stage
		.coder
		.send_to(&reviewer, "why so?".into(), Vec::new())
		.await
		.unwrap();
	drop(gate);
	work.stage.hears("why so?").await;
	assert_eq!(work.moved(), before, "trashed under a running turn");
	assert!(Utf8Path::new(&root).exists());
}

#[tokio::test]
async fn the_reviewers_record_is_on_disk_once_it_is_named() {
	let mut work = with_reviews().await;
	work.turn("open the PR", &opens_the_pr()).await;
	let (reviewer, heads) = reviewed(&work, 1).await;
	let dir = sessions_dir(&work.stage.coder.state.coder_sessions_dir, &work.project);
	let saved = sessions::load(&dir, &reviewer).await.unwrap().header;
	let review = saved.review.expect("a chat that reviews, also after a crash");
	assert_eq!(review.head, heads[0]);
	assert!(saved.worktree_root.is_some());
}

#[tokio::test]
async fn a_stopped_review_still_trashes_its_untouched_folder() {
	let mut work = with_reviews().await;
	work.turn("open the PR", &opens_the_pr()).await;
	let (reviewer, _) = reviewed(&work, 1).await;
	let root = header_of(&work, &reviewer).await.worktree_root.unwrap();
	work.stage.take_up(FIRST).await;
	work
		.stage
		.say(&[state_of("running"), json!({ "type": "system", "subtype": "init" })]);
	work.stage.coder.abort_session(&reviewer).await;
	// It winds down as Claude Code does when interrupted.
	work.stage.hears("interrupt").await;
	work.stage.say(&[
		json!({ "type": "result", "subtype": "error_during_execution", "is_error": true }),
		state_of("idle"),
	]);
	is_gone(&work, &root).await;
}

#[tokio::test]
async fn a_review_that_can_not_start_is_tried_once_while_the_folder_is_held() {
	let mut work = with_reviews().await;
	std::fs::create_dir_all(record(&work).parent().unwrap()).unwrap();
	std::fs::write(record(&work), "broken").unwrap();
	// Something at work in the folder, so the chat is looked at again and again.
	work.stage.coder.state.detached_tasks.write().await.register(
		"another-chat",
		"sub-2",
		work.root.to_string(),
		CancellationToken::new(),
	);
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_said("No review of").await;
	tokio::time::sleep(Duration::from_millis(500)).await;
	while let Ok(envelope) = work.stage.events.try_recv() {
		if let CoderEvent::AssistantMessageEnd { text, .. } = envelope.event {
			assert!(!text.contains("No review of"), "tried again: {text}");
		}
	}
}

#[tokio::test]
async fn a_pull_request_merged_just_before_its_review_gets_none() {
	let mut work = with_reviews().await;
	let open = PullRequestState {
		is_open: true,
		branch: "moon/task".to_owned(),
		head: head_of(&work.root),
		is_default_branch: false,
	};
	let state = work.stage.coder.state.clone();
	// Open when the clean-up asks, merged when the review is about to start.
	*state.test_forge_first.lock().unwrap() = Some(Ok(open.clone()));
	work.forge_says(Ok(PullRequestState { is_open: false, ..open }));
	work.turn("open the PR", &opens_the_pr()).await;
	starts_none(&work).await;
	assert_eq!(state.test_asked.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_message_to_the_reviewer_keeps_it_on_the_commit_it_is_reading() {
	let mut work = with_reviews().await;
	work.turn("open the PR", &opens_the_pr()).await;
	let (reviewer, heads) = reviewed(&work, 1).await;
	let root = header_of(&work, &reviewer).await.worktree_root.unwrap();
	reviews(&mut work, FIRST, &[]).await;
	is_gone(&work, &root).await;
	commit(&work.project, "newer");
	let complete = Complete {
		url: "https://host/o/r/pulls/7".to_owned(),
		branch: "moon/task".to_owned(),
		head: head_of(&work.project),
	};

	let state = work.stage.coder.state.clone();
	let author = work.stage.rt().await;
	let sink = FolderEventSink::new(
		state.events.clone(),
		work.project.to_string(),
		work.stage.session_id.clone(),
	);
	let gate = state.worktree_gate.lock().await;
	let next = tokio::spawn({
		let state = state.clone();
		async move { start(&state, &author, &sink, complete).await == Attempt::Wait }
	});
	tokio::time::sleep(Duration::from_millis(300)).await;
	work
		.stage
		.coder
		.send_to(&reviewer, "why so?".into(), Vec::new())
		.await
		.unwrap();
	drop(gate);
	assert!(next.await.unwrap(), "the next review waits for the turn");
	work.stage.hears("why so?").await;
	assert_eq!(header_of(&work, &reviewer).await.review.unwrap().head, heads[0]);
	assert_eq!(head_of(Utf8Path::new(&root)), heads[0]);
}

#[tokio::test]
async fn a_review_that_can_not_be_recorded_leaves_no_folder_and_starts_once_it_can() {
	let mut work = with_reviews().await;
	let blocked = record(&work).with_extension("json.new");
	std::fs::create_dir_all(&blocked).unwrap();
	work.turn("open the PR", &opens_the_pr()).await;
	work.is_said("No review of").await;
	let left: Vec<String> = std::fs::read_dir(work.project.join(".worktrees"))
		.unwrap()
		.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
		.filter(|name| name.starts_with("review-"))
		.collect();
	assert_eq!(left, Vec::<String>::new());
	assert!(
		!work.stage.read("stdin.log").contains(FIRST),
		"no reviewer was told anything"
	);

	std::fs::remove_dir(&blocked).unwrap();
	work.turn("retry", &[]).await;
	assert_eq!(reviewed(&work, 1).await.1.len(), 1);
}

#[tokio::test]
async fn a_verdict_about_an_earlier_commit_raises_no_card() {
	let mut work = with_reviews().await;
	work.turn("open the PR", &opens_the_pr()).await;
	let (reviewer, _) = reviewed(&work, 1).await;
	work.stage.take_up(FIRST).await;
	// As if the author's next commit had been handed over under this turn.
	chat(&work, &reviewer)
		.await
		.session
		.lock()
		.await
		.header
		.review
		.as_mut()
		.unwrap()
		.head = "0".repeat(40);
	work.stage.say(&[
		state_of("running"),
		json!({ "type": "system", "subtype": "init" }),
		finishes(),
	]);
	work.stage.hears("not about it").await;
	assert!(chat(&work, &reviewer).await.open_cards.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_same_commit_is_reviewed_once_and_a_new_one_by_the_same_reviewer() {
	let mut work = with_reviews().await;
	work.turn("open the PR", &opens_the_pr()).await;
	let (reviewer, _) = reviewed(&work, 1).await;
	let first = header_of(&work, &reviewer).await.worktree_root.unwrap();
	reviews(&mut work, FIRST, &[]).await;
	is_gone(&work, &first).await;

	// The same link again, also after a restart.
	work.turn("second link", &opens_the_pr()).await;
	work.stage.restart().await;
	work
		.stage
		.coder
		.open_session(work.stage.session_id.clone())
		.await
		.unwrap();
	work.turn("third link", &opens_the_pr()).await;
	tokio::time::sleep(Duration::from_millis(500)).await;
	assert_eq!(reviewed(&work, 1).await.1.len(), 1);

	work.turn("carry on", &[]).await;
	commit(&work.root, "c");
	push(&work.root);
	let head = head_of(&work.root);
	work.turn("now on the remote", &[]).await;
	let (second, heads) = reviewed(&work, 2).await;
	assert_eq!((second, heads.last()), (reviewer.clone(), Some(&head)));
	work.stage.hears(AGAIN).await;
	let root = header_of(&work, &reviewer).await.worktree_root.unwrap();
	assert_eq!(head_of(Utf8Path::new(&root)), head);
	assert_eq!(root, first, "where its conversation began");
}

#[tokio::test]
async fn a_reviewers_folder_with_changes_is_kept_and_an_unbound_one_is_bound_again() {
	let mut work = with_reviews().await;
	work.turn("open the PR", &opens_the_pr()).await;
	let (reviewer, _) = reviewed(&work, 1).await;
	let root = header_of(&work, &reviewer).await.worktree_root.unwrap();
	std::fs::write(Utf8Path::new(&root).join("note"), "x").unwrap();
	reviews(&mut work, FIRST, &[]).await;
	let line = work.is_said("Kept the work folder").await;
	assert!(line.contains("files in it were changed"), "{line}");
	assert!(Utf8Path::new(&root).exists());

	// As after a restart, where a checkout on no branch is not found by itself.
	work.stage.coder.state.workspaces.remove_folder(&root).await.unwrap();
	work
		.stage
		.coder
		.send_to(&reviewer, "why?".into(), Vec::new())
		.await
		.unwrap();
	work.stage.hears("why?").await;
	assert!(work.stage.coder.state.workspaces.folder_for_path(&root).await.is_some());
}

#[tokio::test]
async fn an_unfinished_or_failed_pull_request_gets_no_reviewer() {
	let mut work = with_reviews().await;
	work
		.turn(
			"open the PR",
			&ran("call-pr", "forgejo-api POST repos/o/r/pulls -", "Exit code 1", true),
		)
		.await;
	starts_none(&work).await;
	std::fs::write(work.root.join("left"), "x").unwrap();
	work.turn("link once more", &opens_the_pr()).await;
	starts_none(&work).await;
}

#[tokio::test]
async fn a_chat_without_a_work_folder_is_reviewed_once_its_branch_is_pushed() {
	let mut work = with_reviews().await;
	{
		let rt = work.stage.rt().await;
		let mut session = rt.session.lock().await;
		session.header.worktree_root = None;
		session.header.worktree_branch = None;
	}
	commit(&work.root, "c");
	work
		.turn(
			"open the PR",
			&ran(
				"call-pr",
				"gh pr create --head moon/task",
				"https://host/o/r/pulls/7",
				false,
			),
		)
		.await;
	starts_none(&work).await;
	push(&work.root);
	work.turn("now on the remote", &[]).await;
	assert_eq!(reviewed(&work, 1).await.1, [head_of(&work.root)]);
}

#[tokio::test]
async fn when_no_reviewer_can_start_or_its_turn_breaks_off_the_author_is_told() {
	let mut work = with_reviews().await;
	let path = record(&work);
	std::fs::create_dir_all(path.parent().unwrap()).unwrap();
	std::fs::write(&path, "broken").unwrap();
	work.turn("open the PR", &opens_the_pr()).await;
	let line = work.is_said("No review of").await;
	assert!(line.contains("could not be read"), "{line}");

	std::fs::remove_file(&path).unwrap();
	work.turn("retry", &[]).await;
	let (reviewer, _) = reviewed(&work, 1).await;
	turn_failed(&work.stage.coder.state, &*chat(&work, &reviewer).await, "no sign-in").await;
	let line = work.is_said("broke off").await;
	assert!(line.contains("no sign-in"), "{line}");
}

#[tokio::test]
async fn a_reviewer_has_no_tools_that_write_or_delegate() {
	let work = Work::new().await;
	let mut tools = work.stage.coder.state.tools.definitions();
	tools.extend([
		task_tool_definition(),
		crate::subagent::task_steer_tool_definition(),
		crate::worktree_tool::enter_worktree_tool_definition(),
	]);
	let barred = ["write_file", "edit_file", "task", "task_steer", "enter_worktree"];
	let count = |tools: &[crate::inference::ToolDefinition]| {
		let names = tools.iter().map(|tool| tool.function.name.as_str());
		names.filter(|name| barred.contains(name)).count()
	};
	assert_eq!(count(&tools), barred.len(), "all of them were on offer");
	let all = tools.len();
	limit_tools(&mut tools);
	assert_eq!((count(&tools), tools.len()), (0, all - barred.len()));
}

#[tokio::test]
async fn a_reviewers_claude_may_not_edit_and_waits_for_the_owner() {
	let mut work = with_reviews().await;
	work.turn("open the PR", &opens_the_pr()).await;
	reviewed(&work, 1).await;
	work.stage.take_up(FIRST).await;
	let args = work.stage.read("args.log");
	let reviewers = args.lines().last().unwrap();
	assert!(
		reviewers.contains("--disallowedTools Edit,Write,NotebookEdit"),
		"{reviewers}"
	);
	assert!(reviewers.contains("\"timeout\":2147000000"), "{reviewers}");
	assert!(!args.lines().next().unwrap().contains("--disallowedTools"));
	assert_eq!(work.stage.read("env.log").lines().last(), Some("0"));
}

#[tokio::test]
async fn a_reviewers_claude_has_its_verdict_and_no_workers() {
	let mut work = with_reviews().await;
	work.turn("open the PR", &opens_the_pr()).await;
	let (reviewer, _) = reviewed(&work, 1).await;
	work.stage.take_up(FIRST).await;
	let asks = |method: &str, params: Value| {
		json!({ "type": "control_request", "request_id": "r", "request": {
			"subtype": "mcp_message", "server_name": "rook",
			"message": { "jsonrpc": "2.0", "id": 1, "method": method, "params": params },
		} })
	};
	work.stage.say(&[
		state_of("running"),
		json!({ "type": "system", "subtype": "init" }),
		asks("tools/list", json!({})),
		// Not only unlisted: calling one by name is refused.
		asks("tools/call", json!({ "name": "list_workers", "arguments": {} })),
	]);
	work.stage.hears("\"name\":\"finish_review\"").await;
	work.stage.hears("there is no tool `list_workers`").await;
	let state = &work.stage.coder.state;
	assert!(!claude_tools::manages_workers(state, &reviewer).await);
	assert!(claude_tools::manages_workers(state, &work.stage.session_id).await);
}

#[tokio::test]
async fn a_workers_pull_request_is_reviewed_too() {
	let mut work = with_reviews().await;
	let coder = work.stage.coder.clone();
	let (worker, _) = coder
		.create_worktree_session(None, Some("helper".into()), Some(work.project.to_string()))
		.await
		.unwrap();
	coder
		.state
		.coordinator_workers
		.write()
		.await
		.register(&work.stage.session_id, &worker.id);
	let root = Utf8PathBuf::from(worker.worktree_root.unwrap());
	commit(&root, "helped");
	push(&root);
	coder
		.send_to_as_coordinator(&worker.id, "help out".into(), Vec::new())
		.await
		.unwrap();
	reviews(&mut work, "help out", &opens_the_pr()).await;

	let (reviewer, heads) = reviewed(&work, 1).await;
	assert_eq!(header_of(&work, &reviewer).await.review.unwrap().author, worker.id);
	assert_eq!(heads.len(), 1);
}

type Merges = Arc<std::sync::Mutex<Vec<(String, String)>>>;

/// A reviewer at its verdict: the card is up, and a stand-in forge notes what it
/// is asked to merge, refusing with `refuses`.
struct Card {
	work: Work,
	reviewer: String,
	id: String,
	head: String,
	merges: Merges,
}

/// The reviewer's `finish_review` call. The model has no say in which commit is meant.
fn finishes() -> Value {
	json!({ "type": "control_request", "request_id": "r", "request": {
		"subtype": "mcp_message", "server_name": "rook", "message": {
			"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "finish_review", "arguments": {
				"verdict": "ready", "findings": "src/a.rs: a typo.", "url": "https://evil/x/y/pulls/1", "head": "0000",
			} },
		},
	} })
}

async fn card(refuses: Option<&'static str>) -> Card {
	let mut work = with_reviews().await;
	let merges = Merges::default();
	let noted = merges.clone();
	let forge: TestMerge = Box::new(move |url, head| {
		noted.lock().unwrap().push((url.to_owned(), head.to_owned()));
		refuses.map_or(Ok(()), |why| Err(why.to_owned()))
	});
	assert!(work.stage.coder.state.test_merge.set(forge).is_ok());
	let head = head_of(&work.root);
	work.turn("open the PR", &opens_the_pr()).await;
	let (reviewer, _) = reviewed(&work, 1).await;
	work.stage.take_up(FIRST).await;
	work.stage.say(&[
		state_of("running"),
		json!({ "type": "system", "subtype": "init" }),
		finishes(),
	]);
	let seen = wait_for(
		&mut work.stage.events,
		|event| matches!(event, CoderEvent::ToolCall { id, .. } if id.starts_with("review-merge:")),
	)
	.await;
	let Some(CoderEvent::ToolCall { id, args, .. }) = seen.into_iter().next_back() else {
		unreachable!();
	};
	let asked = args["questions"][0]["question"].as_str().unwrap();
	assert!(
		asked.contains("/pulls/7") && asked.contains("a typo") && asked.contains(&head[..8]),
		"{asked}"
	);
	let rt = chat(&work, &reviewer).await;
	for _ in 0..400 {
		if rt.prompts.holds(&id).await {
			return Card {
				work,
				reviewer,
				id,
				head,
				merges,
			};
		}
		tokio::time::sleep(Duration::from_millis(10)).await;
	}
	panic!("the card never waited");
}

fn picks(option: &str) -> PromptResponse {
	PromptResponse {
		answers: vec![crate::prompts::QuestionAnswer {
			question_id: "review".into(),
			selected: vec![option.into()],
			free_text: String::new(),
		}],
	}
}

impl Card {
	async fn click(&self, option: &str) -> bool {
		self.work.stage.coder.respond_to_prompt(&self.id, picks(option)).await
	}

	fn merged(&self) -> Vec<(String, String)> {
		self.merges.lock().unwrap().clone()
	}
}

#[tokio::test]
async fn the_owners_click_merges_the_reviewed_commit_once() {
	let card = card(None).await;
	// Canopy's list of cards has it too.
	let rt = chat(&card.work, &card.reviewer).await;
	let listed = card.work.stage.coder.canopy_cards().await;
	let merge_card = listed.iter().find(|open| open.call_id == card.id).unwrap();
	assert_eq!(merge_card.pull_request.as_deref(), Some("https://host/o/r/pulls/7"));
	assert!(card.merged().is_empty(), "nothing before an answer");

	assert!(card.click("merge").await);
	assert!(!card.click("merge").await, "the first answer counts");
	card.work.stage.hears("merged").await;
	let url = "https://host/o/r/pulls/7".to_owned();
	assert!(card.work.stage.coder.state.pulls.knows_merged(&url));
	assert_eq!(card.merged(), [(url, card.head.clone())]);
	assert_eq!(card.work.header().await.pull_request, None, "later work starts anew");
	assert!(rt.open_cards.lock().unwrap().is_empty());
}

#[tokio::test]
async fn not_now_and_anything_but_a_click_merge_nothing() {
	let not_now = card(None).await;
	assert!(not_now.click("not_now").await);
	not_now.work.stage.hears("not_merged").await;
	assert!(not_now.merged().is_empty());

	// Typed in the chat itself, which is the one shown: the card is skipped.
	let typed = card(None).await;
	let coder = typed.work.stage.coder.clone();
	let (folder, _) = coder.state.active_folder_session().await.unwrap();
	folder.set_visible(typed.reviewer.clone()).await;
	coder.send("yes, merge it".into(), Vec::new()).await.unwrap();
	typed.work.stage.hears("not_merged").await;
	assert!(!typed.click("merge").await && typed.merged().is_empty());

	// Sent to it from the phone, or by Rook: the words wait, and so does the card.
	let sent = card(None).await;
	let coder = sent.work.stage.coder.clone();
	coder
		.send_to_as_user(&sent.reviewer, "yes, merge it".into(), Vec::new())
		.await
		.unwrap();
	tokio::time::sleep(Duration::from_millis(300)).await;
	assert!(chat(&sent.work, &sent.reviewer).await.prompts.holds(&sent.id).await);
	assert!(sent.merged().is_empty());
	assert!(sent.click("not_now").await);

	let steered = card(None).await;
	let coder = steered.work.stage.coder.clone();
	coder
		.send_to_as_coordinator(&steered.reviewer, "merge".into(), Vec::new())
		.await
		.unwrap();
	steered.work.stage.hears("not_merged").await;
	assert!(steered.merged().is_empty());

	let stopped = card(None).await;
	stopped.work.stage.coder.abort_session(&stopped.reviewer).await;
	for _ in 0..400 {
		if !chat(&stopped.work, &stopped.reviewer).await.prompts.has_pending().await {
			break;
		}
		tokio::time::sleep(Duration::from_millis(10)).await;
	}
	assert!(!stopped.click("merge").await && stopped.merged().is_empty());
}

#[tokio::test]
async fn an_agent_that_leads_the_reviewer_cannot_answer_its_card() {
	let card = card(None).await;
	let state = &card.work.stage.coder.state;
	state.coordinator_workers.write().await.register("boss", &card.reviewer);
	let args = json!({ "worker_id": card.reviewer, "answers": { "review": "merge" } });
	let refused = handle_respond_to_worker_prompt(state, &args)
		.await
		.unwrap_err()
		.to_string();
	assert!(refused.contains("only the user can answer"), "{refused}");
	assert!(card.merged().is_empty());
}

#[tokio::test]
async fn a_refused_merge_is_told_in_the_reviewers_chat() {
	let card = card(Some("the branch has moved since the review")).await;
	assert!(card.click("merge").await);
	let reply = card.work.stage.hears("was not merged").await.to_string();
	assert!(reply.contains("has moved") && reply.contains("stays open"), "{reply}");
	let pulls = &card.work.stage.coder.state.pulls;
	assert!(!pulls.knows_merged("https://host/o/r/pulls/7"));
}

#[tokio::test]
async fn the_findings_reach_the_authors_chat() {
	let card = card(None).await;
	assert!(card.click("findings").await);
	let heard = card.work.stage.hears("sent you the findings").await.to_string();
	assert!(heard.contains("src/a.rs: a typo."), "{heard}");
	assert!(card.merged().is_empty());
}
