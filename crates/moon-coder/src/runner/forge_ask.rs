//! Rook's own question to the forge about a chat's pull request (ADR 0200). It is
//! asked again after a growing delay, and given up on after a day.

use std::time::{Duration, Instant};

use moon_core::review_merge::{LookUpError, PullRequestState};

use super::*;

/// The waits between tries; the last one repeats.
const DELAYS: [Duration; 4] = match cfg!(test) {
	true => [
		Duration::from_millis(20),
		Duration::from_millis(40),
		Duration::from_millis(60),
		Duration::from_millis(80),
	],
	false => [
		Duration::from_secs(60),
		Duration::from_secs(5 * 60),
		Duration::from_secs(15 * 60),
		Duration::from_secs(60 * 60),
	],
};

const GIVE_UP_AFTER: Duration = match cfg!(test) {
	true => Duration::from_millis(600),
	false => Duration::from_secs(24 * 60 * 60),
};

/// How long an answer is taken as still true.
const FRESH_FOR: Duration = match cfg!(test) {
	true => Duration::from_millis(200),
	false => Duration::from_secs(5 * 60),
};

/// What one watch has learned, so that it asks no more than it must.
#[derive(Default)]
pub(super) struct Asked {
	answer: Option<(String, Instant, PullRequestState)>,
	failures: usize,
	waited: Duration,
}

pub(super) enum NoAnswer {
	/// Ask again after this long.
	Retry(Duration),
	GaveUp(String),
	NotTheProjects(String),
}

impl Asked {
	/// The next question goes to the forge, however new the last answer is.
	pub(super) fn forget(&mut self) {
		self.answer = None;
	}

	/// The forge's answer for `url`, asked again once it is old. `recorded` is the
	/// branch on the chat's record, which only the stand-in forge of tests reads.
	pub(super) async fn about(
		&mut self,
		state: &CoderState,
		project: &str,
		url: &str,
		recorded: &str,
	) -> Result<PullRequestState, NoAnswer> {
		let known = self.answer.as_ref();
		if let Some((_, _, answer)) = known.filter(|(known, when, _)| known == url && when.elapsed() < FRESH_FOR) {
			return Ok(answer.clone());
		}
		match ask(state, project, url, recorded).await {
			Ok(answer) => {
				self.answer = Some((url.to_owned(), Instant::now(), answer.clone()));
				Ok(answer)
			}
			Err(LookUpError::NotTheProjects(why)) => Err(NoAnswer::NotTheProjects(why)),
			Err(LookUpError::Unreachable(why)) => Err(self.after_failure(why)),
		}
	}

	fn after_failure(&mut self, why: String) -> NoAnswer {
		if self.waited >= GIVE_UP_AFTER {
			return NoAnswer::GaveUp(why);
		}
		let delay = DELAYS[self.failures.min(DELAYS.len() - 1)];
		self.failures += 1;
		self.waited += delay;
		NoAnswer::Retry(delay)
	}
}

#[cfg(not(test))]
async fn ask(_state: &CoderState, project: &str, url: &str, _recorded: &str) -> Result<PullRequestState, LookUpError> {
	moon_core::review_merge::look_up(Utf8Path::new(project), url, "forgejo-api").await
}

/// Tests never reach a forge.
#[cfg(test)]
async fn ask(state: &CoderState, project: &str, _url: &str, recorded: &str) -> Result<PullRequestState, LookUpError> {
	state.test_asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
	let first = state
		.test_forge_first
		.lock()
		.unwrap_or_else(|err| err.into_inner())
		.take();
	let told = first.or_else(|| state.test_forge.lock().unwrap_or_else(|err| err.into_inner()).clone());
	if let Some(told) = told {
		return told;
	}
	let pushed = moon_core::worktree::pushed_commit(Utf8Path::new(project), recorded);
	Ok(PullRequestState {
		is_open: true,
		branch: recorded.to_owned(),
		head: pushed.ok().flatten().unwrap_or_default(),
		is_default_branch: false,
	})
}

#[cfg(all(test, unix))]
mod tests {
	use std::sync::atomic::Ordering;

	use super::super::job_tests::Stage;
	use super::*;

	#[tokio::test]
	async fn an_answer_is_kept_only_while_it_is_new() {
		let stage = Stage::new().await;
		let state = &stage.coder.state;
		let told = PullRequestState {
			is_open: true,
			..Default::default()
		};
		*state.test_forge.lock().unwrap() = Some(Ok(told));
		let mut asked = Asked::default();
		let count = || state.test_asked.load(Ordering::SeqCst);

		for _ in 0..2 {
			assert!(asked.about(state, "/p", "url", "b").await.is_ok());
		}
		assert_eq!(count(), 1);
		asked.forget();
		assert!(asked.about(state, "/p", "url", "b").await.is_ok());
		assert_eq!(count(), 2);
		tokio::time::sleep(FRESH_FOR).await;
		assert!(asked.about(state, "/p", "url", "b").await.is_ok());
		assert_eq!(count(), 3);
	}
}
