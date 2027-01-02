//! Words while someone speaks: the growing recording is transcribed in pieces (ADR 0209).
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use moon_protocol::voice::LiveWords;
use tokio::task::JoinSet;

use crate::sound::{has_speech, loudness, pause_level, read_samples, settle_at, sustained, write_wav, FRAME};
use crate::{Pass, Recognizer};

/// How often to look for new sound.
const POLL: Duration = Duration::from_millis(100);

/// New speech worth another pass, in frames.
const WORTH_A_PASS: usize = 3;

/// Silence kept before the next word, in frames.
const LEAD_IN: usize = 5;

/// Passes that fail one after another before live words stop for this recording.
const FAILURES_ALLOWED: usize = 3;

/// Enough sound to trust the language heard in it, in frames.
const TELLS_LANGUAGE: usize = 30;

#[derive(Clone, Default)]
struct Progress {
	settled: String,
	/// The first sample that is not settled.
	until: usize,
	loudest: f64,
	language: Option<String>,
}

/// A recording that is transcribed while it grows. Dropping it stops that.
pub struct Live {
	recognizer: Arc<Recognizer>,
	recording: PathBuf,
	progress: Arc<Mutex<Progress>>,
	follower: JoinSet<()>,
}

impl Live {
	/// Follow `recording`, which may not exist yet, and `show` the words as they change.
	pub fn follow(recognizer: Recognizer, recording: PathBuf, show: impl Fn(LiveWords) + Send + Sync + 'static) -> Self {
		let recognizer = Arc::new(recognizer);
		let progress = Arc::new(Mutex::new(Progress::default()));
		let mut follower = JoinSet::new();
		follower.spawn({
			let (recognizer, recording, progress) = (recognizer.clone(), recording.clone(), progress.clone());
			async move {
				// Stopping still transcribes the rest, and reports what is wrong.
				if let Err(err) = follow(&recognizer, &recording, &progress, show).await {
					tracing::warn!(%err, "no more words while speaking, after {FAILURES_ALLOWED} failed passes in a row");
				}
			}
		});
		Self {
			recognizer,
			recording,
			progress,
			follower,
		}
	}

	/// Stop following. Nothing is written beside the recording afterwards.
	pub async fn halt(&mut self) {
		self.follower.shutdown().await;
	}

	/// All the words, once the recorder has stopped; `None` when it recorded no sound.
	pub async fn finish(mut self) -> Result<Option<String>, String> {
		self.halt().await;
		let mut progress = read(&self.progress);
		let samples = read_samples(&self.recording, progress.until)?;
		if samples.is_empty() && progress.until == 0 {
			return Ok(None);
		}
		let frames = loudness(&samples);
		if !has_speech(&frames, pause_level(progress.loudest.max(sustained(&frames)))) {
			return Ok(Some(progress.settled));
		}
		let piece = piece_beside(&self.recording);
		let words = hear(&self.recognizer, &piece, &samples, &mut progress, Pass::Careful).await?;
		Ok(Some(join(&progress.settled, &words)))
	}
}

async fn follow(
	recognizer: &Recognizer,
	recording: &Path,
	progress: &Mutex<Progress>,
	show: impl Fn(LiveWords),
) -> Result<(), String> {
	let piece = piece_beside(recording);
	let mut shown = LiveWords::default();
	// How many unsettled frames the last quick pass covered.
	let mut covered = 0;
	let mut failures = 0;
	loop {
		let mut now = read(progress);
		let samples = read_samples(recording, now.until)?;
		let frames = loudness(&samples);
		now.loudest = now.loudest.max(sustained(&frames));
		let level = pause_level(now.loudest);

		// Nobody speaks: show what was settled last, and leave the silence out.
		if !has_speech(&frames, level) {
			now.until += frames.len().saturating_sub(LEAD_IN) * FRAME;
			show_change(&mut shown, &now.settled, String::new(), &show);
			write(progress, now);
			covered = 0;
			tokio::time::sleep(POLL).await;
			continue;
		}

		// Settle the words before a pause. The next pass shows them with what
		// follows, so that the words after the pause don't blink.
		if let Some(end) = settle_at(&frames, level) {
			let end = (end * FRAME).min(samples.len());
			let heard = hear(recognizer, &piece, &samples[..end], &mut now, Pass::Careful).await;
			let Some(words) = retry_at_next_poll(heard, &mut failures)? else {
				tokio::time::sleep(POLL).await;
				continue;
			};
			now.settled = join(&now.settled, &words);
			now.until += end;
			write(progress, now);
			covered = 0;
			continue;
		}

		let fresh = frames.get(covered..).unwrap_or_default();
		if fresh.iter().filter(|frame| **frame >= level).count() < WORTH_A_PASS {
			tokio::time::sleep(POLL).await;
			continue;
		}
		let heard = hear(recognizer, &piece, &samples, &mut now, Pass::Quick).await;
		let Some(words) = retry_at_next_poll(heard, &mut failures)? else {
			tokio::time::sleep(POLL).await;
			continue;
		};
		covered = frames.len();
		show_change(&mut shown, &now.settled, words, &show);
		write(progress, now);
	}
}

