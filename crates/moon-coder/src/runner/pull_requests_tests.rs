//! Which pull requests the queue shows, with a stand-in for the forge.

use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::future::BoxFuture;

use super::set_aside::tests::{project, rook, Project};
use super::*;
use crate::goal::{Goal, GoalStatus};
use crate::inference::ToolCall;

const OPENED_MS: i64 = 5;

/// What the stand-in answers, and what it was asked.
#[derive(Default)]
struct Forge {
	/// By pull request number; an open one where nothing is said.
	answers: std::sync::Mutex<HashMap<u64, Result<PullState, String>>>,
	asked: std::sync::Mutex<Vec<String>>,
	delay_ms: std::sync::atomic::AtomicU64,
	/// While a test holds it for writing, no answer comes.
	gate: tokio::sync::RwLock<()>,
	in_flight: AtomicUsize,
	most_in_flight: AtomicUsize,
}

impl Forge {
	fn says(&self, number: u64, answer: Result<PullState, &str>) {
		let answer = answer.map_err(str::to_owned);
		self.answers.lock().unwrap().insert(number, answer);
	}

	fn takes(&self, delay_ms: u64) {
		self.delay_ms.store(delay_ms, Ordering::Relaxed);
	}

	fn asked(&self) -> Vec<String> {
		let mut asked = self.asked.lock().unwrap().clone();
		asked.sort();
		asked
	}

	async fn answer(&self, url: String) -> Result<PullSummary, String> {
		self.asked.lock().unwrap().push(url.clone());
		let now = self.in_flight.fetch_add(1, Ordering::Relaxed) + 1;
		self.most_in_flight.fetch_max(now, Ordering::Relaxed);
		let delay = self.delay_ms.load(Ordering::Relaxed);
		tokio::time::sleep(Duration::from_millis(delay)).await;
		drop(self.gate.read().await);
		self.in_flight.fetch_sub(1, Ordering::Relaxed);
		let number: u64 = url.rsplit('/').next().unwrap().parse().unwrap();
		let said = self.answers.lock().unwrap().get(&number).cloned();
		let state = said.unwrap_or(Ok(PullState::Open))?;
		Ok(PullSummary {
			state,
			title: format!("Pull {number}"),
			opened_at_ms: OPENED_MS,
		})
	}
}

fn stand_in(coder: &CoderHandle) -> Arc<Forge> {
	let forge = Arc::new(Forge::default());
	let asked = forge.clone();
	let ask: TestPulls = Box::new(move |url: String| -> BoxFuture<'static, Result<PullSummary, String>> {
		let forge = asked.clone();
		Box::pin(async move { forge.answer(url).await })
	});
	assert!(coder.state.test_pulls.set(ask).is_ok());
	forge
}

/// A project whose `origin` is `team/app` on GitHub.
async fn with_origin() -> (Project, Arc<Forge>) {
	let project = project().await;
	let git = project.folder.join(".git");
	std::fs::create_dir(&git).unwrap();
	let config = "[remote \"origin\"]\n\turl = git@github.com:team/app.git\n";
	std::fs::write(git.join("config"), config).unwrap();
	let forge = stand_in(&project.coder);
	(project, forge)
}

fn url(number: u64) -> String {
	format!("https://github.com/team/app/pull/{number}")
}

fn reply(content: Option<&str>, tool_calls: Vec<ToolCall>) -> SessionRecord {
	SessionRecord::Assistant {
		content: content.map(str::to_owned),
		thinking: None,
		thinking_blocks: Vec::new(),
		tool_calls,
		model: None,
		stop_reason: None,
	}
}

async fn write(project: &Project, header: &SessionHeader, record: SessionRecord) {
	sessions::append_record(&project.chats(), header, &record)
		.await
		.unwrap();
}

/// A call that printed `printed`, after which the turn has no end yet.
async fn opens(project: &Project, header: &SessionHeader, printed: &str) {
	let call = ToolCall {
		id: "c".into(),
		kind: "function".into(),
		function: FunctionCall {
			name: "bash".into(),
			arguments: json!({ "command": "gh pr create" }).to_string(),
		},
		extra_content: None,
	};
	write(project, header, reply(None, vec![call])).await;
	let result = SessionRecord::Tool {
		tool_call_id: "c".into(),
		tool_name: "bash".into(),
		content: json!({ "stdout": printed }).to_string(),
		duration_ms: None,
		images: Vec::new(),
	};
	write(project, header, result).await;
}

async fn ends(project: &Project, header: &SessionHeader) {
	write(project, header, reply(Some("Done."), Vec::new())).await;
}

