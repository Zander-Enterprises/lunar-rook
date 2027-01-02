//! Only a local file and a local executable are involved in transcription.
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

mod live;
mod sound;

pub use live::Live;

/// One guess instead of the best of several, and room for 15 seconds of sound instead of 30.
const QUICK: [&str; 7] = ["-bs", "1", "-bo", "1", "-nf", "-ac", "768"];

/// How much work one transcription may take.
enum Pass {
	/// The best words.
	Careful,
	/// Words to show while speaking.
	Quick,
}

struct Heard {
	words: String,
	language: Option<String>,
}

pub struct Recognizer {
	binary: PathBuf,
	model: PathBuf,
}

fn missing(what: &str) -> String {
	format!("The local {what} is missing from the rook-voice folder. Run bash scripts/setup-rook-voice.sh in Rook.")
}

impl Recognizer {
	pub fn local() -> Result<Self, String> {
		let root = dirs::data_local_dir()
			.ok_or("Cannot find the local data directory")?
			.join("rook-voice");
		Self::at(&root)
	}

	/// The program and model in `root`, naming whichever is missing.
	pub fn at(root: &Path) -> Result<Self, String> {
		let binary = root.join("whisper-cli");
		let model = root.join("ggml-base.bin");
		if !binary.is_file() {
			return Err(missing("speech program (whisper-cli)"));
		}
		if !model.is_file() {
			return Err(missing("speech model (ggml-base.bin)"));
		}
		Ok(Self { binary, model })
	}

	/// Claim the one recording allowed across every Rook window; dropping the file frees it.
	pub fn claim_microphone(&self) -> Result<File, String> {
		let file = File::create(self.model.with_file_name("recording.lock"))
			.map_err(|e| format!("Could not claim the microphone: {e}"))?;
		match file.try_lock() {
			Ok(()) => Ok(file),
			Err(TryLockError::WouldBlock) => Err("Another Rook window is using the microphone.".into()),
			Err(TryLockError::Error(e)) => Err(format!("Could not claim the microphone: {e}")),
		}
	}

	/// Naming the `language` saves the time to detect it.
	async fn transcribe(&self, wav: &Path, language: Option<&str>, pass: Pass) -> Result<Heard, String> {
		let mut command = tokio::process::Command::new(&self.binary);
		command.arg("-m").arg(&self.model);
		// No `-np`: it would also hide whisper's language log line on stderr, which detected_language reads.
		command.args(["-nt", "-l", language.unwrap_or("auto")]);
		if let Pass::Quick = pass {
			command.args(QUICK);
		}
		let output = command.arg("-f").arg(wav).kill_on_drop(true).output();
		let result = tokio::time::timeout(Duration::from_secs(120), output)
			.await
			.map_err(|_| "Local transcription timed out")?
			.map_err(|e| format!("Could not run local Whisper: {e}"))?;
		if !result.status.success() {
			return Err(format!("Local Whisper failed ({})", result.status));
		}
		let text = String::from_utf8(result.stdout).map_err(|_| "Invalid local transcript")?;
		let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
		Ok(Heard {
			words: if is_sound_note(&words) { String::new() } else { words },
			language: detected_language(&String::from_utf8_lossy(&result.stderr)),
		})
	}
}

/// The language Whisper says it heard, when it had to detect one and is sure of it.
fn detected_language(log: &str) -> Option<String> {
	/// A guess from a word or two scores lower, and would spoil all that follows.
	const SURE: f64 = 0.8;
	let (_, found) = log.split_once("auto-detected language: ")?;
	let (code, rest) = found.split_once(" (p = ")?;
	let (sureness, _) = rest.split_once(')')?;
	(sureness.parse::<f64>().ok()? >= SURE).then(|| code.to_owned())
}

