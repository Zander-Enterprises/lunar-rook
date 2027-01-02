//! Says what each chat is doing now, for the Sessions page
//! ([ADR 0187](../../../../specs/decisions/0187-sessions-page.md)).

use std::sync::atomic::Ordering;
use std::sync::LazyLock;

use moon_protocol::assistant::{CanopyKind, RookFacts, RookGoal, RookNeed, RookNeedKind, RookState};

use super::*;
use crate::goal::{Goal, GoalStatus};
use crate::overseer::{GOAL_CHARS, ITEM_CHARS};
use crate::progress::{progress, Progress};
use crate::sessions::SessionSummary;

/// Older chats that aren't open are not read: a folder can hold hundreds.
const RECENT_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// Between two turns of a goal nothing runs for a moment.
const BETWEEN_TURNS_MS: i64 = 60 * 1000;
const WHY_CHARS: usize = 600;

// What was read from each chat's file, until the file changes.
type Read = HashMap<Utf8PathBuf, (i64, Arc<Progress>)>;
static READ: LazyLock<std::sync::Mutex<Read>> = LazyLock::new(Default::default);

#[derive(Default)]
struct Signals {
	has_card: bool,
	is_running: bool,
	/// Something will bring the chat back by itself.
	is_waiting: bool,
	goal: Option<GoalStatus>,
	has_failed: bool,
	/// The last turn has no end, and the user did not stop it.
	is_cut_off: bool,
	/// The chat's file was written a moment ago.
	is_fresh: bool,
	/// The owner set the chat aside, and it was not written to since.
	is_set_aside: bool,
}

// The first that holds says it.
fn state_of(signals: &Signals) -> RookState {
	if signals.has_card {
		return RookState::WaitingForOwner;
	}
	if signals.is_running {
		return RookState::Working;
	}
	if signals.goal == Some(GoalStatus::Blocked) {
		return RookState::WaitingForOwner;
	}
	if signals.is_waiting {
		return RookState::WaitingForJob;
	}
	if signals.has_failed || signals.goal == Some(GoalStatus::Stuck) {
		return RookState::Stalled;
	}
	match signals.goal {
		Some(GoalStatus::Paused) => return RookState::Idle,
		Some(GoalStatus::Done) => return RookState::Done,
		_ => {}
	}
	if signals.is_cut_off {
		return RookState::Stalled;
	}
	// A goal that is worked on, with nothing at work on it.
	match signals.goal {
		Some(GoalStatus::Active) if signals.is_fresh => RookState::Working,
		Some(GoalStatus::Active) => RookState::Stalled,
		_ => RookState::Idle,
	}
}

/// What is known of why a chat stands still.
#[derive(Default)]
struct Halt<'a> {
	/// The oldest open card: what it asks about, and since when.
	card: Option<(CanopyKind, i64)>,
	goal: Option<&'a Goal>,
	goal_since_ms: Option<i64>,
	stalled_since_ms: Option<i64>,
	failure: Option<&'a str>,
	written_at_ms: i64,
}

// The one rule for what needs the owner (ADR 0194). `state` is `state_of`'s.
fn need_of(state: RookState, signals: &Signals, halt: &Halt) -> Option<RookNeed> {
	match state {
		RookState::WaitingForOwner if signals.has_card => Some(card_need(halt)),
		// Without a card, only a blocked goal waits for the owner.
		RookState::WaitingForOwner => Some(RookNeed {
			kind: RookNeedKind::Blocked,
			since_ms: halt.goal_since_ms.unwrap_or(halt.written_at_ms),
			why: halt
				.goal
				.map(|goal| crate::overseer::cut(&goal.note, WHY_CHARS))
				.unwrap_or_default(),
		}),
		// Only a stall can be set aside. A card or a blocked goal always shows.
		RookState::Stalled if signals.is_set_aside => None,
		RookState::Stalled => Some(RookNeed {
			kind: RookNeedKind::Stalled,
			since_ms: halt.stalled_since_ms.unwrap_or(halt.written_at_ms),
			why: crate::overseer::cut(why_stalled(signals, halt), WHY_CHARS),
		}),
		_ => None,
	}
}

fn oldest(cards: &[OpenCard]) -> Option<(CanopyKind, i64)> {
	let card = cards.iter().min_by_key(|card| card.started_at_ms)?;
	Some((card.kind, card.started_at_ms))
}

// The card's own text stays out.
fn card_need(halt: &Halt) -> RookNeed {
	let (kind, since_ms) = match halt.card {
		Some((CanopyKind::Question, since_ms)) => (RookNeedKind::Question, since_ms),
		Some((_, since_ms)) => (RookNeedKind::Permission, since_ms),
		// A parked prompt with no card on record.
		None => (RookNeedKind::Question, halt.written_at_ms),
	};
	RookNeed {
		kind,
		since_ms,
		why: String::new(),
	}
}

