use std::time::Duration;

use moon_protocol::assistant::{RookGoal, RookNeed, RookNeedKind};

use super::*;
use crate::issues::Issue;

const REPO: &str = "git.example.com/team/app";

fn row(repo: &str, number: u32, column: IssueColumn) -> IssueRow {
	IssueRow {
		repo: repo.into(),
		number,
		title: format!("Issue {number}"),
		url: String::new(),
		column,
		chat: None,
		labels: Vec::new(),
		milestone: None,
		assignees: Vec::new(),
		comment_count: 0,
		updated_at: format!("2026-12-31T10:00:{number:02}Z"),
		waits_for: Vec::new(),
	}
}

fn issue(number: u32, column: IssueColumn) -> Issue {
	Issue {
		row: row(REPO, number, column),
		depends_on: Vec::new(),
	}
}

fn key(number: u32) -> String {
	format!("{REPO}#{number}")
}

fn project(id: &str) -> Project {
	Project {
		shown: IssueRepo {
			id: id.into(),
			name: id.split_once('/').unwrap().1.into(),
			folder_path: format!("/{id}"),
			error: None,
		},
		source: Err("not asked in these tests".into()),
	}
}

fn mark() -> DateTime<Utc> {
	"2026-12-31T10:00:00Z".parse().unwrap()
}

struct Desk {
	_folder: tempfile::TempDir,
	dir: Utf8PathBuf,
	board: Board,
}

impl Desk {
	fn with(issues: Vec<Issue>) -> Self {
		let folder = tempfile::tempdir().unwrap();
		let dir = Utf8PathBuf::from_path_buf(folder.path().into()).unwrap();
		let board = Board::open(&dir, "work");
		let mut desk = Self {
			_folder: folder,
			dir,
			board,
		};
		desk.reads(REPO, None, Ok(issues));
		desk
	}

	fn reads(&mut self, repo: &str, since: Option<DateTime<Utc>>, result: Result<Vec<Issue>, String>) {
		self.reads_from(Instant::now(), repo, since, result);
	}

	fn reads_from(
		&mut self,
		began: Instant,
		repo: &str,
		since: Option<DateTime<Utc>>,
		result: Result<Vec<Issue>, String>,
	) {
		let reading = result.map(|issues| Reading { issues, mark: mark() });
		let project = project(repo);
		let shown = vec![project.shown.clone()];
		self.board.take(shown, vec![(project, since, reading)], began);
	}

	fn in_column(&self, column: IssueColumn) -> Vec<u32> {
		let rows = self.board.list().issues;
		rows
			.iter()
			.filter(|row| row.column == column)
			.map(|row| row.number)
			.collect()
	}

	/// The chat of issue `number`, named after it, has its task.
	fn starts(&mut self, number: u32, is_automatic: bool) {
		let key = key(number);
		self
			.board
			.begin(&key, &format!("s{number}"), "/app", "title", is_automatic);
		self.board.keep(issue(number, IssueColumn::Working));
		self.board.began(&key, is_automatic);
	}

	/// Long enough to count.
	fn sees(&mut self, states: &[(u32, RookState)]) {
		for _ in 0..SIGHTINGS {
			let facts: Vec<_> = states
				.iter()
				.map(|(number, state)| facts(&format!("s{number}"), *state))
				.collect();
			self.board.see(&facts);
		}
	}

	fn loses(&mut self, number: u32, gone: Gone) {
		for _ in 0..SIGHTINGS {
			self.board.set_lost([(format!("s{number}"), gone)].into());
		}
	}

	fn restarts(&mut self) {
		self.board = Board::open(&self.dir, "work");
	}
}

