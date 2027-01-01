//! Says what each chat is doing now, for the Sessions page
//! ([ADR 0187](../../../../specs/decisions/0187-sessions-page.md)).

use std::sync::atomic::Ordering;
use std::sync::LazyLock;

use moon_protocol::assistant::{RookFacts, RookGoal, RookState};

use super::*;
use crate::goal::{Goal, GoalStatus};
use crate::progress::{progress, Progress};
use crate::sessions::SessionSummary;

/// Older chats that aren't open are not read: a folder can hold hundreds.
const RECENT_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// Between two turns of a goal nothing runs for a moment.
const BETWEEN_TURNS_MS: i64 = 60 * 1000;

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

fn goal_of(goal: Goal) -> RookGoal {
	let status = match goal.status {
		GoalStatus::Active => "active",
		GoalStatus::Paused => "paused",
		GoalStatus::Blocked => "blocked",
		GoalStatus::Stuck => "stuck",
		GoalStatus::Done => "done",
	};
	RookGoal {
		text: crate::overseer::cut(&goal.text, 200),
		status: status.to_owned(),
		note: crate::overseer::cut(&goal.note, 200),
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
			..Signals::default()
		};
		let mut goal = past.goal.clone();
		let mut waiting_for = Vec::new();
		if let Some(rt) = mounted {
			signals.is_running = rt.turn.lock().await.cancel.is_some();
			signals.has_card = rt.prompts.has_pending().await;
			signals.is_cut_off &= !rt.was_stopped.load(Ordering::Relaxed);
			goal = goals::of(&rt);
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
		RookFacts {
			id: chat.id.clone(),
			state,
			goal: goal.map(goal_of),
			waiting_for: waiting_for.iter().map(|job| crate::overseer::cut(job, 80)).collect(),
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

	#[test]
	fn only_a_met_goal_is_done_and_a_stopped_one_is_no_stall() {
		assert_eq!(state(|_| {}), RookState::Idle);
		assert_eq!(state(|s| s.goal = Some(GoalStatus::Done)), RookState::Done);
		let stopped = state(|s| (s.goal, s.is_cut_off) = (Some(GoalStatus::Paused), true));
		assert_eq!(stopped, RookState::Idle);
	}
}