/// A chat on disk that opened a pull request and ended its turn.
async fn finished(project: &Project, printed: &str) -> SessionHeader {
	let header = project.stalled().await;
	opens(project, &header, printed).await;
	ends(project, &header).await;
	header
}

/// The same, loaded.
async fn loaded(project: &Project, printed: &str) -> (String, Arc<SessionRuntime>) {
	let (id, rt) = project.loaded().await;
	let header = rt.session.lock().await.header.clone();
	opens(project, &header, printed).await;
	ends(project, &header).await;
	(id, rt)
}

/// The files' times count whole milliseconds.
async fn later() {
	tokio::time::sleep(Duration::from_millis(20)).await;
}

async fn until_asked(forge: &Forge, count: usize) {
	let all = async {
		while forge.asked().len() < count {
			tokio::time::sleep(Duration::from_millis(5)).await;
		}
	};
	tokio::time::timeout(Duration::from_secs(10), all).await.unwrap();
}

async fn look(coder: &CoderHandle) -> Vec<RookPullRequest> {
	let mut found = coder.pull_requests().await.unwrap();
	found.sort_by(|a, b| a.url.cmp(&b.url));
	found
}

#[tokio::test]
async fn only_chats_that_are_finished_with_their_pull_request_count() {
	let (project, forge) = with_origin().await;
	let done = finished(&project, &url(1)).await;

	let (_, rt) = loaded(&project, &url(2)).await;
	rt.turn.lock().await.cancel = Some(CancellationToken::new());

	let (_, rt) = loaded(&project, &url(3)).await;
	let mut goal = Goal::new("ship");
	goal.resume_at_ms = Some(i64::MAX);
	goals::restore(&rt, Some(goal));

	let (_, rt) = loaded(&project, &url(4)).await;
	let mut goal = Goal::new("ship");
	goal.rest(GoalStatus::Blocked, "a key");
	goals::restore(&rt, Some(goal));

	let archived = finished(&project, &url(5)).await.id;
	project
		.coder
		.set_session_archived_in(None, archived, true)
		.await
		.unwrap();

	let cut_off = project.stalled().await;
	opens(&project, &cut_off, &url(6)).await;

	let aside = project.stalled().await;
	opens(&project, &aside, &url(7)).await;
	project
		.coder
		.set_stalled_aside_in(None, aside.id.clone())
		.await
		.unwrap();

	finished(&project, "https://github.com/other/app/pull/8").await;
	finished(&project, "https://evil.example/team/app/pull/9").await;

	let found = look(&project.coder).await;

	assert_eq!(forge.asked(), [url(1), url(7)]);
	let sessions: Vec<_> = found.iter().map(|pull| pull.session.clone()).collect();
	assert_eq!(sessions, [done.id, aside.id]);
	let first = &found[0];
	assert_eq!((first.url.as_str(), first.title.as_str()), (url(1).as_str(), "Pull 1"));
	assert_eq!((first.since_ms, first.problem.as_deref()), (OPENED_MS, None));
}

#[tokio::test]
async fn one_pull_request_has_one_entry_of_the_latest_chat() {
	let (project, forge) = with_origin().await;
	finished(&project, &url(1)).await;
	later().await;
	let latest = finished(&project, "https://GitHub.com/Team/App/pull/1").await;

	let found = look(&project.coder).await;

	assert_eq!(forge.asked(), [url(1)]);
	assert_eq!(found.len(), 1);
	assert_eq!((&found[0].session, &found[0].url), (&latest.id, &url(1)));
}

#[tokio::test]
async fn an_answer_is_used_again_until_it_is_old_and_a_merge_for_good() {
	let (project, forge) = with_origin().await;
	finished(&project, &url(1)).await;
	finished(&project, &url(2)).await;
	finished(&project, &url(3)).await;
	forge.says(2, Ok(PullState::Closed));
	forge.says(3, Ok(PullState::Merged));
	forge.takes(50);

	let (first, second) = tokio::join!(look(&project.coder), look(&project.coder));
	let third = look(&project.coder).await;

	assert_eq!(forge.asked(), [url(1), url(2), url(3)], "once for each");
	for found in [first, second, third] {
		assert_eq!(found.len(), 1);
		assert_eq!(found[0].url, url(1));
	}

	project.coder.state.pulls.grow_old();
	forge.says(2, Ok(PullState::Open));
	let again = look(&project.coder).await;

	assert_eq!(forge.asked(), [url(1), url(1), url(2), url(2), url(3)]);
	assert_eq!(again.len(), 2, "a closed one can be reopened");
}