fn facts(id: &str, state: RookState) -> RookFacts {
	let needs_owner = matches!(state, RookState::WaitingForOwner | RookState::Stalled);
	let need = needs_owner.then(|| RookNeed {
		kind: RookNeedKind::Stalled,
		since_ms: 0,
		why: String::new(),
	});
	RookFacts {
		id: id.into(),
		state,
		need,
		set_aside: false,
		goal: None,
		waiting_for: Vec::new(),
		changed_at_ms: None,
		change: String::new(),
		commits: Vec::new(),
		pull_request: None,
		worked_ms: 0,
		stalled_ms: 0,
		stalled_since_ms: None,
		events: Vec::new(),
	}
}

use IssueColumn::{Backlog, Done, NeedsYou, Todo, Working};

// --- Reading ---

#[test]
fn changes_add_and_replace_and_a_whole_read_drops_what_is_gone() {
	let mut desk = Desk::with(vec![issue(1, Backlog), issue(2, Backlog)]);
	desk.reads(REPO, Some(mark()), Ok(vec![issue(2, Todo), issue(3, Backlog)]));
	assert_eq!((desk.in_column(Backlog), desk.in_column(Todo)), (vec![3, 1], vec![2]));
	desk.reads(REPO, None, Ok(vec![issue(3, Backlog)]));
	assert_eq!((desk.in_column(Backlog), desk.in_column(Todo)), (vec![3], vec![]));
}

#[test]
fn a_read_that_began_before_a_move_does_not_undo_it() {
	let mut desk = Desk::with(vec![issue(1, Backlog)]);
	let began = Instant::now();
	desk.board.moved_by_owner(issue(1, Todo), &IssueSpot::Last);
	for since in [Some(mark()), None] {
		desk.reads_from(began, REPO, since, Ok(vec![issue(1, Backlog)]));
		assert_eq!(desk.in_column(Todo), [1]);
	}
	// A whole read from before an issue was made does not drop it.
	desk.board.keep(issue(9, Backlog));
	desk.reads_from(began, REPO, None, Ok(vec![]));
	assert_eq!(desk.in_column(Backlog), [9]);
	// A later one counts.
	desk.reads(REPO, Some(mark()), Ok(vec![issue(1, Backlog)]));
	assert_eq!(desk.in_column(Todo), [] as [u32; 0]);
}

#[test]
fn a_failed_repository_keeps_its_cards_and_is_left_alone_for_a_while() {
	let mut desk = Desk::with(vec![issue(1, Backlog)]);
	desk.reads(REPO, Some(mark()), Err("down".into()));
	let list = desk.board.list();
	assert_eq!((list.issues.len(), list.repos[0].error.as_deref()), (1, Some("down")));
	assert!(desk.board.to_read(vec![project(REPO)], false).is_empty());
	assert_eq!(desk.board.to_read(vec![project(REPO)], true).len(), 1);
	// It goes on from where it was, and the error goes.
	desk.board.repos[0].not_before = None;
	assert_eq!(desk.board.to_read(vec![project(REPO)], false)[0].1, Some(mark()));
	desk.reads(REPO, Some(mark()), Ok(vec![]));
	assert_eq!(desk.board.list().repos[0].error, None);
}

#[test]
fn a_new_repository_is_read_whole_and_one_that_left_takes_its_cards_along() {
	let mut desk = Desk::with(vec![issue(1, Backlog)]);
	let other = "git.example.com/team/site";
	let wanted = desk.board.to_read(vec![project(REPO), project(other)], false);
	assert_eq!(
		wanted.iter().map(|(_, since)| *since).collect::<Vec<_>>(),
		[Some(mark()), None]
	);
	desk.reads(other, None, Ok(vec![]));
	assert!(desk.board.list().issues.is_empty());
}

#[test]
fn the_same_name_on_two_servers_is_two_repositories() {
	let other = "git.example.org/team/app";
	let mut desk = Desk::with(vec![]);
	let read = |repo: &str| {
		let issues = vec![Issue {
			row: row(repo, 1, Backlog),
			depends_on: vec![],
		}];
		(project(repo), None, Ok(Reading { issues, mark: mark() }))
	};
	let shown = vec![project(REPO).shown, project(other).shown];
	desk.board.take(shown, vec![read(REPO), read(other)], Instant::now());
	desk.board.moved_by_owner(issue(1, Todo), &IssueSpot::Last);
	let places: Vec<_> = desk
		.board
		.list()
		.issues
		.iter()
		.map(|row| (row.repo.clone(), row.column))
		.collect();
	assert!(places.contains(&(REPO.into(), Todo)) && places.contains(&(other.into(), Backlog)));
}

