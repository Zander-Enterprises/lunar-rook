//! Measures how long after they are spoken words appear, by playing a WAV (16 kHz mono
//! 16-bit) into a recording at the speed of speech:
//! `cargo run -p rook-voice --example live_delay -- speech.wav [folder with whisper-cli]`
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rook_voice::{Live, Recognizer};

/// 50 ms of 16 kHz mono 16-bit sound.
const STEP: usize = 1600;

#[tokio::main]
async fn main() -> Result<(), String> {
	let mut args = std::env::args().skip(1);
	let speech = PathBuf::from(args.next().ok_or("Name a WAV file")?);
	let root = match args.next() {
		Some(root) => PathBuf::from(root),
		None => dirs::data_local_dir()
			.ok_or("No local data directory")?
			.join("rook-voice"),
	};
	let spoken = word_ends(&root, &speech)?;

	let dir = std::env::temp_dir().join(format!("rook-voice-delay-{}", std::process::id()));
	std::fs::create_dir(&dir).map_err(|err| err.to_string())?;
	let result = play(&root, &speech, &dir).await;
	std::fs::remove_dir_all(&dir).map_err(|err| err.to_string())?;
	let (shown, stopping) = result?;

	// A word has appeared once as many words as come before it are on screen.
	let mut delays: Vec<f64> = spoken
		.iter()
		.enumerate()
		.filter_map(|(index, end)| {
			let (at, _) = shown.iter().find(|(_, count)| *count > index)?;
			Some((at - end).max(0.0))
		})
		.collect();
	delays.sort_by(f64::total_cmp);
	let Some(last) = delays.last() else {
		return Err("No words appeared".into());
	};
	println!(
		"{} of {} words appeared while speaking; delay: median {:.1} s, 90% within {:.1} s, longest {last:.1} s; stopping took {stopping:.1} s",
		delays.len(),
		spoken.len(),
		delays[delays.len() / 2],
		delays[delays.len() * 9 / 10],
	);
	Ok(())
}

type Shown = Vec<(f64, usize)>;

/// When how many words were on screen, and how long stopping took.
async fn play(root: &Path, speech: &Path, dir: &Path) -> Result<(Shown, f64), String> {
	let bytes = std::fs::read(speech).map_err(|err| err.to_string())?;
	let recording = dir.join("input.wav");
	let mut file = std::fs::File::create(&recording).map_err(|err| err.to_string())?;
	let started = Instant::now();
	let shown = Arc::new(Mutex::new(Shown::new()));
	let live = Live::follow(Recognizer::at(root)?, recording, {
		let shown = shown.clone();
		move |words| {
			let at = started.elapsed().as_secs_f64();
			println!(
				"{at:5.1} s  {} settled words, then: {}",
				words.settled.split_whitespace().count(),
				words.tail
			);
			let count = words.settled.split_whitespace().count() + words.tail.split_whitespace().count();
			if let Ok(mut shown) = shown.lock() {
				shown.push((at, count));
			}
		}
	});
	for (index, step) in bytes.chunks(STEP).enumerate() {
		let due = Duration::from_millis(50) * (index as u32 + 1);
		tokio::time::sleep(due.saturating_sub(started.elapsed())).await;
		file.write_all(step).map_err(|err| err.to_string())?;
	}
	let stopped = Instant::now();
	let words = live.finish().await?.unwrap_or_default();
	println!("final    {words}");
	let shown = shown.lock().map_err(|err| err.to_string())?.clone();
	Ok((shown, stopped.elapsed().as_secs_f64()))
}

/// When each word ends, as Whisper itself times them in the whole file.
fn word_ends(root: &Path, speech: &Path) -> Result<Vec<f64>, String> {
	let output = std::process::Command::new(root.join("whisper-cli"))
		.arg("-m")
		.arg(root.join("ggml-base.bin"))
		.args(["-np", "-l", "auto", "-ml", "1", "-sow", "-f"])
		.arg(speech)
		.output()
		.map_err(|err| err.to_string())?;
	let text = String::from_utf8_lossy(&output.stdout);
	Ok(text.lines().filter_map(word_end).collect())
}

/// Reads `[00:00:01.240 --> 00:00:01.500]   word`; nothing for a line without a word.
fn word_end(line: &str) -> Option<f64> {
	let (times, word) = line.split_once(']')?;
	if word.trim().is_empty() {
		return None;
	}
	let (_, end) = times.split_once("--> ")?;
	end
		.split(':')
		.try_fold(0.0, |total, part| Some(total * 60.0 + part.parse::<f64>().ok()?))
}