#[tokio::test]
async fn a_failed_question_keeps_what_was_known_and_says_why() {
	let (project, forge) = with_origin().await;
	finished(&project, &url(1)).await;
	look(&project.coder).await;
	project.coder.state.pulls.grow_old();
	forge.says(1, Err("no route"));
	finished(&project, &url(2)).await;
	forge.says(2, Err("401"));

	let found = look(&project.coder).await;
	let again = look(&project.coder).await;

	assert_eq!(found, again, "a failure is not asked again at once");
	assert_eq!(forge.asked(), [url(1), url(1), url(2)]);
	assert_eq!((found[0].title.as_str(), found[0].since_ms), ("Pull 1", OPENED_MS));
	assert_eq!(found[0].problem.as_deref(), Some("no route"));
	assert_eq!(found[1].title, "");
	assert!(found[1].since_ms > OPENED_MS);
	assert_eq!(found[1].problem.as_deref(), Some("401"));
}

#[tokio::test]
async fn a_server_that_is_too_slow_does_not_hold_up_the_look() {
	let (project, forge) = with_origin().await;
	finished(&project, &url(1)).await;
	forge.takes(60_000);
	let pulls = &project.coder.state.pulls;
	pulls.hurried.set(Duration::from_millis(200)).unwrap();

	let found = look(&project.coder).await;

	assert_eq!(found[0].problem.as_deref(), Some(TOO_SLOW));
}

#[tokio::test]
async fn one_known_to_be_closed_stays_away_when_a_later_question_gets_no_answer() {
	let (project, forge) = with_origin().await;
	finished(&project, &url(1)).await;
	forge.says(1, Ok(PullState::Closed));
	assert!(look(&project.coder).await.is_empty());
	let pulls = &project.coder.state.pulls;

	pulls.grow_old();
	forge.says(1, Err("no route"));
	assert!(look(&project.coder).await.is_empty());

	pulls.grow_old();
	forge.takes(60_000);
	pulls.hurried.set(Duration::from_millis(200)).unwrap();
	assert!(look(&project.coder).await.is_empty());
	assert_eq!(forge.asked().len(), 3);
}

#[tokio::test]
async fn an_answers_age_counts_from_when_the_question_began() {
	let (project, forge) = with_origin().await;
	finished(&project, &url(1)).await;
	forge.takes(500);

	look(&project.coder).await;

	let known = project.coder.state.pulls.slot(&url(1)).known();
	assert!(known.asked_at.unwrap().elapsed() >= Duration::from_millis(500));
}

#[tokio::test]
async fn one_look_asks_about_so_many_and_a_few_at_once() {
	let (project, forge) = with_origin().await;
	finished(&project, &url(1)).await;
	later().await;
	for number in 2..=MOST_PER_LOOK as u64 + 1 {
		finished(&project, &url(number)).await;
	}
	forge.takes(20);

	let found = look(&project.coder).await;

	assert_eq!(found.len(), MOST_PER_LOOK);
	assert!(!forge.asked().contains(&url(1)), "the oldest is left out");
	assert_eq!(forge.most_in_flight.load(Ordering::Relaxed), AT_ONCE);
}

#[tokio::test]
async fn a_pull_request_set_aside_stays_away_until_its_chat_is_written_to() {
	let (project, forge) = with_origin().await;
	finished(&project, &url(9)).await;
	later().await;
	let header = finished(&project, "https://GitHub.com/Team/App/pull/9").await;
	let folder = project.folder.as_str();

	project
		.coder
		.set_pull_aside_in(folder, header.id.clone(), "https://GITHUB.com/team/app/pull/9")
		.await
		.unwrap();

	// Neither chat brings it back, and it is not asked about.
	assert!(look(&project.coder).await.is_empty());
	assert!(forge.asked().is_empty());
	let record = SetAside::read(&project.chats()).await;
	assert_eq!(record.pull_of(&header.id, 0), Some(url(9).as_str()));
	assert!(!record.holds(&header.id, 0), "the chat itself is not set aside");

	let restarted = rook(&project.folder, &project.data).await;
	let forge = stand_in(&restarted);
	assert!(look(&restarted).await.is_empty());

	later().await;
	project.ask(&header).await;
	ends(&project, &header).await;

	let found = look(&restarted).await;
	assert_eq!(found.len(), 1);
	assert_eq!(forge.asked(), [url(9)]);
}