fn why_stalled<'a>(signals: &Signals, halt: &Halt<'a>) -> &'a str {
	if let Some(goal) = halt.goal.filter(|goal| goal.status == GoalStatus::Stuck) {
		return &goal.note;
	}
	if signals.has_failed {
		return halt.failure.unwrap_or("The last turn failed.");
	}
	if signals.is_cut_off {
		return "The last turn was cut off.";
	}
	"A goal is active, but nothing is at work on it."
}

fn goal_of(goal: Goal) -> RookGoal {
	let status = match goal.status {
		GoalStatus::Active => "active",
		GoalStatus::Paused => "paused",
		GoalStatus::Blocked => "blocked",
		GoalStatus::Stuck => "stuck",
		GoalStatus::Done => "done",
	};
	RookGoal {
		text: crate::overseer::cut(&goal.text, GOAL_CHARS),
		status: status.to_owned(),
		note: crate::overseer::cut(&goal.note, GOAL_CHARS),
	}
}

async fn read(dir: &Utf8Path, chat: &SessionSummary) -> Arc<Progress> {
	let key = dir.join(&chat.id);
	let known = READ.lock().unwrap_or_else(|err| err.into_inner()).get(&key).cloned();
	if let Some((written_at, progress)) = known {
		if written_at == chat.updated_at_ms {
			return progress;
		}
	}
	let found = match sessions::load(dir, &chat.id).await {
		Ok(loaded) => Arc::new(progress(&loaded.records, &loaded.record_timestamps)),
		Err(err) => {
			tracing::warn!(error = %err, "could not read a chat for the session list");
			Arc::default()
		}
	};
	READ
		.lock()
		.unwrap_or_else(|err| err.into_inner())
		.insert(key, (chat.updated_at_ms, found.clone()));
	found
}

/// A recent or open chat: what its file says it did, and what it does now.
pub(super) struct RecentChat {
	pub summary: SessionSummary,
	pub past: Arc<Progress>,
	pub facts: RookFacts,
}

impl CoderHandle {
	/// What each recent or open chat of a folder is doing.
	pub async fn session_facts_in(&self, folder: Option<&str>) -> Result<Vec<RookFacts>, CoderError> {
		self.facts_in(folder, &HashSet::new()).await
	}

	/// The same, and of the chats `also` however old they are.
	pub(super) async fn facts_in(
		&self,
		folder: Option<&str>,
		also: &HashSet<String>,
	) -> Result<Vec<RookFacts>, CoderError> {
		let chats = self.recent_chats(folder, also).await?;
		Ok(chats.into_iter().map(|chat| chat.facts).collect())
	}

	/// The recent and open chats, and the chats `also`, with what their files say.
	pub(super) async fn recent_chats(
		&self,
		folder: Option<&str>,
		also: &HashSet<String>,
	) -> Result<Vec<RecentChat>, CoderError> {
		let dir = self.sessions_dir_of(folder).await?;
		let now = sessions::current_time_ms();
		let mut found = Vec::new();
		for chat in self.list_sessions_in(folder).await? {
			let mounted = self.state.runtime_for_session(&chat.id).await.map(|(rt, _)| rt);
			let is_old = now - chat.updated_at_ms > RECENT_MS && !also.contains(&chat.id);
			if chat.archived || (mounted.is_none() && is_old) {
				continue;
			}
			let past = read(&dir, &chat).await;
			let facts = self.facts_of(&chat, mounted, &past, now).await;
			found.push(RecentChat {
				summary: chat,
				past,
				facts,
			});
		}
		Ok(found)
	}

