//! The pull requests the listed chats are finished with, and whether each is
//! still open ([ADR 0211](../../../../specs/decisions/0211-pull-requests-in-the-queue.md)).
//! Nothing here asks by itself.

use std::cmp::Reverse;
use std::future::Future;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use futures_util::future::join_all;
use moon_core::pull_state::{ProjectPull, PullState, PullSummary};
use moon_protocol::assistant::{RookFacts, RookPullRequest, RookState};
use tokio::sync::Semaphore;

use super::set_aside::{self, SetAside};
use super::*;

/// A question asked less than this ago is not asked again, so that several
/// windows together ask once a minute at most.
const FRESH_FOR: Duration = Duration::from_secs(50);
/// A whole look ends within this.
const LOOK_FOR: Duration = Duration::from_secs(20);
const AT_ONCE: usize = 4;
const MOST_PER_LOOK: usize = 30;
const TOO_SLOW: &str = "the server took too long";

/// What was last learned of each address.
pub(super) struct PullCache {
	slots: std::sync::Mutex<HashMap<String, Arc<Slot>>>,
	turns: Semaphore,
	/// A shorter deadline for a look, for a test of a slow server.
	#[cfg(test)]
	hurried: std::sync::OnceLock<Duration>,
}

#[derive(Default)]
struct Slot {
	/// Held while Rook merges it. A merge takes no other lock and no turn.
	merge: Mutex<()>,
	/// Held while the server is asked, so that one question goes out at a time.
	asking: Mutex<()>,
	known: std::sync::Mutex<Known>,
}

#[derive(Default, Clone)]
struct Known {
	/// When the last question began.
	asked_at: Option<Instant>,
	/// The last readable answer.
	summary: Option<PullSummary>,
	/// Why the last question got none.
	problem: Option<String>,
}

impl Known {
	fn is_merged(&self) -> bool {
		self
			.summary
			.as_ref()
			.is_some_and(|summary| summary.state == PullState::Merged)
	}

	/// Merged is final.
	fn is_fresh(&self) -> bool {
		self.is_merged() || self.asked_at.is_some_and(|at| at.elapsed() < FRESH_FOR)
	}
}

impl Slot {
	fn known(&self) -> Known {
		self.known.lock().unwrap_or_else(PoisonError::into_inner).clone()
	}

	/// Keeps the answer to the question that began at `began`.
	fn record(&self, began: Instant, answer: Result<PullSummary, String>) {
		let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
		// An answer that was on its way can't undo a merge.
		if known.is_merged() {
			return;
		}
		known.asked_at = Some(began);
		match answer {
			Ok(summary) => {
				known.summary = Some(summary);
				known.problem = None;
			}
			Err(why) => known.problem = Some(why),
		}
	}
}

/// Addresses that differ in case only are one pull request.
fn key_of(url: &str) -> String {
	url.to_ascii_lowercase()
}

/// The address the queue knows a pull request by. One that is not of the
/// project's `origin` stays as printed.
pub(super) fn address_of(project: &Utf8Path, printed: &str) -> String {
	ProjectPull::find(project, printed).map_or_else(|| printed.to_owned(), |pull| pull.url())
}

impl Default for PullCache {
	fn default() -> Self {
		Self {
			slots: Default::default(),
			turns: Semaphore::new(AT_ONCE),
			#[cfg(test)]
			hurried: Default::default(),
		}
	}
}

impl PullCache {
	fn slot(&self, url: &str) -> Arc<Slot> {
		let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
		slots.entry(key_of(url)).or_default().clone()
	}

	fn look_for(&self) -> Duration {
		#[cfg(test)]
		if let Some(hurried) = self.hurried.get() {
			return *hurried;
		}
		LOOK_FOR
	}

	/// Runs a merge of `url`. A question about it that comes meanwhile waits, and
	/// a merge that went through is known at once.
	pub(super) async fn merging<E>(&self, url: &str, merge: impl Future<Output = Result<(), E>>) -> Result<(), E> {
		let slot = self.slot(url);
		let _merging = slot.merge.lock().await;
		merge.await?;
		let merged = PullSummary {
			state: PullState::Merged,
			title: String::new(),
			opened_at_ms: 0,
		};
		slot.record(Instant::now(), Ok(merged));
		Ok(())
	}

	#[cfg(test)]
	pub(super) fn knows_merged(&self, url: &str) -> bool {
		self.slot(url).known().is_merged()
	}

	/// Makes every answer old enough to be asked for again.
	#[cfg(test)]
	fn grow_old(&self) {
		for slot in self.slots.lock().unwrap_or_else(PoisonError::into_inner).values() {
			let mut known = slot.known.lock().unwrap_or_else(PoisonError::into_inner);
			known.asked_at = known.asked_at.and_then(|at| at.checked_sub(FRESH_FOR));
		}
	}
}

/// A pull request to show, and the chat that names it.
struct Listed {
	pull: ProjectPull,
	url: String,
	session: String,
	written_at_ms: i64,
}

/// A chat that works or waits may still change its pull request.
fn is_finished_with(facts: &RookFacts) -> bool {
	facts.need.is_none() && !matches!(facts.state, RookState::Working | RookState::WaitingForJob)
}

/// One for each address, of the most recently written chat, newest first. Those
/// set aside or known to be merged are left out, and those past the cap.
fn chosen(cache: &PullCache, mut found: Vec<Listed>, set_aside: &HashSet<String>) -> Vec<Listed> {
	found.sort_by_key(|listed| Reverse(listed.written_at_ms));
	let mut seen = set_aside.clone();
	found.retain(|listed| seen.insert(key_of(&listed.url)));
	found.retain(|listed| !cache.slot(&listed.url).known().is_merged());
	if found.len() > MOST_PER_LOOK {
		let left_out = found.len() - MOST_PER_LOOK;
		tracing::info!(left_out, "more pull requests than one look asks about");
		found.truncate(MOST_PER_LOOK);
	}
	found
}

