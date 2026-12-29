//! Only a local file and a local executable are involved in transcription.
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Recognizer {
	binary: PathBuf,
	model: PathBuf,
}

impl Recognizer {
	pub fn local() -> Result<Self, String> {
		let root = dirs::data_local_dir()
			.ok_or("Cannot find the local data directory")?
			.join("rook-voice");
		let binary = root.join("whisper-cli");
		let model = root.join("ggml-base.bin");
		if !binary.is_file() || !model.is_file() {
			return Err("Local speech recognition needs setup. Run bash scripts/setup-rook-voice.sh in Rook.".into());
		}
		Ok(Self { binary, model })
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
	#[tokio::test]
	async fn a_missing_or_failed_recognizer_never_returns_a_transcript() {
		for path in ["/bin/false", "/nonexistent/whisper-cli"] {
			let recognizer = Recognizer {
				binary: path.into(),
				model: "missing".into(),
			};
			assert!(recognizer.transcribe(Path::new("sample.wav")).await.is_err());
		}
	}
}