// --- Order ---

#[test]
fn todo_has_the_owners_order_and_keeps_it_over_a_restart() {
	let mut desk = Desk::with(vec![issue(1, Todo), issue(2, Todo), issue(3, Todo)]);
	assert_eq!(desk.in_column(Todo), [3, 2, 1]);
	desk.board.place(&key(1), &IssueSpot::First);
	desk.board.place(&key(3), &IssueSpot::After { key: key(1) });
	assert_eq!(desk.in_column(Todo), [1, 3, 2]);
	desk.board.place(&key(2), &IssueSpot::Before { key: key(3) });
	desk.board.place(&key(1), &IssueSpot::Last);
	assert_eq!(desk.in_column(Todo), [2, 3, 1]);
	desk.board.place(&key(3), &IssueSpot::Before { key: key(3) });
	desk.restarts();
	desk.reads(REPO, None, Ok(vec![issue(1, Todo), issue(2, Todo), issue(3, Todo)]));
	assert_eq!(desk.in_column(Todo), [2, 3, 1]);
}

#[test]
fn cards_that_are_not_shown_keep_their_place() {
	let mut desk = Desk::with(vec![issue(1, Todo), issue(2, Todo)]);
	desk.board.saved.order = vec!["away#1".into(), key(1), "away#2".into(), key(2)];
	desk.board.place(&key(2), &IssueSpot::Before { key: key(1) });
	assert_eq!(desk.board.saved.order, ["away#1", &key(2), &key(1), "away#2"]);
}

#[test]
fn a_card_that_leaves_todo_leaves_the_order() {
	let mut desk = Desk::with(vec![issue(1, Todo), issue(2, Todo)]);
	desk.board.place(&key(1), &IssueSpot::First);
	desk.board.moved_by_owner(issue(1, Done), &IssueSpot::Last);
	assert_eq!(desk.board.saved.order, [key(2)]);
}

#[test]
fn a_saved_board_that_cannot_be_read_is_set_aside() {
	let mut desk = Desk::with(vec![]);
	let file = desk.dir.join("work/issues.json");
	std::fs::create_dir_all(file.parent().unwrap()).unwrap();
	std::fs::write(&file, "{ half").unwrap();
	desk.restarts();
	desk.board.set_starts(true, 3);
	assert_eq!(
		std::fs::read_to_string(file.with_extension("json.bad")).unwrap(),
		"{ half"
	);
	desk.restarts();
	assert_eq!((desk.board.saved.is_on, desk.board.saved.limit), (true, 3));
}

// --- A card follows its chat ---

fn moves(desk: &mut Desk) -> Vec<Step> {
	let steps = desk.board.steps();
	for step in &steps {
		if let Step::Move { key, column } = step {
			let number = key.rsplit_once('#').unwrap().1.parse().unwrap();
			desk.board.keep(issue(number, *column));
		}
		desk.board.did(step);
	}
	steps
}

#[test]
fn a_question_moves_the_card_and_an_answer_moves_it_back() {
	let mut desk = Desk::with(vec![issue(1, Todo)]);
	desk.starts(1, false);
	let to = |column| vec![Step::Move { key: key(1), column }];
	desk.sees(&[(1, RookState::Working)]);
	assert_eq!(moves(&mut desk), []);
	desk.sees(&[(1, RookState::WaitingForOwner)]);
	assert_eq!(moves(&mut desk), to(NeedsYou));
	assert_eq!(moves(&mut desk), []);
	desk.sees(&[(1, RookState::Working)]);
	assert_eq!(moves(&mut desk), to(Working));
	for state in [RookState::Stalled, RookState::Done] {
		desk.sees(&[(1, state)]);
		assert_eq!(moves(&mut desk), to(NeedsYou), "{state:?}");
		desk.sees(&[(1, RookState::WaitingForJob)]);
		assert_eq!(moves(&mut desk), to(Working));
	}
	// The owner's pause leaves it where it is.
	desk.sees(&[(1, RookState::Idle)]);
	assert_eq!(moves(&mut desk), []);
}