/// `None` for a failed pass, to try again at the next poll; an error once too many fail in a row.
fn retry_at_next_poll(heard: Result<String, String>, failures: &mut usize) -> Result<Option<String>, String> {
	match heard {
		Ok(words) => {
			*failures = 0;
			Ok(Some(words))
		}
		Err(err) => {
			*failures += 1;
			if *failures >= FAILURES_ALLOWED {
				return Err(err);
			}
			tracing::warn!(%err, failures = *failures, "a pass failed while speaking, trying again");
			Ok(None)
		}
	}
}

/// The words in `samples`, which pass through `piece`. Remembers the language once it is clear.
async fn hear(
	recognizer: &Recognizer,
	piece: &Path,
	samples: &[i16],
	now: &mut Progress,
	pass: Pass,
) -> Result<String, String> {
	write_wav(piece, samples)?;
	let heard = recognizer.transcribe(piece, now.language.as_deref(), pass).await?;
	if now.language.is_none() && samples.len() >= TELLS_LANGUAGE * FRAME {
		now.language = heard.language;
	}
	Ok(heard.words)
}

fn show_change(shown: &mut LiveWords, settled: &str, tail: String, show: &impl Fn(LiveWords)) {
	let words = LiveWords {
		settled: settled.into(),
		tail,
	};
	if *shown != words {
		shown.clone_from(&words);
		show(words);
	}
}

fn join(before: &str, after: &str) -> String {
	if before.is_empty() || after.is_empty() {
		return format!("{before}{after}");
	}
	format!("{before} {after}")
}

/// Beside the recording, so that it is removed with it.
fn piece_beside(recording: &Path) -> PathBuf {
	recording.with_file_name("piece.wav")
}