/// Whisper's note about a sound that is no speech, such as "[BLANK_AUDIO]" or "(wind blowing)".
fn is_sound_note(words: &str) -> bool {
	let inside = words
		.strip_prefix('[')
		.and_then(|rest| rest.strip_suffix(']'))
		.or_else(|| words.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')));
	inside.is_some_and(|note| !note.contains(['[', ']', '(', ')']))
}

#[cfg(all(test, unix))]
mod tests {
	use super::*;

	/// A throwaway install folder, removed on drop.
	pub(crate) struct Root(pub(crate) PathBuf);

	impl Root {
		pub(crate) fn new(name: &str) -> Self {
			let path = std::env::temp_dir().join(format!("rook-voice-test-{name}-{}", std::process::id()));
			std::fs::create_dir_all(&path).unwrap();
			Self(path)
		}

		// Written by a child process, so no parallel test can hold it open for writing (ETXTBSY).
		pub(crate) fn program(&self, body: &str) {
			let status = std::process::Command::new("sh")
				.args(["-c", "printf '#!/bin/sh\n%s\n' \"$0\" > \"$1\" && chmod 700 \"$1\""])
				.arg(body)
				.arg(self.0.join("whisper-cli"))
				.status()
				.unwrap();
			assert!(status.success());
		}

		pub(crate) fn model(&self) {
			std::fs::write(self.0.join("ggml-base.bin"), "stand-in").unwrap();
		}
	}

	impl Drop for Root {
		fn drop(&mut self) {
			let _ = std::fs::remove_dir_all(&self.0);
		}
	}

	#[tokio::test]
	async fn a_stand_in_program_returns_its_words_on_one_line() {
		let root = Root::new("success");
		root.program(r"printf ' one\n two \n'");
		root.model();
		let recognizer = Recognizer::at(&root.0).unwrap();
		assert_eq!(
			recognizer
				.transcribe(Path::new("sample.wav"), None, Pass::Careful)
				.await
				.unwrap()
				.words,
			"one two"
		);
	}

	#[test]
	fn a_missing_program_or_model_is_named() {
		let root = Root::new("missing");
		let error = Recognizer::at(&root.0).err().unwrap();
		assert!(error.contains("whisper-cli"), "{error}");
		root.program("exit 0");
		let error = Recognizer::at(&root.0).err().unwrap();
		assert!(error.contains("ggml-base.bin"), "{error}");
	}

	#[tokio::test]
	async fn a_failed_program_never_returns_a_transcript() {
		let root = Root::new("failure");
		root.program("echo partial; exit 1");
		root.model();
		let recognizer = Recognizer::at(&root.0).unwrap();
		assert!(recognizer
			.transcribe(Path::new("sample.wav"), None, Pass::Careful)
			.await
			.is_err());
	}

	#[tokio::test]
	async fn the_detected_language_is_read_and_passed_on() {
		let root = Root::new("language");
		root.program(r#"echo "whisper: auto-detected language: da (p = 0.9)" >&2; echo "$*""#);
		root.model();
		let recognizer = Recognizer::at(&root.0).unwrap();
		let wav = Path::new("sample.wav");
		let heard = recognizer.transcribe(wav, None, Pass::Careful).await.unwrap();
		assert!(heard.words.contains("-l auto"), "{}", heard.words);
		assert_eq!(heard.language.as_deref(), Some("da"));
		let language = heard.language.as_deref();
		let heard = recognizer.transcribe(wav, language, Pass::Quick).await.unwrap();
		assert!(heard.words.contains("-l da"), "{}", heard.words);
	}

	#[test]
	fn an_unsure_language_is_not_kept() {
		assert_eq!(detected_language("auto-detected language: nn (p = 0.41)\n"), None);
		assert_eq!(detected_language("no language here"), None);
	}

	#[test]
	fn a_note_about_a_sound_is_no_speech() {
		assert!(is_sound_note("[BLANK_AUDIO]"));
		assert!(is_sound_note("(wind blowing)"));
		assert!(!is_sound_note("(one) and (two)"));
		assert!(!is_sound_note("said [aside]"));
	}
}