#[test]
fn a_state_of_a_moment_moves_nothing() {
	let mut desk = Desk::with(vec![issue(1, Todo)]);
	desk.starts(1, true);
	desk.board.see(&[facts("s1", RookState::Stalled)]);
	assert_eq!(moves(&mut desk), []);
	desk.board.see(&[facts("s1", RookState::Working)]);
	desk.board.see(&[facts("s1", RookState::Stalled)]);
	assert_eq!((moves(&mut desk), desk.board.saved.failures), (vec![], 0));
}

#[test]
fn a_card_the_owner_took_back_stays_where_they_put_it() {
	let mut desk = Desk::with(vec![issue(1, Todo)]);
	desk.starts(1, false);
	desk.board.moved_by_owner(issue(1, Backlog), &IssueSpot::Last);
	desk.sees(&[(1, RookState::WaitingForOwner)]);
	assert_eq!(moves(&mut desk), []);
	// Started again, it follows again.
	desk.board.began(&key(1), false);
	desk.sees(&[(1, RookState::WaitingForOwner)]);
	assert_eq!(moves(&mut desk).len(), 1);
}

#[test]
fn a_card_moved_on_by_hand_waits_for_the_next_change_of_its_chat() {
	let mut desk = Desk::with(vec![issue(1, Todo)]);
	desk.starts(1, false);
	desk.sees(&[(1, RookState::WaitingForOwner)]);
	moves(&mut desk);
	desk.board.moved_by_owner(issue(1, Working), &IssueSpot::Last);
	// Still the same question: one move back, as the chat does wait.
	assert_eq!(moves(&mut desk).len(), 1);
	desk.board.moved_by_owner(issue(1, NeedsYou), &IssueSpot::Last);
	assert_eq!(moves(&mut desk), []);
}

#[test]
fn a_closed_issue_puts_its_chat_away_once_it_rests() {
	let mut desk = Desk::with(vec![issue(1, Todo)]);
	desk.starts(1, false);
	desk.board.keep(issue(1, Done));
	desk.sees(&[(1, RookState::Working)]);
	assert_eq!(moves(&mut desk), []);
	desk.sees(&[(1, RookState::Done)]);
	assert_eq!(moves(&mut desk), [Step::Archive { key: key(1) }]);
	assert_eq!(moves(&mut desk), []);
	assert!(!desk.board.has_chats());
	// It is still known, so that it can be opened from the card.
	desk.restarts();
	assert_eq!(desk.board.chat(&key(1)).unwrap().session, "s1");
}

#[test]
fn a_chat_is_dropped_with_its_issue_but_not_while_the_server_is_away() {
	let mut desk = Desk::with(vec![issue(1, Todo)]);
	desk.starts(1, false);
	desk.restarts();
	desk.reads(REPO, None, Err("down".into()));
	desk.board.drop_old_chats();
	assert!(desk.board.chat(&key(1)).is_some());
	desk.reads(REPO, None, Ok(vec![]));
	desk.board.drop_old_chats();
	assert!(desk.board.chat(&key(1)).is_none());
}