fn read(progress: &Mutex<Progress>) -> Progress {
	progress.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn write(progress: &Mutex<Progress>, now: Progress) {
	*progress.lock().unwrap_or_else(PoisonError::into_inner) = now;
}

#[cfg(all(test, unix))]
mod tests {
	use super::*;
	use crate::tests::Root;

	/// Names the pass and how many tenths of a second it was given.
	const COUNTS: &str = r#"
case "$*" in *-ac*) pass=quick;; *) pass=careful;; esac
for wav; do :; done
echo "$pass$(( ($(wc -c < "$wav") - 44) / 3200 ))"
"#;

	struct Session {
		root: Root,
		recording: PathBuf,
		samples: Vec<i16>,
		shown: Arc<Mutex<Vec<LiveWords>>>,
	}

	impl Session {
		fn new(name: &str, program: &str) -> Self {
			let root = Root::new(name);
			root.program(program);
			root.model();
			Self {
				recording: root.0.join("input.wav"),
				root,
				samples: Vec::new(),
				shown: Arc::default(),
			}
		}

		fn follow(&self) -> Live {
			let shown = self.shown.clone();
			let recognizer = Recognizer::at(&self.root.0).unwrap();
			Live::follow(recognizer, self.recording.clone(), move |words| {
				shown.lock().unwrap().push(words);
			})
		}

		/// Adds tenths of a second of a level tone, in one step as a reader sees it.
		fn record(&mut self, level: i16, frames: usize) {
			self.samples.extend(vec![level; frames * FRAME]);
			let next = self.recording.with_file_name("next.wav");
			write_wav(&next, &self.samples).unwrap();
			std::fs::rename(next, &self.recording).unwrap();
		}

		async fn wait_for_settled(&self) {
			for _ in 0..500 {
				if self.shown.lock().unwrap().iter().any(|words| !words.settled.is_empty()) {
					return;
				}
				tokio::time::sleep(Duration::from_millis(10)).await;
			}
			panic!("nothing settled: {:?}", self.shown.lock().unwrap());
		}

		async fn wait_for(&self, settled: &str, tail: &str) {
			for _ in 0..500 {
				let last = self.shown.lock().unwrap().last().cloned().unwrap_or_default();
				if (last.settled.as_str(), last.tail.as_str()) == (settled, tail) {
					return;
				}
				tokio::time::sleep(Duration::from_millis(10)).await;
			}
			panic!("{settled:?} and {tail:?} never came: {:?}", self.shown.lock().unwrap());
		}
	}

	#[tokio::test]
	async fn words_appear_while_speaking_and_settle_at_a_pause() {
		let mut session = Session::new("live", COUNTS);
		let live = session.follow();
		session.record(3000, 10);
		session.wait_for("", "quick10").await;
		session.record(3000, 70);
		session.wait_for("", "quick80").await;
		// The cut falls in the pause; what follows it stays unfinished.
		session.record(0, 6);
		session.record(3000, 4);
		session.wait_for("careful83", "quick7").await;
		session.record(3000, 1);
		assert_eq!(live.finish().await.unwrap().unwrap(), "careful83 careful8");
	}

	#[tokio::test]
	async fn speech_without_a_pause_is_settled_before_a_quick_pass_outgrows_its_context() {
		// A quick pass holds about 15 s; ADR 0209 settles at 12 s at the latest.
		const LONGEST_QUICK_TENTHS: usize = 120;
		let mut session = Session::new("no-pause", COUNTS);
		let live = session.follow();
		for _ in 0..30 {
			session.record(3000, 10);
			tokio::time::sleep(Duration::from_millis(60)).await;
		}
		session.wait_for_settled().await;
		let longest = session
			.shown
			.lock()
			.unwrap()
			.iter()
			.filter_map(|words| words.tail.strip_prefix("quick")?.parse::<usize>().ok())
			.max()
			.unwrap();
		assert!(
			longest <= LONGEST_QUICK_TENTHS,
			"a quick pass covered {longest} tenths of a second"
		);
		live.finish().await.unwrap();
	}

	#[tokio::test]
	async fn silence_after_the_last_word_adds_nothing() {
		let mut session = Session::new("silence", COUNTS);
		let live = session.follow();
		session.record(0, 30);
		session.record(3000, 10);
		session.record(0, 25);
		for _ in 0..500 {
			if session
				.shown
				.lock()
				.unwrap()
				.iter()
				.any(|words| !words.settled.is_empty())
			{
				break;
			}
			tokio::time::sleep(Duration::from_millis(10)).await;
		}
		let settled = session.shown.lock().unwrap().last().cloned().unwrap();
		assert!(settled.settled.starts_with("careful"), "{settled:?}");
		assert_eq!(settled.tail, "");
		assert_eq!(live.finish().await.unwrap().unwrap(), settled.settled);
	}

	#[tokio::test]
	async fn no_sound_is_told_from_silence() {
		let mut session = Session::new("no-sound", COUNTS);
		assert_eq!(session.follow().finish().await.unwrap(), None);
		session.record(0, 20);
		assert_eq!(session.follow().finish().await.unwrap().unwrap(), "");
		assert!(session.shown.lock().unwrap().is_empty());
	}

	#[tokio::test]
	async fn a_failing_program_shows_nothing_and_is_reported_at_the_end() {
		let mut session = Session::new("live-failure", "echo partial; exit 1");
		session.record(3000, 10);
		let live = session.follow();
		tokio::time::sleep(Duration::from_millis(300)).await;
		assert!(session.shown.lock().unwrap().is_empty());
		assert!(live.finish().await.is_err());
	}

	/// Fails its first `failing` runs, and counts every run in `runs` beside itself.
	fn flaky(failing: usize) -> String {
		format!(
			r#"
runs="$(dirname "$0")/runs"
n=$(( $(cat "$runs" 2>/dev/null || echo 0) + 1 ))
echo $n > "$runs"
[ $n -le {failing} ] && exit 1
{COUNTS}"#
		)
	}

	fn runs(session: &Session) -> usize {
		std::fs::read_to_string(session.root.0.join("runs"))
			.map(|text| text.trim().parse().unwrap())
			.unwrap_or(0)
	}

	#[tokio::test]
	async fn a_failed_pass_is_tried_again_at_the_next_poll() {
		let mut session = Session::new("retry", &flaky(2));
		session.record(3000, 10);
		let live = session.follow();
		session.wait_for("", "quick10").await;
		assert_eq!(runs(&session), 3);
		live.finish().await.unwrap();
	}

	#[tokio::test]
	async fn live_words_stop_after_three_failed_passes_in_a_row() {
		let mut session = Session::new("give-up", &flaky(1000));
		session.record(3000, 10);
		let live = session.follow();
		tokio::time::sleep(Duration::from_millis(800)).await;
		assert_eq!(runs(&session), FAILURES_ALLOWED);
		assert!(session.shown.lock().unwrap().is_empty());
		assert!(live.finish().await.is_err());
	}

	#[tokio::test]
	async fn nothing_is_shown_after_a_halt() {
		let mut session = Session::new("halt", &format!("sleep 0.3{COUNTS}"));
		session.record(3000, 10);
		let mut live = session.follow();
		tokio::time::sleep(Duration::from_millis(150)).await;
		live.halt().await;
		tokio::time::sleep(Duration::from_millis(500)).await;
		assert!(session.shown.lock().unwrap().is_empty());
	}
}
