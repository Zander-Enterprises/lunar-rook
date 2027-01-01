//! What the Issues board remembers and the rules it runs by (ADR 0197, 0198).
//! Nothing here asks a server, a chat or a model: `issues.rs` and the coder do.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

use camino::{Utf8Path, Utf8PathBuf};
use chrono::{DateTime, Utc};
use moon_protocol::assistant::{RookFacts, RookState};
use moon_protocol::issues::{IssueChat, IssueColumn, IssueList, IssueRepo, IssueRow, IssueSpot, IssueStarts};
use serde::{Deserialize, Serialize};

use crate::issues::{Issue, Project, Reading};

const FILE: &str = "issues.json";
/// Everything is read again after this, to notice an issue that was deleted.
const WHOLE_EVERY: Duration = Duration::from_secs(300);
/// A repository that failed is left alone this long.
const RETRY_AFTER: Duration = Duration::from_secs(60);
/// GitHub counts requests.
const COUNTED_EVERY: Duration = Duration::from_secs(60);
/// So many things waiting for the owner hold up new work.
pub const MOST_WAITING: usize = 5;
const MOST_FAILURES: u8 = 2;
/// A chat must be seen in a state this often before its card moves. Between two
/// turns, and while Rook starts, it looks stopped for a moment.
const SIGHTINGS: u8 = 2;
pub const LIMITS: std::ops::RangeInclusive<u8> = 1..=8;

/// What outlives the window.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Saved {
	/// Keys of Todo, the most important first. Also of cards that can't be
	/// shown now, as when their repository can't be read.
	order: Vec<String>,
	/// By the key of the issue.
	chats: BTreeMap<String, Chat>,
	is_on: bool,
	limit: u8,
	/// Chats in a row that Rook started and that failed.
	failures: u8,
	/// Why the last one could not even be started.
	trouble: String,
}

impl Default for Saved {
	fn default() -> Self {
		Self {
			order: Vec::new(),
			chats: BTreeMap::new(),
			is_on: false,
			limit: IssueStarts::default().limit,
			failures: 0,
			trouble: String::new(),
		}
	}
}

/// The chat that works on an issue.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Chat {
	pub session: String,
	/// The project it is filed under.
	pub folder: String,
	pub title: String,
	/// The card moves with the chat. Off after the owner took the card back.
	follows: bool,
	/// Where the chat last put the card.
	column: Option<IssueColumn>,
	/// Rook started it by itself.
	is_automatic: bool,
	/// The owner pressed Start, which is their yes to its plan. It stays.
	pub has_yes: bool,
	has_failed: bool,
	/// Its success was counted.
	has_ended: bool,
	pub is_archived: bool,
}

#[derive(Debug)]
struct Known {
	shown: IssueRepo,
	mark: Option<DateTime<Utc>>,
	not_before: Option<Instant>,
	read_whole_at: Option<Instant>,
}

impl Known {
	fn new(shown: IssueRepo) -> Self {
		Self {
			shown,
			mark: None,
			not_before: None,
			read_whole_at: None,
		}
	}
}

/// How a chat was seen, and how often in a row.
#[derive(Debug)]
struct Seen {
	state: RookState,
	times: u8,
	note: String,
}

pub struct Board {
	file: Utf8PathBuf,
	saved: Saved,
	repos: Vec<Known>,
	issues: HashMap<String, Issue>,
	/// When an issue was last changed from here. A read that began before may
	/// not know of it.
	touched: HashMap<String, Instant>,
	read_at: Option<Instant>,
	seen: HashMap<String, Seen>,
	/// Chats that are gone, by session, and how often in a row that was seen.
	lost: HashMap<String, (Gone, u8)>,
	/// Things in the workspace that need the owner, without finished issues.
	needs: usize,
	has_plan_limit: bool,
}

/// How a chat went away without the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
	/// Put away by hand. It can be brought back.
	Archived,
	Deleted,
}

/// What the board wants done. The caller does it and says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
	Move { key: String, column: IssueColumn },
	Archive { key: String },
}

/// A repository that was read, from when, and what came of it.
pub type Read = (Project, Option<DateTime<Utc>>, Result<Reading, String>);

/// Whether Rook starts an issue now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
	Issue(String),
	/// There is work and room, but this holds it up.
	Rests(String),
	Nothing,
}