#[test]
fn a_chat_that_is_lost_gives_its_place_back_and_its_card_to_the_owner() {
	let mut desk = on(Desk::with(vec![issue(1, Todo), issue(2, Todo)]), 1);
	desk.starts(1, true);
	assert_eq!(desk.board.next_start(), Start::Nothing);
	desk.loses(1, Gone::Deleted);
	let to = Step::Move {
		key: key(1),
		column: NeedsYou,
	};
	assert!(desk.board.wants(&to));
	assert_eq!(moves(&mut desk), [to]);
	assert!(desk.board.chat(&key(1)).is_none());
	assert_eq!(desk.board.next_start(), Start::Issue(key(2)));
	// One whose card is elsewhere is only forgotten.
	desk.board.begin(&key(2), "s2", "/app", "title", true);
	desk.loses(2, Gone::Deleted);
	assert_eq!(moves(&mut desk), []);
	assert_eq!(desk.board.next_start(), Start::Issue(key(2)));
	// One that was archived by hand can be brought back.
	desk.board.begin(&key(2), "s2", "/app", "title", true);
	desk.loses(2, Gone::Archived);
	assert_eq!(moves(&mut desk), []);
	assert!(desk.board.chat(&key(2)).unwrap().is_archived);
	assert_eq!(desk.board.next_start(), Start::Issue(key(2)));
}

#[test]
fn a_chat_is_not_lost_after_one_look_nor_for_the_one_before_it() {
	let mut desk = on(Desk::with(vec![issue(1, Todo)]), 1);
	desk.starts(1, true);
	desk.board.set_lost([("s1".into(), Gone::Deleted)].into());
	assert_eq!(moves(&mut desk), []);
	// Seen again in between: counted anew.
	desk.board.set_lost(HashMap::new());
	desk.board.set_lost([("s1".into(), Gone::Deleted)].into());
	assert_eq!(moves(&mut desk), []);
	assert!(desk.board.chat(&key(1)).is_some());

	// Its card waits to move when the issue gets a new chat.
	desk.loses(1, Gone::Deleted);
	let steps = desk.board.steps();
	assert_eq!(steps.len(), 1);
	desk.board.begin(&key(1), "new", "/app", "title", false);
	desk.board.began(&key(1), false);
	desk.board.did(&steps[0]);
	assert_eq!(desk.board.chat(&key(1)).unwrap().session, "new");
}

#[test]
fn a_chat_the_owner_brings_back_by_hand_counts_again() {
	let mut desk = on(Desk::with(vec![issue(1, Todo), issue(2, Todo)]), 1);
	desk.starts(1, true);
	desk.loses(1, Gone::Archived);
	moves(&mut desk);
	assert_eq!(desk.in_column(NeedsYou), [1]);
	desk.board.set_lost(HashMap::new());
	desk.sees(&[(1, RookState::Working)]);
	assert_eq!(desk.board.next_start(), Start::Nothing);
	assert_eq!(moves(&mut desk).len(), 1);
	assert_eq!(desk.in_column(Working), [1]);
	// That of a closed issue stays out, or it would be archived at once again.
	desk.board.keep(issue(1, Done));
	desk.sees(&[(1, RookState::Idle)]);
	assert_eq!(moves(&mut desk), [Step::Archive { key: key(1) }]);
	desk.sees(&[(1, RookState::Idle)]);
	assert_eq!(moves(&mut desk), []);
}

#[test]
fn a_step_is_not_wanted_once_the_owner_moved_the_card() {
	let mut desk = Desk::with(vec![issue(1, Todo)]);
	desk.starts(1, false);
	desk.sees(&[(1, RookState::WaitingForOwner)]);
	let steps = desk.board.steps();
	assert!(desk.board.wants(&steps[0]));
	desk.board.moved_by_owner(issue(1, Backlog), &IssueSpot::Last);
	assert!(!desk.board.wants(&steps[0]));
}

#[test]
fn a_chat_at_work_takes_a_place_wherever_its_card_is() {
	let mut desk = on(Desk::with(vec![issue(1, Todo), issue(2, Todo)]), 1);
	desk.starts(1, true);
	desk.sees(&[(1, RookState::Working)]);
	desk.board.moved_by_owner(issue(1, Todo), &IssueSpot::First);
	assert_eq!(desk.board.next_start(), Start::Nothing);
	desk.board.set_starts(true, 2);
	assert_eq!(desk.board.next_start(), Start::Issue(key(2)));
	desk.sees(&[(1, RookState::Idle)]);
	assert_eq!(desk.board.next_start(), Start::Issue(key(1)));
}