	async fn facts_of(
		&self,
		chat: &SessionSummary,
		mounted: Option<Arc<SessionRuntime>>,
		past: &Progress,
		now: i64,
	) -> RookFacts {
		let mut signals = Signals {
			has_failed: chat.last_error,
			is_cut_off: chat.interrupted,
			is_fresh: now - chat.updated_at_ms < BETWEEN_TURNS_MS,
			is_set_aside: chat.set_aside,
			..Signals::default()
		};
		let mut goal = past.goal.clone();
		let mut waiting_for = Vec::new();
		let mut card = None;
		if let Some(rt) = mounted {
			signals.is_running = rt.turn.lock().await.cancel.is_some();
			signals.has_card = rt.prompts.has_pending().await;
			signals.is_cut_off &= !rt.was_stopped.load(Ordering::Relaxed);
			goal = goals::of(&rt);
			card = rt.open_cards.lock().ok().and_then(|cards| oldest(&cards));
			if !signals.is_running && !signals.has_card {
				waiting_for = goals::waited_for(&self.state, &rt, &chat.id).await.names;
			}
		}
		if goal.as_ref().is_some_and(|goal| goal.resume_at_ms.is_some()) {
			waiting_for.push("its plan limit to reset".to_owned());
		}
		signals.is_waiting = !waiting_for.is_empty();
		signals.goal = goal.as_ref().map(|goal| goal.status);
		let state = state_of(&signals);
		let stalled_since_ms = (state == RookState::Stalled).then(|| past.stalled_since_ms.unwrap_or(chat.updated_at_ms));
		let halt = Halt {
			card,
			goal: goal.as_ref(),
			goal_since_ms: past.goal_since_ms,
			stalled_since_ms,
			failure: past.failure.as_deref(),
			written_at_ms: chat.updated_at_ms,
		};
		let need = need_of(state, &signals, &halt);
		RookFacts {
			id: chat.id.clone(),
			state,
			need,
			set_aside: state == RookState::Stalled && signals.is_set_aside,
			goal: goal.map(goal_of),
			waiting_for: waiting_for
				.iter()
				.map(|job| crate::overseer::cut(job, ITEM_CHARS))
				.collect(),
			changed_at_ms: past.changed_at_ms,
			change: past.change.clone(),
			commits: past.commits.clone(),
			pull_request: past.pull_request.clone(),
			worked_ms: past.worked_ms,
			stalled_ms: past.stalled_ms,
			stalled_since_ms,
			events: past.events.clone(),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn state(change: impl FnOnce(&mut Signals)) -> RookState {
		let mut signals = Signals::default();
		change(&mut signals);
		state_of(&signals)
	}

	#[test]
	fn a_card_comes_before_the_turn_that_waits_on_it() {
		assert_eq!(
			state(|s| (s.has_card, s.is_running) = (true, true)),
			RookState::WaitingForOwner
		);
		assert_eq!(state(|s| s.is_running = true), RookState::Working);
		assert_eq!(
			state(|s| s.goal = Some(GoalStatus::Blocked)),
			RookState::WaitingForOwner
		);
		assert_eq!(state(|s| s.is_waiting = true), RookState::WaitingForJob);
		// A turn that a plan limit ended goes on by itself.
		let limited = state(|s| (s.has_failed, s.is_waiting) = (true, true));
		assert_eq!(limited, RookState::WaitingForJob);
	}

	#[test]
	fn a_chat_stalls_when_it_failed_is_stuck_or_was_cut_off() {
		assert_eq!(state(|s| s.has_failed = true), RookState::Stalled);
		assert_eq!(state(|s| s.goal = Some(GoalStatus::Stuck)), RookState::Stalled);
		assert_eq!(state(|s| s.is_cut_off = true), RookState::Stalled);
		assert_eq!(state(|s| s.goal = Some(GoalStatus::Active)), RookState::Stalled);
		let between = state(|s| (s.goal, s.is_fresh) = (Some(GoalStatus::Active), true));
		assert_eq!(between, RookState::Working);
	}

	fn need(change: impl FnOnce(&mut Signals), halt: Halt) -> Option<RookNeed> {
		let mut signals = Signals::default();
		change(&mut signals);
		need_of(state_of(&signals), &signals, &halt)
	}

	fn needed(kind: RookNeedKind, since_ms: i64, why: &str) -> Option<RookNeed> {
		Some(RookNeed {
			kind,
			since_ms,
			why: why.to_owned(),
		})
	}

	fn rested(status: GoalStatus, note: &str) -> Goal {
		let mut goal = Goal::new("ship");
		goal.rest(status, note);
		goal
	}

	#[test]
	fn a_card_is_a_question_or_a_permission_and_gives_no_text() {
		let card = |card| {
			let halt = Halt {
				card,
				written_at_ms: 9,
				..Halt::default()
			};
			need(|s| s.has_card = true, halt)
		};
		let question = card(Some((CanopyKind::Question, 3)));
		assert_eq!(question, needed(RookNeedKind::Question, 3, ""));
		for kind in [
			CanopyKind::Command,
			CanopyKind::Write,
			CanopyKind::AgentFile,
			CanopyKind::Cloud,
			CanopyKind::Folder,
			CanopyKind::Look,
			CanopyKind::ClaudePermission,
		] {
			assert_eq!(card(Some((kind, 4))), needed(RookNeedKind::Permission, 4, ""));
		}
		assert_eq!(card(None), needed(RookNeedKind::Question, 9, ""));
	}

	#[test]
	fn the_oldest_of_several_cards_counts() {
		let card = |kind, started_at_ms: i64| OpenCard {
			kind,
			in_transcript: false,
			id: started_at_ms.to_string(),
			args: serde_json::Value::Null,
			started_at_ms,
		};
		let cards = [card(CanopyKind::Question, 7), card(CanopyKind::Write, 3)];
		assert_eq!(oldest(&cards), Some((CanopyKind::Write, 3)));
		assert_eq!(oldest(&[]), None);
	}

	#[test]
	fn a_blocked_goal_says_what_it_needs_and_since_when() {
		let goal = rested(GoalStatus::Blocked, "a key");
		let blocked = |goal_since_ms| {
			let halt = Halt {
				goal: Some(&goal),
				goal_since_ms,
				written_at_ms: 9,
				..Halt::default()
			};
			need(|s| s.goal = Some(GoalStatus::Blocked), halt)
		};
		assert_eq!(blocked(Some(5)), needed(RookNeedKind::Blocked, 5, "a key"));
		assert_eq!(blocked(None), needed(RookNeedKind::Blocked, 9, "a key"));
		let long = rested(GoalStatus::Blocked, &"x".repeat(700));
		let halt = Halt {
			goal: Some(&long),
			..Halt::default()
		};
		let cut = need(|s| s.goal = Some(GoalStatus::Blocked), halt).unwrap();
		assert_eq!(cut.why.chars().count(), WHY_CHARS);
	}

	#[test]
	fn a_stall_says_why() {
		let stuck = rested(GoalStatus::Stuck, "nothing changed");
		let halt = Halt {
			goal: Some(&stuck),
			stalled_since_ms: Some(5),
			failure: Some("limit"),
			..Halt::default()
		};
		let why_stuck = need(|s| (s.goal, s.has_failed) = (Some(GoalStatus::Stuck), true), halt);
		assert_eq!(why_stuck, needed(RookNeedKind::Stalled, 5, "nothing changed"));
		let failed = |failure| {
			let halt = Halt {
				failure,
				written_at_ms: 9,
				..Halt::default()
			};
			need(|s| s.has_failed = true, halt)
		};
		assert_eq!(failed(Some("limit")), needed(RookNeedKind::Stalled, 9, "limit"));
		assert_eq!(failed(None), needed(RookNeedKind::Stalled, 9, "The last turn failed."));
		let cut_off = need(|s| s.is_cut_off = true, Halt::default());
		assert_eq!(cut_off, needed(RookNeedKind::Stalled, 0, "The last turn was cut off."));
		let left = need(|s| s.goal = Some(GoalStatus::Active), Halt::default());
		assert_eq!(
			left,
			needed(
				RookNeedKind::Stalled,
				0,
				"A goal is active, but nothing is at work on it."
			)
		);
	}

	#[test]
	fn a_stall_that_was_set_aside_needs_nothing() {
		let set_aside = |s: &mut Signals| (s.has_failed, s.is_set_aside) = (true, true);
		assert_eq!(state(set_aside), RookState::Stalled);
		assert_eq!(need(set_aside, Halt::default()), None);
		// Written to again, its mark no longer holds.
		assert!(need(|s| s.has_failed = true, Halt::default()).is_some());
	}

	#[test]
	fn a_card_and_a_blocked_goal_show_also_with_a_mark() {
		let asked = need(|s| (s.has_card, s.is_set_aside) = (true, true), Halt::default());
		assert_eq!(asked, needed(RookNeedKind::Question, 0, ""));
		let blocked = need(
			|s| (s.goal, s.is_set_aside) = (Some(GoalStatus::Blocked), true),
			Halt::default(),
		);
		assert_eq!(blocked, needed(RookNeedKind::Blocked, 0, ""));
	}

	#[test]
	fn no_other_state_needs_the_owner() {
		assert_eq!(need(|_| {}, Halt::default()), None);
		assert_eq!(need(|s| s.is_running = true, Halt::default()), None);
		assert_eq!(need(|s| s.is_waiting = true, Halt::default()), None);
		assert_eq!(need(|s| s.goal = Some(GoalStatus::Done), Halt::default()), None);
		assert_eq!(need(|s| s.goal = Some(GoalStatus::Paused), Halt::default()), None);
	}

	#[test]
	fn only_a_met_goal_is_done_and_a_stopped_one_is_no_stall() {
		assert_eq!(state(|_| {}), RookState::Idle);
		assert_eq!(state(|s| s.goal = Some(GoalStatus::Done)), RookState::Done);
		let stopped = state(|s| (s.goal, s.is_cut_off) = (Some(GoalStatus::Paused), true));
		assert_eq!(stopped, RookState::Idle);
	}
}