impl Board {
	pub fn open(workspaces_dir: &Utf8Path, workspace: &str) -> Self {
		let file = workspaces_dir.join(workspace).join(FILE);
		let saved = load(&file);
		Self {
			file,
			saved,
			repos: Vec::new(),
			issues: HashMap::new(),
			touched: HashMap::new(),
			read_at: None,
			seen: HashMap::new(),
			lost: HashMap::new(),
			needs: 0,
			has_plan_limit: false,
		}
	}

	fn save(&self) {
		if let Err(err) = store(&self.file, &self.saved) {
			tracing::warn!(error = %err, "could not save the Issues board");
		}
	}

	// --- Reading ---

	pub fn is_older_than(&self, age: Duration) -> bool {
		self.read_at.is_none_or(|at| at.elapsed() >= age)
	}

	/// What to read now: each repository, and from when.
	///
	/// The owner can ask for everything, also from a repository that rests.
	pub fn to_read(&self, projects: Vec<Project>, is_asked: bool) -> Vec<(Project, Option<DateTime<Utc>>)> {
		projects
			.into_iter()
			.filter_map(|project| {
				let known = self.repos.iter().find(|known| known.shown.id == project.shown.id);
				let rests = known.is_some_and(|known| known.not_before.is_some_and(|at| at > Instant::now()));
				if rests && !is_asked {
					return None;
				}
				let is_due = known
					.and_then(|known| known.read_whole_at)
					.is_none_or(|at| at.elapsed() >= WHOLE_EVERY);
				let mark = known.and_then(|known| known.mark).filter(|_| !is_asked && !is_due);
				Some((project, mark))
			})
			.collect()
	}

	/// Takes in what was read, in a read that began at `began`. `ids` are the
	/// workspace's repositories, in order, whether read now or not.
	pub fn take(&mut self, shown: Vec<IssueRepo>, read: Vec<Read>, began: Instant) {
		for one in read {
			self.take_one(one, began);
		}
		let mut known: HashMap<String, Known> = self
			.repos
			.drain(..)
			.map(|known| (known.shown.id.clone(), known))
			.collect();
		self.repos = shown
			.into_iter()
			.map(|shown| match known.remove(&shown.id) {
				Some(known) => known,
				None => Known::new(shown),
			})
			.collect();
		let ids: HashSet<&String> = self.repos.iter().map(|known| &known.shown.id).collect();
		self.issues.retain(|_, issue| ids.contains(&issue.row.repo));
		self.read_at = Some(Instant::now());
	}

	fn take_one(&mut self, (project, since, result): Read, began: Instant) {
		let id = &project.shown.id;
		let at = match self.repos.iter().position(|known| known.shown.id == *id) {
			Some(at) => at,
			None => {
				self.repos.push(Known::new(project.shown.clone()));
				self.repos.len() - 1
			}
		};
		let reading = match result {
			Ok(reading) => reading,
			Err(reason) => {
				let known = &mut self.repos[at];
				known.shown.error = Some(reason);
				known.not_before = Some(Instant::now() + RETRY_AFTER);
				return;
			}
		};
		let known = &mut self.repos[at];
		known.shown = project.shown.clone();
		known.mark = Some(reading.mark);
		if since.is_none() {
			known.read_whole_at = Some(began);
		}
		known.not_before = project.is_counted().then(|| Instant::now() + COUNTED_EVERY);

		let touched = |key: &String| self.touched.get(key).is_some_and(|at| *at >= began);
		if since.is_none() {
			let read: HashSet<String> = reading.issues.iter().map(|issue| issue.row.key()).collect();
			self
				.issues
				.retain(|key, issue| issue.row.repo != *id || read.contains(key) || touched(key));
		}
		for issue in reading.issues {
			let key = issue.row.key();
			if !touched(&key) {
				self.issues.insert(key, issue);
			}
		}
	}

	/// An issue as the server has it after a change from here.
	pub fn keep(&mut self, issue: Issue) {
		let key = issue.row.key();
		self.touched.insert(key.clone(), Instant::now());
		self.issues.insert(key, issue);
	}

	pub fn issue(&self, key: &str) -> Option<&Issue> {
		self.issues.get(key)
	}

	// --- Showing ---