#[test]
fn a_finished_chat_does_not_hide_later_failures() {
	let mut desk = on(Desk::with(vec![issue(1, Todo), issue(2, Todo)]), 8);
	desk.starts(1, true);
	desk.sees(&[(1, RookState::Done)]);
	for failures in 1..=2 {
		moves(&mut desk);
		desk.board.could_not_start("no login");
		desk.sees(&[(1, RookState::Done)]);
		moves(&mut desk);
		assert_eq!(desk.board.saved.failures, failures);
	}
	rests(&desk, "no login");
}

#[test]
fn a_start_that_was_cut_off_is_still_known() {
	let mut desk = Desk::with(vec![issue(1, Todo)]);
	desk.board.begin(&key(1), "s1", "/app", "title", true);
	desk.restarts();
	assert_eq!(desk.board.open_chats().len(), 1);
}

#[test]
fn the_owners_start_is_a_yes_that_stays() {
	let mut desk = Desk::with(vec![issue(1, Todo), issue(2, Todo)]);
	desk.starts(1, false);
	desk.starts(2, true);
	assert!(desk.board.has_yes("s1") && !desk.board.has_yes("s2"));
	assert!(!desk.board.has_yes("a chat without an issue"));
	assert!(!desk.board.give_yes(&key(1)), "nothing new");
	assert!(desk.board.give_yes(&key(2)));
	// Going on by itself later takes nothing back, nor does a restart.
	desk.board.began(&key(1), true);
	desk.restarts();
	assert!(desk.board.has_yes("s1") && desk.board.has_yes("s2"));
}

// --- Starting by itself ---

fn on(mut desk: Desk, limit: u8) -> Desk {
	desk.board.set_starts(true, limit);
	desk
}

fn rests(desk: &Desk, word: &str) {
	let Start::Rests(why) = desk.board.next_start() else {
		panic!("{:?}", desk.board.next_start());
	};
	assert!(why.contains(word), "{why}");
	assert_eq!(desk.board.list().starts.rests, Some(why));
}

#[test]
fn it_takes_the_first_of_todo_and_never_the_backlog() {
	let mut desk = Desk::with(vec![issue(1, Todo), issue(2, Todo), issue(3, Backlog)]);
	assert_eq!(desk.board.next_start(), Start::Nothing);
	desk = on(desk, 2);
	desk.board.place(&key(1), &IssueSpot::First);
	assert_eq!(desk.board.next_start(), Start::Issue(key(1)));
	desk.board.moved_by_owner(issue(1, Done), &IssueSpot::Last);
	desk.board.moved_by_owner(issue(2, Done), &IssueSpot::Last);
	assert_eq!(desk.board.next_start(), Start::Nothing);
	desk.board.set_starts(false, 2);
	assert_eq!(desk.board.next_start(), Start::Nothing);
}

#[test]
fn a_third_never_starts_also_when_both_wait_for_an_answer() {
	let mut desk = on(Desk::with((1..=4).map(|number| issue(number, Todo)).collect()), 2);
	desk.starts(1, true);
	assert!(matches!(desk.board.next_start(), Start::Issue(_)));
	desk.starts(2, true);
	assert_eq!(desk.board.next_start(), Start::Nothing);
	for state in [RookState::WaitingForOwner, RookState::Idle, RookState::WaitingForJob] {
		desk.sees(&[(1, state), (2, state)]);
		moves(&mut desk);
		assert_eq!(desk.board.next_start(), Start::Nothing, "{state:?}");
	}
	// A finished one makes room.
	desk.sees(&[(1, RookState::Done), (2, RookState::WaitingForOwner)]);
	moves(&mut desk);
	assert_eq!(desk.board.next_start(), Start::Issue(key(4)));
}

