//! Only a local file and a local executable are involved in transcription.
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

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

	pub async fn transcribe(&self, wav: &Path) -> Result<String, String> {
		let output = tokio::process::Command::new(&self.binary)
			.arg("-m")
			.arg(&self.model)
			.args(["-nt", "-np", "-l", "auto", "-f"])
			.arg(wav)
			.kill_on_drop(true)
			.output();
		let result = tokio::time::timeout(Duration::from_secs(120), output)
			.await
			.map_err(|_| "Local transcription timed out")?
			.map_err(|e| format!("Could not run local Whisper: {e}"))?;
		if !result.status.success() {
			return Err(format!("Local Whisper failed ({})", result.status));
		}
		let text = String::from_utf8(result.stdout).map_err(|_| "Invalid local transcript")?;
		Ok(text.split_whitespace().collect::<Vec<_>>().join(" "))
	}
}

#[cfg(all(test, unix))]
mod tests {
	use super::*;

	/// A throwaway install folder, removed on drop.
	struct Root(PathBuf);

	impl Root {
		fn new(name: &str) -> Self {
			let path = std::env::temp_dir().join(format!("rook-voice-test-{name}-{}", std::process::id()));
			std::fs::create_dir_all(&path).unwrap();
			Self(path)
		}

		// Written by a child process, so no parallel test can hold it open for writing (ETXTBSY).
		fn program(&self, body: &str) {
			let status = std::process::Command::new("sh")
				.args(["-c", "printf '#!/bin/sh\n%s\n' \"$0\" > \"$1\" && chmod 700 \"$1\""])
				.arg(body)
				.arg(self.0.join("whisper-cli"))
				.status()
				.unwrap();
			assert!(status.success());
		}

		fn model(&self) {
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
		assert_eq!(recognizer.transcribe(Path::new("sample.wav")).await.unwrap(), "one two");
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
		assert!(recognizer.transcribe(Path::new("sample.wav")).await.is_err());
	}

	#[test]
	fn only_one_recording_can_hold_the_microphone() {
		let root = Root::new("claim");
		root.program("exit 0");
		root.model();
		let recognizer = Recognizer::at(&root.0).unwrap();
		let held = recognizer.claim_microphone().unwrap();
		assert!(recognizer.claim_microphone().is_err());
		drop(held);
		assert!(recognizer.claim_microphone().is_ok());
	}
}