	pub fn list(&self) -> IssueList {
		let mut issues: Vec<IssueRow> = self.issues.iter().map(|(key, issue)| self.row(key, issue)).collect();
		let ranks = self.ranks();
		issues.sort_by(|first, second| {
			let rank = |row: &IssueRow| match row.column {
				IssueColumn::Todo => ranks.get(row.key().as_str()).copied().unwrap_or(usize::MAX),
				_ => 0,
			};
			rank(first)
				.cmp(&rank(second))
				.then_with(|| second.updated_at.cmp(&first.updated_at))
				.then_with(|| first.key().cmp(&second.key()))
		});
		IssueList {
			repos: self.repos.iter().map(|known| known.shown.clone()).collect(),
			issues,
			starts: IssueStarts {
				is_on: self.saved.is_on,
				limit: self.saved.limit,
				rests: match self.next_start() {
					Start::Rests(why) => Some(why),
					_ => None,
				},
			},
		}
	}

	fn row(&self, key: &str, issue: &Issue) -> IssueRow {
		let chat = self.saved.chats.get(key).map(|chat| {
			let seen = self.seen.get(&chat.session);
			IssueChat {
				session: chat.session.clone(),
				folder_path: chat.folder.clone(),
				title: chat.title.clone(),
				state: seen.map(|seen| seen.state).unwrap_or_default(),
				note: seen.map(|seen| seen.note.clone()).unwrap_or_default(),
			}
		});
		IssueRow {
			chat,
			waits_for: self.waits_for(issue),
			..issue.row.clone()
		}
	}

	/// The open issues that this one depends on. One we do not see was closed
	/// long ago, or is in a repository that is not on the board.
	fn waits_for(&self, issue: &Issue) -> Vec<String> {
		issue
			.depends_on
			.iter()
			.filter_map(|key| self.issues.get(key))
			.filter(|other| other.row.column != IssueColumn::Done && other.row.key() != issue.row.key())
			.map(|other| {
				let name = match self.repos.iter().find(|known| known.shown.id == other.row.repo) {
					Some(known) if other.row.repo != issue.row.repo => known.shown.name.as_str(),
					_ => "",
				};
				format!("{name}#{}", other.row.number)
			})
			.collect()
	}

	// --- The order of Todo ---

	fn ranks(&self) -> HashMap<&str, usize> {
		let places = self.saved.order.iter().enumerate();
		places.map(|(index, key)| (key.as_str(), index)).collect()
	}

	/// Puts a card of Todo in its place. The others keep theirs, also those
	/// that are not shown now.
	pub fn place(&mut self, key: &str, spot: &IssueSpot) {
		let anchor = match spot {
			IssueSpot::Before { key } | IssueSpot::After { key } => Some(key.as_str()),
			_ => None,
		};
		if anchor == Some(key) {
			return;
		}
		// Cards that came into Todo elsewhere have no place yet.
		let ranks = self.ranks();
		let unplaced: Vec<String> = self
			.list()
			.issues
			.iter()
			.filter(|row| row.column == IssueColumn::Todo)
			.map(IssueRow::key)
			.filter(|key| !ranks.contains_key(key.as_str()))
			.collect();
		let order = &mut self.saved.order;
		order.extend(unplaced);
		order.retain(|known| known != key);
		let found = anchor.and_then(|anchor| order.iter().position(|known| known == anchor));
		let at = match (spot, found) {
			(IssueSpot::First, _) => 0,
			(IssueSpot::Before { .. }, Some(at)) => at,
			(IssueSpot::After { .. }, Some(at)) => at + 1,
			_ => order.len(),
		};
		order.insert(at, key.to_owned());
		self.save();
	}

	fn forget_place(&mut self, key: &str) {
		self.saved.order.retain(|known| known != key);
	}

	/// The owner, or Canopy for them, moved the card.
	pub fn moved_by_owner(&mut self, issue: Issue, spot: &IssueSpot) {
		let (key, column) = (issue.row.key(), issue.row.column);
		self.keep(issue);
		if let Some(chat) = self.saved.chats.get_mut(&key) {
			// Taken back: what its chat does next must not take it away again.
			chat.follows = !matches!(column, IssueColumn::Backlog | IssueColumn::Todo);
			chat.column = Some(column);
		}
		if column == IssueColumn::Todo {
			self.place(&key, spot);
		} else {
			self.forget_place(&key);
		}
		self.save();
	}