#[test]
fn work_of_another_pc_takes_a_place() {
	let desk = on(Desk::with(vec![issue(1, Working), issue(2, Todo)]), 1);
	assert_eq!(desk.board.next_start(), Start::Nothing);
}

#[test]
fn five_things_that_need_the_owner_hold_up_new_work() {
	let mut desk = on(Desk::with((1..=4).map(|number| issue(number, Todo)).collect()), 8);
	for number in 1..=3 {
		desk.starts(number, true);
	}
	let finished = [1, 2, 3].map(|number| facts(&format!("s{number}"), RookState::Done));
	let waiting = |count: usize| (0..count).map(|index| facts(&format!("other{index}"), RookState::WaitingForOwner));
	desk
		.board
		.see(&finished.iter().cloned().chain(waiting(2)).collect::<Vec<_>>());
	rests(&desk, "5 things need you");
	desk
		.board
		.see(&finished.iter().cloned().chain(waiting(1)).collect::<Vec<_>>());
	assert_eq!(desk.board.next_start(), Start::Issue(key(4)));
}

#[test]
fn a_chat_that_was_set_aside_does_not_hold_up_new_work() {
	let mut desk = on(Desk::with(vec![issue(1, Todo)]), 2);
	let stalled = |index: usize| facts(&format!("other{index}"), RookState::Stalled);
	let mut all: Vec<_> = (0..5).map(stalled).collect();
	desk.board.see(&all);
	rests(&desk, "5 things need you");
	(all[0].need, all[0].set_aside) = (None, true);
	desk.board.see(&all);
	assert_eq!(desk.board.next_start(), Start::Issue(key(1)));
}

#[test]
fn a_plan_limit_holds_up_new_work() {
	let mut desk = on(Desk::with(vec![issue(1, Todo)]), 2);
	let mut limited = facts("other", RookState::WaitingForJob);
	limited.waiting_for = vec!["its plan limit to reset".into()];
	desk.board.see(&[limited]);
	rests(&desk, "plan limit");
}

#[test]
fn two_failures_in_a_row_stop_it_until_the_owner_acts() {
	let mut desk = on(Desk::with((1..=4).map(|number| issue(number, Todo)).collect()), 8);
	desk.starts(1, true);
	desk.starts(2, true);
	desk.sees(&[(1, RookState::Stalled), (2, RookState::Working)]);
	moves(&mut desk);
	assert!(matches!(desk.board.next_start(), Start::Issue(_)));
	desk.sees(&[(1, RookState::Stalled), (2, RookState::Stalled)]);
	moves(&mut desk);
	rests(&desk, "failed");
	desk.restarts();
	desk.reads(
		REPO,
		None,
		Ok(vec![issue(1, NeedsYou), issue(2, NeedsYou), issue(3, Todo)]),
	);
	rests(&desk, "failed");
	desk.board.set_starts(true, 8);
	assert_eq!(desk.board.next_start(), Start::Issue(key(3)));

	// One that ends well in between starts the count anew, and so does the owner.
	desk.board.could_not_start("no login");
	desk.sees(&[(1, RookState::Working)]);
	moves(&mut desk);
	desk.sees(&[(1, RookState::Done)]);
	moves(&mut desk);
	assert_eq!(desk.board.saved.failures, 0);
	desk.board.could_not_start("no login");
	desk.board.could_not_start("no login");
	rests(&desk, "no login");
	desk.board.began(&key(2), false);
	assert_eq!(desk.board.saved.failures, 0);
}

#[test]
fn a_chat_the_owner_started_may_fail_without_stopping_the_rest() {
	let mut desk = on(Desk::with(vec![issue(1, Todo), issue(2, Todo)]), 8);
	desk.starts(1, false);
	desk.sees(&[(1, RookState::Stalled)]);
	moves(&mut desk);
	assert_eq!(desk.board.saved.failures, 0);
}