#[tokio::test]
async fn only_a_chat_with_a_pull_request_of_the_project_can_set_one_aside() {
	let (project, _forge) = with_origin().await;
	let without = project.stalled().await.id;
	let foreign = finished(&project, "https://github.com/other/app/pull/8").await.id;
	let folder = project.folder.as_str();

	for id in [without, foreign, "nobody".to_owned(), "../up".to_owned()] {
		let refused = project.coder.set_pull_aside_in(folder, id.clone(), &url(8)).await;
		assert!(refused.is_err(), "{id}");
	}
	assert_eq!(SetAside::read(&project.chats()).await.pull_chats().count(), 0);
}

#[tokio::test]
async fn only_the_pull_request_the_owner_saw_is_set_aside() {
	let (project, _forge) = with_origin().await;
	let header = finished(&project, &url(7)).await;
	// The chat moves on before the click lands.
	later().await;
	opens(&project, &header, &url(8)).await;
	ends(&project, &header).await;
	let folder = project.folder.as_str();

	for shown in [url(7), "https://evil.example/team/app/pull/8".to_owned(), String::new()] {
		let refused = project.coder.set_pull_aside_in(folder, header.id.clone(), &shown).await;
		let why = refused.unwrap_err().to_string();
		assert!(why.contains("another pull request"), "{shown}: {why}");
	}
	assert_eq!(SetAside::read(&project.chats()).await.pull_chats().count(), 0);
}

#[tokio::test]
async fn deleting_a_chat_forgets_its_pull_requests_mark() {
	let (project, _forge) = with_origin().await;
	let id = finished(&project, &url(1)).await.id;
	project
		.coder
		.set_pull_aside_in(project.folder.as_str(), id.clone(), &url(1))
		.await
		.unwrap();

	project.coder.delete_session_in(None, id).await.unwrap();

	assert_eq!(SetAside::read(&project.chats()).await.pull_chats().count(), 0);
}

#[tokio::test]
async fn a_merge_that_went_through_is_not_asked_about() {
	let (project, forge) = with_origin().await;
	finished(&project, &url(1)).await;
	finished(&project, &url(2)).await;
	let pulls = &project.coder.state.pulls;

	let merged = pulls.merging(&url(1), async { Ok::<(), String>(()) }).await;
	let refused = pulls.merging(&url(2), async { Err("moved".to_owned()) }).await;

	assert_eq!((merged, refused), (Ok(()), Err("moved".to_owned())));
	let found = look(&project.coder).await;
	assert_eq!(found.len(), 1);
	assert_eq!(forge.asked(), [url(2)]);
}

#[tokio::test]
async fn a_merge_waits_for_no_question_and_no_late_answer_undoes_it() {
	let (project, forge) = with_origin().await;
	// One more than are asked at once, so that one waits for its turn.
	let count = AT_ONCE as u64 + 1;
	for number in 1..=count {
		finished(&project, &url(number)).await;
	}
	let held = forge.gate.write().await;
	let coder = project.coder.clone();
	let looking = tokio::spawn(async move { look(&coder).await });
	until_asked(&forge, AT_ONCE).await;

	let pulls = &project.coder.state.pulls;
	for number in 1..=count {
		let address = url(number);
		let merge = pulls.merging(&address, async { Ok::<(), String>(()) });
		tokio::time::timeout(Duration::from_secs(10), merge)
			.await
			.unwrap()
			.unwrap();
	}
	drop(held);

	assert!(looking.await.unwrap().is_empty());
	assert!(pulls.knows_merged(&url(1)));
}

#[tokio::test]
async fn a_look_during_a_merge_waits_and_finds_it_merged() {
	let (project, forge) = with_origin().await;
	finished(&project, &url(7)).await;
	let (started, has_started) = tokio::sync::oneshot::channel();
	let (finish, finished_merge) = tokio::sync::oneshot::channel::<()>();
	let state = project.coder.state.clone();
	let folder = project.folder.clone();
	let merging = tokio::spawn(async move {
		// The reviewer's chat may spell the address another way.
		let address = address_of(&folder, "https://GitHub.com/Team/App/pull/007");
		let merge = async {
			started.send(()).unwrap();
			finished_merge.await
		};
		state.pulls.merging(&address, merge).await
	});
	has_started.await.unwrap();

	let looking = look(&project.coder);
	tokio::pin!(looking);
	let early = tokio::time::timeout(Duration::from_millis(200), &mut looking).await;
	assert!(early.is_err(), "the look did not wait");
	finish.send(()).unwrap();

	assert!(looking.await.is_empty());
	merging.await.unwrap().unwrap();
	assert!(forge.asked().is_empty());
}