	// --- Chats ---

	pub fn chat(&self, key: &str) -> Option<&Chat> {
		self.saved.chats.get(key)
	}

	/// Notes the owner's yes to the plan of an issue's chat. True when it is new.
	pub fn give_yes(&mut self, key: &str) -> bool {
		let Some(chat) = self.saved.chats.get_mut(key).filter(|chat| !chat.has_yes) else {
			return false;
		};
		chat.has_yes = true;
		self.save();
		true
	}

	/// Whether `session` works on an issue that the owner pressed Start on.
	pub fn has_yes(&self, session: &str) -> bool {
		self
			.saved
			.chats
			.values()
			.any(|chat| chat.session == session && chat.has_yes)
	}

	pub fn has_chats(&self) -> bool {
		self.saved.chats.values().any(|chat| !chat.is_archived)
	}

	/// A chat is about to work on the issue. Saved before it gets its task, so
	/// that the issue is never started twice. One that never got it has no file,
	/// and is found to be lost.
	pub fn begin(&mut self, key: &str, session: &str, folder: &str, title: &str, is_automatic: bool) {
		let chat = Chat {
			session: session.to_owned(),
			folder: folder.to_owned(),
			title: title.to_owned(),
			follows: true,
			is_automatic,
			has_yes: !is_automatic,
			..Chat::default()
		};
		self.saved.chats.insert(key.to_owned(), chat);
		self.save();
	}

	/// The chat has its task, or goes on with it.
	pub fn began(&mut self, key: &str, is_automatic: bool) {
		if let Some(chat) = self.saved.chats.get_mut(key) {
			(chat.follows, chat.is_archived, chat.is_automatic) = (true, false, is_automatic);
			(chat.has_failed, chat.has_ended, chat.column) = (false, false, Some(IssueColumn::Working));
			self.seen.remove(&chat.session);
		}
		self.saved.trouble.clear();
		if !is_automatic {
			self.saved.failures = 0;
		}
		self.forget_place(key);
		self.save();
	}

	/// The owner took the card out of Todo while its chat was being made. It
	/// stays where they put it.
	pub fn was_taken_back(&self, key: &str) -> bool {
		!matches!(self.column_of_card(key), Some(IssueColumn::Todo) | None)
	}

	pub fn leave_card(&mut self, key: &str) {
		if let Some(chat) = self.saved.chats.get_mut(key) {
			chat.follows = false;
		}
		self.save();
	}

	/// The chat has its task, but the server refused to move the card. The next
	/// look at the chat tries again.
	pub fn is_not_moved(&mut self, key: &str) {
		if let Some(chat) = self.saved.chats.get_mut(key) {
			chat.column = None;
		}
		self.save();
	}

	pub fn forget_chat(&mut self, key: &str) {
		self.saved.chats.remove(key);
		self.save();
	}

	/// Chats of the board that are not put away, by the key of their issue.
	pub fn open_chats(&self) -> Vec<(String, Chat)> {
		let chats = self.saved.chats.iter().filter(|(_, chat)| !chat.is_archived);
		chats.map(|(key, chat)| (key.clone(), chat.clone())).collect()
	}

	/// The sessions of chats that are gone.
	pub fn set_lost(&mut self, lost: HashMap<String, Gone>) {
		let before = std::mem::take(&mut self.lost);
		let times = |session: &String| before.get(session).map_or(0, |(_, times)| *times);
		self.lost = lost
			.into_iter()
			.map(|(session, gone)| {
				let times = times(&session).saturating_add(1);
				(session, (gone, times))
			})
			.collect();
	}

	/// How the chat went away, once that was seen often enough.
	fn gone(&self, chat: &Chat) -> Option<Gone> {
		let (gone, times) = self.lost.get(&chat.session)?;
		(*times >= SIGHTINGS).then_some(*gone)
	}

	/// The issue is free of a chat that is gone. False when it is not gone.
	fn let_go(&mut self, key: &str) -> bool {
		let Some(chat) = self.saved.chats.get_mut(key) else {
			return false;
		};
		match self.lost.get(&chat.session) {
			Some((Gone::Archived, times)) if *times >= SIGHTINGS => {
				// Brought back, it moves its card anew.
				(chat.is_archived, chat.column) = (true, None);
			}
			Some((Gone::Deleted, times)) if *times >= SIGHTINGS => {
				self.saved.chats.remove(key);
			}
			_ => return false,
		}
		true
	}