#[test]
fn an_issue_waits_for_the_open_ones_it_depends_on() {
	let needs = |number, others: &[u32]| Issue {
		depends_on: others.iter().map(|other| key(*other)).collect(),
		..issue(number, Todo)
	};
	// #1 waits for #9 and for itself, and #77 is not on the board.
	let mut desk = on(
		Desk::with(vec![needs(1, &[9, 1, 77]), issue(2, Todo), issue(9, Backlog)]),
		2,
	);
	desk.board.place(&key(1), &IssueSpot::First);
	assert_eq!(desk.board.next_start(), Start::Issue(key(2)));
	let waits = |desk: &Desk| {
		let rows = desk.board.list().issues;
		rows.into_iter().find(|row| row.number == 1).unwrap().waits_for
	};
	assert_eq!(waits(&desk), ["#9"]);
	desk.board.keep(issue(9, Done));
	assert_eq!(waits(&desk), [] as [&str; 0]);
	assert_eq!(desk.board.next_start(), Start::Issue(key(1)));
}

#[test]
fn a_taken_back_card_can_be_started_again_by_itself() {
	let mut desk = on(Desk::with(vec![issue(1, Todo)]), 1);
	desk.starts(1, true);
	assert_eq!(desk.board.next_start(), Start::Nothing);
	desk.board.moved_by_owner(issue(1, Todo), &IssueSpot::Last);
	assert_eq!(desk.board.next_start(), Start::Issue(key(1)));
}

#[test]
fn the_limit_stays_in_its_bounds() {
	let mut desk = Desk::with(vec![]);
	for (asked, kept) in [(0, 1), (3, 3), (200, 8)] {
		desk.board.set_starts(true, asked);
		assert_eq!(desk.board.list().starts.limit, kept);
	}
}

#[test]
fn a_card_says_what_its_chat_does() {
	let said = |change: &dyn Fn(&mut RookFacts), state| {
		let mut facts = facts("s", state);
		change(&mut facts);
		note_of(&facts)
	};
	let goal = |facts: &mut RookFacts| {
		facts.goal = Some(RookGoal {
			text: String::new(),
			status: String::new(),
			note: "needs a key".into(),
		});
	};
	assert_eq!(said(&goal, RookState::WaitingForOwner), "needs a key");
	assert_eq!(said(&|_| {}, RookState::WaitingForOwner), "Asks you something");
	assert_eq!(said(&goal, RookState::Stalled), "Stopped. needs a key");
	assert_eq!(said(&|_| {}, RookState::Done), "Says it is finished");
	let ready = said(
		&|facts| facts.pull_request = Some("https://x/pulls/3".into()),
		RookState::Done,
	);
	assert_eq!(ready, "Ready to merge: https://x/pulls/3");
	let waits = said(
		&|facts| facts.waiting_for = vec!["cargo test".into()],
		RookState::WaitingForJob,
	);
	assert_eq!(waits, "Waits for cargo test");
	assert_eq!(said(&|_| {}, RookState::Working), "At work");
	assert_eq!(said(&|_| {}, RookState::Idle), "Paused");
}

#[test]
fn github_is_asked_only_once_a_minute() {
	let mut desk = Desk::with(vec![]);
	let mut counted = project("github.com/team/app");
	let mut remote = crate::forge::testing::remote_on("https://github.com");
	remote.kind = crate::forge::ForgeKind::GitHub;
	counted.source = Ok(remote);
	let reading = Ok(Reading {
		issues: vec![],
		mark: mark(),
	});
	let shown = vec![counted.shown.clone()];
	desk
		.board
		.take(shown, vec![(counted.clone(), None, reading)], Instant::now());
	assert!(desk.board.to_read(vec![counted.clone()], false).is_empty());
	assert!(!desk.board.is_older_than(Duration::from_secs(5)));
	assert_eq!(desk.board.to_read(vec![counted], true).len(), 1);
}