#[cfg(not(test))]
async fn ask_forge(_: &CoderState, pull: &ProjectPull) -> Result<PullSummary, String> {
	pull.look_up().await
}

// Tests never reach a forge.
#[cfg(test)]
async fn ask_forge(state: &CoderState, pull: &ProjectPull) -> Result<PullSummary, String> {
	match state.test_pulls.get() {
		Some(ask) => ask(pull.url()).await,
		None => Err("this test has no forge".to_owned()),
	}
}

/// Brings what is known of one address up to date.
async fn ask_about(state: &CoderState, slot: &Slot, pull: &ProjectPull) {
	// A running merge is waited for, and its lock let go at once. A merge holds
	// nothing a question needs first, so it never waits behind one, and nothing
	// can wait in a circle.
	drop(slot.merge.lock().await);
	// The address before a turn, so that a second question for it holds no turn
	// while it waits.
	let _one = slot.asking.lock().await;
	if slot.known().is_fresh() {
		return;
	}
	// The semaphore is never closed.
	let Ok(_turn) = state.pulls.turns.acquire().await else {
		return;
	};
	let began = Instant::now();
	let answer = ask_forge(state, pull).await;
	slot.record(began, answer);
}

/// The queue's entry. A pull request last known as merged or closed has none,
/// whatever came after.
fn entry_of(listed: Listed, known: Known, is_answered: bool) -> Option<RookPullRequest> {
	let Known { summary, problem, .. } = known;
	if summary.as_ref().is_some_and(|summary| summary.state != PullState::Open) {
		return None;
	}
	let problem = match is_answered {
		true => problem,
		false => Some(TOO_SLOW.to_owned()),
	};
	Some(RookPullRequest {
		session: listed.session,
		url: listed.url,
		title: summary
			.as_ref()
			.map(|summary| summary.title.clone())
			.unwrap_or_default(),
		since_ms: summary.map_or(listed.written_at_ms, |summary| summary.opened_at_ms),
		problem,
	})
}

impl CoderHandle {
	/// The open pull requests the recent chats of the projects are finished with.
	/// The only thing that asks a server about them.
	pub async fn pull_requests(&self) -> Result<Vec<RookPullRequest>, CoderError> {
		let deadline = tokio::time::Instant::now() + self.state.pulls.look_for();
		let wanted = self.finished_pulls().await?;
		let asks = wanted.into_iter().map(|listed| async move {
			let slot = self.state.pulls.slot(&listed.url);
			let ask = ask_about(&self.state, &slot, &listed.pull);
			let is_answered = tokio::time::timeout_at(deadline, ask).await.is_ok();
			entry_of(listed, slot.known(), is_answered)
		});
		Ok(join_all(asks).await.into_iter().flatten().collect())
	}

	async fn finished_pulls(&self) -> Result<Vec<Listed>, CoderError> {
		let mut found = Vec::new();
		let mut set_aside = HashSet::new();
		for project in self.project_folders().await {
			let folder = Some(project.as_str());
			let marks = SetAside::read(&self.sessions_dir_of(folder).await?).await;
			// A marked chat is read however old it is, so that its mark can hold.
			let marked: HashSet<String> = marks.pull_chats().map(str::to_owned).collect();
			for chat in self.recent_chats(folder, &marked).await? {
				let hidden = marks.pull_of(&chat.summary.id, chat.summary.updated_at_ms);
				set_aside.extend(hidden.map(key_of));
				if !is_finished_with(&chat.facts) {
					continue;
				}
				let printed = chat.facts.pull_request.as_deref();
				let Some(pull) = printed.and_then(|printed| ProjectPull::find(Utf8Path::new(&project), printed)) else {
					continue;
				};
				found.push(Listed {
					url: pull.url(),
					pull,
					session: chat.summary.id,
					written_at_ms: chat.summary.updated_at_ms,
				});
			}
		}
		Ok(chosen(&self.state.pulls, found, &set_aside))
	}

	/// Takes a chat's pull request out of the queue until the chat is written to
	/// again. `shown` is what the owner saw: it is only compared, and the address
	/// kept is the chat's own.
	pub async fn set_pull_aside_in(&self, folder: &str, id: String, shown: &str) -> Result<(), CoderError> {
		sessions::validate_session_id(&id)?;
		let chats = self.recent_chats(Some(folder), &HashSet::from([id.clone()])).await?;
		let found = chats.into_iter().find(|chat| chat.summary.id == id).and_then(|chat| {
			let pull = ProjectPull::find(Utf8Path::new(folder), chat.facts.pull_request.as_deref()?)?;
			Some((chat.summary.updated_at_ms, pull.url()))
		});
		let Some((updated_at_ms, url)) = found else {
			return Err(CoderError::Internal(
				"This session has no pull request of its project.".into(),
			));
		};
		if !url.eq_ignore_ascii_case(shown) {
			return Err(CoderError::Internal(
				"This session now names another pull request, so nothing was set aside.".into(),
			));
		}
		let dir = self.sessions_dir_of(Some(folder)).await?;
		set_aside::add_pull(&self.state, &dir, id, updated_at_ms, url).await
	}
}

#[cfg(test)]
#[path = "pull_requests_tests.rs"]
mod tests;