	fn column_of_card(&self, key: &str) -> Option<IssueColumn> {
		self.issues.get(key).map(|issue| issue.row.column)
	}

	/// Whether a step is still wanted. The owner can have moved the card since.
	pub fn wants(&self, step: &Step) -> bool {
		match step {
			Step::Move { key, column } => {
				let Some(chat) = self.saved.chats.get(key) else {
					return false;
				};
				match self.gone(chat) {
					Some(_) => self.column_of_card(key) == Some(IssueColumn::Working),
					None => chat.follows && chat.column != Some(*column),
				}
			}
			Step::Archive { .. } => true,
		}
	}

	/// What every chat of the workspace is doing now.
	pub fn see(&mut self, facts: &[RookFacts]) {
		self.needs = facts.iter().filter(|facts| needs_owner(facts.state)).count();
		self.has_plan_limit = facts
			.iter()
			.any(|facts| facts.waiting_for.iter().any(|what| what.contains("plan limit")));
		let is_ours: HashSet<&String> = self.saved.chats.values().map(|chat| &chat.session).collect();
		let mut seen = HashMap::new();
		for facts in facts.iter().filter(|facts| is_ours.contains(&facts.id)) {
			let before = self
				.seen
				.get(&facts.id)
				.filter(|seen| seen.state == facts.state)
				.map_or(0, |seen| seen.times);
			let now = Seen {
				state: facts.state,
				times: before.saturating_add(1),
				note: note_of(facts),
			};
			seen.insert(facts.id.clone(), now);
		}
		self.seen = seen;
		self.take_up_again();
	}

	/// A chat that was archived and that the owner brought back by hand works on
	/// its issue again. Not when that is closed: they only want to look at it.
	fn take_up_again(&mut self) {
		let mut is_changed = false;
		for (key, chat) in &mut self.saved.chats {
			let is_open = self
				.issues
				.get(key)
				.is_some_and(|issue| issue.row.column != IssueColumn::Done);
			if chat.is_archived && is_open && self.seen.contains_key(&chat.session) {
				chat.is_archived = false;
				is_changed = true;
			}
		}
		if is_changed {
			self.save();
		}
	}

	/// What the chats' states ask for.
	pub fn steps(&mut self) -> Vec<Step> {
		self.count_failures();
		let mut steps = Vec::new();
		for (key, chat) in &self.saved.chats {
			let Some(issue) = self.issues.get(key) else {
				continue;
			};
			if !chat.is_archived && self.gone(chat).is_some() {
				// Nothing works on it any more, which the owner should see.
				if issue.row.column == IssueColumn::Working {
					let key = key.clone();
					let column = IssueColumn::NeedsYou;
					steps.push(Step::Move { key, column });
				}
				continue;
			}
			let seen = self.seen.get(&chat.session);
			if issue.row.column == IssueColumn::Done {
				let is_at_work = seen.is_some_and(|seen| seen.state == RookState::Working);
				if !chat.is_archived && !is_at_work {
					steps.push(Step::Archive { key: key.clone() });
				}
				continue;
			}
			let wanted = seen
				.filter(|seen| seen.times >= SIGHTINGS)
				.and_then(|seen| column_of(seen.state));
			if let Some(column) = wanted {
				if chat.follows && chat.column != Some(column) {
					let key = key.clone();
					steps.push(Step::Move { key, column });
				}
			}
		}
		// One whose card still has to move is let go after that.
		let moving: HashSet<&String> = steps
			.iter()
			.map(|step| match step {
				Step::Move { key, .. } | Step::Archive { key } => key,
			})
			.collect();
		let resting: Vec<String> = self
			.saved
			.chats
			.keys()
			.filter(|key| !moving.contains(key))
			.cloned()
			.collect();
		let freed = resting.iter().filter(|key| self.let_go(key)).count();
		if freed > 0 {
			self.save();
		}
		steps
	}

	/// Failures in a row stop new work: something is wrong that more chats would
	/// run into as well.
	fn count_failures(&mut self) {
		let mut is_changed = false;
		for chat in self.saved.chats.values_mut() {
			let Some(seen) = self.seen.get(&chat.session).filter(|seen| seen.times >= SIGHTINGS) else {
				continue;
			};
			match seen.state {
				RookState::Stalled if chat.is_automatic && !chat.has_failed => {
					chat.has_failed = true;
					self.saved.failures = self.saved.failures.saturating_add(1);
					is_changed = true;
				}
				RookState::Done if !chat.has_ended => {
					chat.has_ended = true;
					self.saved.failures = 0;
					is_changed = true;
				}
				// It goes on, so that it can end well once more.
				RookState::Working if chat.has_ended => {
					chat.has_ended = false;
					is_changed = true;
				}
				_ => {}
			}
		}
		if is_changed {
			self.save();
		}
	}

	/// A step was done.
	pub fn did(&mut self, step: &Step) {
		match step {
			Step::Move { key, column } => {
				if !self.let_go(key) {
					if let Some(chat) = self.saved.chats.get_mut(key) {
						chat.column = Some(*column);
					}
				}
				self.forget_place(key);
			}
			Step::Archive { key } => {
				if let Some(chat) = self.saved.chats.get_mut(key) {
					chat.is_archived = true;
				}
			}
		}
		self.save();
	}

	/// Drops the chats of issues that left the board, once all was read.
	pub fn drop_old_chats(&mut self) {
		let is_read = |repo: &str| {
			self
				.repos
				.iter()
				.any(|known| known.shown.error.is_none() && known.mark.is_some() && repo == known.shown.id)
		};
		let gone: Vec<String> = self
			.saved
			.chats
			.keys()
			.filter(|key| !self.issues.contains_key(*key))
			.filter(|key| key.rsplit_once('#').is_some_and(|(repo, _)| is_read(repo)))
			.cloned()
			.collect();
		for key in &gone {
			self.saved.chats.remove(key);
		}
		if !gone.is_empty() {
			self.save();
		}
	}

	// --- Starting by itself ---

	pub fn is_on(&self) -> bool {
		self.saved.is_on
	}

	pub fn set_starts(&mut self, is_on: bool, limit: u8) {
		self.saved.is_on = is_on;
		self.saved.limit = limit.clamp(*LIMITS.start(), *LIMITS.end());
		self.saved.failures = 0;
		self.saved.trouble.clear();
		self.save();
	}

	/// An automatic start that could not be made counts as a failure, or Rook
	/// would try the same one every few seconds.
	pub fn could_not_start(&mut self, why: &str) {
		self.saved.failures = self.saved.failures.saturating_add(1);
		self.saved.trouble = why.to_owned();
		self.save();
	}

	/// The next issue of Todo, when there is room and nothing holds it up.
	pub fn next_start(&self) -> Start {
		if !self.saved.is_on {
			return Start::Nothing;
		}
		let rows = self.list_rows_of_todo();
		let Some(next) = rows
			.iter()
			.find(|row| row.waits_for.is_empty() && !self.has_live_chat(row))
		else {
			return Start::Nothing;
		};
		let (held, finished) = self.places();
		if held >= usize::from(self.saved.limit) {
			return Start::Nothing;
		}
		let waiting = self.needs + finished;
		if waiting >= MOST_WAITING {
			return Start::Rests(format!("{waiting} things need you first."));
		}
		if self.has_plan_limit {
			return Start::Rests("A plan limit was reached. It goes on after the reset.".into());
		}
		if self.saved.failures >= MOST_FAILURES {
			let why = match self.saved.trouble.as_str() {
				"" => "The last chats it started failed.".to_owned(),
				trouble => format!("It could not start the next one: {trouble}"),
			};
			return Start::Rests(format!("{why} Switch it off and on to try again."));
		}
		Start::Issue(next.key())
	}

	fn list_rows_of_todo(&self) -> Vec<IssueRow> {
		let ranks = self.ranks();
		let mut rows: Vec<IssueRow> = self
			.issues
			.iter()
			.filter(|(_, issue)| issue.row.column == IssueColumn::Todo)
			.map(|(key, issue)| self.row(key, issue))
			.collect();
		rows.sort_by_key(|row| {
			let key = row.key();
			(
				ranks.get(key.as_str()).copied().unwrap_or(usize::MAX),
				std::cmp::Reverse(row.updated_at.clone()),
				key,
			)
		});
		rows
	}

	fn has_live_chat(&self, row: &IssueRow) -> bool {
		self
			.saved
			.chats
			.get(&row.key())
			.is_some_and(|chat| !chat.is_archived && (chat.follows || self.is_at_work(chat)))
	}

	fn is_at_work(&self, chat: &Chat) -> bool {
		let seen = self.seen.get(&chat.session);
		seen.is_some_and(|seen| matches!(seen.state, RookState::Working | RookState::WaitingForJob))
	}

	/// Issues that take a place, and those that are finished but not merged.
	///
	/// A chat holds its place while it waits for an answer too. Otherwise every
	/// chat could start, write a plan and make room for the next, until all of
	/// Todo waits for the owner.
	fn places(&self) -> (usize, usize) {
		let (mut held, mut finished) = (0, 0);
		for (key, issue) in &self.issues {
			let chat = self.saved.chats.get(key).filter(|chat| !chat.is_archived);
			// One at work takes a place wherever its card is.
			if chat.is_some_and(|chat| self.is_at_work(chat)) {
				held += 1;
				continue;
			}
			let chat = chat.filter(|chat| chat.follows);
			let state = chat
				.and_then(|chat| self.seen.get(&chat.session))
				.map(|seen| seen.state);
			match (issue.row.column, chat.is_some()) {
				(IssueColumn::Done, _) => {}
				(_, true) if state == Some(RookState::Done) => finished += 1,
				// Without a chat here, another PC may be at work on it.
				(_, true) | (IssueColumn::Working, false) => held += 1,
				_ => {}
			}
		}
		(held, finished)
	}
}

/// The states that wait for the owner. The queue of ADR 0194 has the same rule.
fn needs_owner(state: RookState) -> bool {
	matches!(state, RookState::WaitingForOwner | RookState::Stalled)
}

/// Where a chat's state puts its card. A paused chat leaves it where it is.
fn column_of(state: RookState) -> Option<IssueColumn> {
	match state {
		RookState::Working | RookState::WaitingForJob => Some(IssueColumn::Working),
		// The owner merges what is finished.
		RookState::WaitingForOwner | RookState::Stalled | RookState::Done => Some(IssueColumn::NeedsYou),
		RookState::Idle => None,
	}
}

fn note_of(facts: &RookFacts) -> String {
	let goal_note = facts.goal.as_ref().map(|goal| goal.note.as_str()).unwrap_or_default();
	let or = |note: &str, otherwise: &str| match note.trim() {
		"" => otherwise.to_owned(),
		note => note.to_owned(),
	};
	match facts.state {
		RookState::Working => or(&facts.change, "At work"),
		RookState::WaitingForJob => format!("Waits for {}", facts.waiting_for.join(", ")),
		RookState::WaitingForOwner => or(goal_note, "Asks you something"),
		RookState::Stalled => format!("Stopped. {}", or(goal_note, "Its last turn failed.")),
		RookState::Done => match &facts.pull_request {
			Some(link) => format!("Ready to merge: {link}"),
			None => or(goal_note, "Says it is finished"),
		},
		RookState::Idle => "Paused".to_owned(),
	}
}

/// A file that can't be read is set aside rather than written over.
fn load(file: &Utf8Path) -> Saved {
	let text = match std::fs::read_to_string(file) {
		Ok(text) => text,
		Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Saved::default(),
		Err(err) => {
			tracing::warn!(error = %err, "could not read the Issues board");
			return Saved::default();
		}
	};
	serde_json::from_str(&text).unwrap_or_else(|err| {
		tracing::warn!(error = %err, "the saved Issues board can't be read; it is kept as issues.json.bad");
		let _ = std::fs::rename(file, file.with_extension("json.bad"));
		Saved::default()
	})
}

/// Written beside and renamed, so that a crash never leaves half a file.
fn store(file: &Utf8Path, saved: &Saved) -> std::io::Result<()> {
	use std::io::Write;
	let folder = file.parent().unwrap_or(Utf8Path::new("."));
	std::fs::create_dir_all(folder)?;
	let mut beside = tempfile::NamedTempFile::new_in(folder)?;
	beside.write_all(serde_json::to_string_pretty(saved)?.as_bytes())?;
	beside.as_file().sync_all()?;
	beside.persist(file)?;
	Ok(())
}

#[cfg(test)]
#[path = "board/tests.rs"]
mod tests;
