//! Microphone capture and local transcription for every chat box's mic (ADR 0182).
use std::time::Duration;

use moon_protocol::MoonError;
use rook_voice::Recognizer;
use tokio::process::{Child, Command};
use tokio::sync::{oneshot, Mutex};

/// 16 kHz mono 16-bit: what Whisper consumes, and small (32 kB/s).
const SAMPLE_RATE: &str = "16000";

/// Below this RMS (16-bit scale, about -50 dBFS) the clip is treated
/// as silence: Whisper invents text ("Thank you.") for empty audio.
const SILENCE_RMS: f64 = 100.0;

/// A recorder that quits within this has no microphone to read.
const STARTUP: Duration = Duration::from_millis(200);

const NO_MICROPHONE: &str = "No sound reached Rook. Check that a microphone is connected.";

struct Recording {
	child: Child,
	dir: tempfile::TempDir,
	recognizer: Recognizer,
	_microphone: std::fs::File,
}

#[derive(Default)]
enum Slot {
	#[default]
	Idle,
	Recording(Box<Recording>),
	/// Holds the way to abandon the transcription; `None` once used.
	Transcribing(Option<oneshot::Sender<()>>),
}

#[derive(Default)]
pub struct Voice {
	slot: Mutex<Slot>,
}

fn recorders(path: &str) -> [(&'static str, Vec<String>); 2] {
	[
		(
			"pw-record",
			vec![
				"--rate".into(),
				SAMPLE_RATE.into(),
				"--channels".into(),
				"1".into(),
				"--format".into(),
				"s16".into(),
				path.into(),
			],
		),
		(
			"arecord",
			vec![
				"-q".into(),
				"-f".into(),
				"S16_LE".into(),
				"-r".into(),
				SAMPLE_RATE.into(),
				"-c".into(),
				"1".into(),
				"-t".into(),
				"wav".into(),
				path.into(),
			],
		),
	]
}

impl Voice {
	/// Record with the first of `programs` that is installed.
	async fn start<F, P>(&self, recognizer: Recognizer, programs: F) -> Result<(), String>
	where
		F: FnOnce(&str) -> P,
		P: IntoIterator<Item = (&'static str, Vec<String>)>,
	{
		let dir = tempfile::Builder::new()
			.prefix("rook-voice-")
			.tempdir()
			.map_err(|err| format!("Could not create a recording directory: {err}"))?;
		let programs: Vec<_> = programs(&dir.path().join("input.wav").to_string_lossy())
			.into_iter()
			.collect();
		let mut slot = self.slot.lock().await;
		if !matches!(*slot, Slot::Idle) {
			return Err("Already recording.".into());
		}
		let microphone = recognizer.claim_microphone()?;
		let mut child = spawn_recorder(programs)?;
		if tokio::time::timeout(STARTUP, child.wait()).await.is_ok() {
			return Err(NO_MICROPHONE.into());
		}
		*slot = Slot::Recording(Box::new(Recording {
			child,
			dir,
			recognizer,
			_microphone: microphone,
		}));
		Ok(())
	}

	/// The words said, or an empty string for silence or a cancel.
	async fn stop(&self) -> Result<String, String> {
		let (cancel, cancelled) = oneshot::channel();
		let recording = {
			let mut slot = self.slot.lock().await;
			match std::mem::replace(&mut *slot, Slot::Transcribing(Some(cancel))) {
				Slot::Recording(recording) => recording,
				other => {
					*slot = other;
					return Err("Not recording.".into());
				}
			}
		};
		// Dropping the transcription kills its processes and removes the recording.
		let words = tokio::select! {
			_ = cancelled => Ok(String::new()),
			words = recording.transcribe() => words,
		};
		*self.slot.lock().await = Slot::Idle;
		words
	}

	/// Drop a recording or its transcription.
	async fn cancel(&self) {
		let mut slot = self.slot.lock().await;
		if let Slot::Transcribing(cancel) = &mut *slot {
			if let Some(cancel) = cancel.take() {
				let _ = cancel.send(());
			}
			return;
		}
		if let Slot::Recording(mut recording) = std::mem::take(&mut *slot) {
			let _ = recording.child.kill().await;
		}
	}
}

impl Recording {
	async fn transcribe(mut self) -> Result<String, String> {
		// A recorder that quit by itself lost the microphone.
		let quit = !matches!(self.child.try_wait(), Ok(None));
		finish(&mut self.child).await;
		let path = self.dir.path().join("input.wav");
		let bytes = tokio::fs::read(&path).await.unwrap_or_default();
		match wav_rms(&bytes) {
			Some(rms) if !quit && rms < SILENCE_RMS => Ok(String::new()),
			Some(_) if !quit => self.recognizer.transcribe(&path).await,
			_ => Err(NO_MICROPHONE.into()),
		}
	}
}

fn spawn_recorder(programs: Vec<(&'static str, Vec<String>)>) -> Result<Child, String> {
	for (program, args) in programs {
		match Command::new(program).args(&args).kill_on_drop(true).spawn() {
			Ok(child) => return Ok(child),
			Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
			Err(err) => return Err(format!("Could not start {program}: {err}")),
		}
	}
	Err("No recorder found: install PipeWire (pw-record) or alsa-utils (arecord).".into())
}

/// Start recording from the default input.
#[tauri::command]
pub async fn voice_start(voice: tauri::State<'_, Voice>) -> Result<(), MoonError> {
	let recognizer = Recognizer::local().map_err(MoonError::internal)?;
	voice.start(recognizer, recorders).await.map_err(MoonError::internal)
}

/// Stop recording and transcribe it on this PC.
#[tauri::command]
pub async fn voice_stop(voice: tauri::State<'_, Voice>) -> Result<String, MoonError> {
	voice.stop().await.map_err(MoonError::internal)
}

#[tauri::command]
pub async fn voice_cancel(voice: tauri::State<'_, Voice>) -> Result<(), MoonError> {
	voice.cancel().await;
	Ok(())
}

/// SIGINT lets the recorder finalise the WAV header; kill it if it
/// doesn't exit promptly.
async fn finish(child: &mut Child) {
	#[cfg(unix)]
	if let Some(pid) = child.id().and_then(|pid| i32::try_from(pid).ok()) {
		// SAFETY: plain signal delivery to our own child.
		unsafe {
			libc::kill(pid, libc::SIGINT);
		}
	}
	if tokio::time::timeout(Duration::from_secs(3), child.wait())
		.await
		.is_err()
	{
		let _ = child.kill().await;
	}
}

/// RMS of a 16-bit PCM WAV's samples; `None` when it isn't one or holds none.
fn wav_rms(bytes: &[u8]) -> Option<f64> {
	if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
		return None;
	}
	let mut at = 12;
	while at + 8 <= bytes.len() {
		let id = &bytes[at..at + 4];
		let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
		let body = at + 8;
		if id == b"data" {
			// Recorders stopped mid-stream may leave the size unset.
			let end = body.saturating_add(size).min(bytes.len());
			let samples = bytes[body..end]
				.as_chunks::<2>()
				.0
				.iter()
				.map(|pair| f64::from(i16::from_le_bytes(*pair)));
			let (sum, count) = samples.fold((0.0, 0usize), |(sum, count), s| (sum + s * s, count + 1));
			if count == 0 {
				return None;
			}
			return Some((sum / count as f64).sqrt());
		}
		at = body.saturating_add(size + size % 2);
	}
	None
}

#[cfg(test)]
mod tests {
	use super::*;

	fn wav(samples: &[i16]) -> Vec<u8> {
		let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
		let mut out = Vec::new();
		out.extend_from_slice(b"RIFF");
		out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
		out.extend_from_slice(b"WAVEfmt ");
		out.extend_from_slice(&16u32.to_le_bytes());
		out.extend_from_slice(&[1, 0, 1, 0]);
		out.extend_from_slice(&16000u32.to_le_bytes());
		out.extend_from_slice(&32000u32.to_le_bytes());
		out.extend_from_slice(&[2, 0, 16, 0]);
		out.extend_from_slice(b"data");
		out.extend_from_slice(&(data.len() as u32).to_le_bytes());
		out.extend_from_slice(&data);
		out
	}

	#[test]
	fn rms_tells_speech_from_silence() {
		let quiet = wav(&[3, -2, 5, 0, -4]);
		let loud = wav(&[3000, -2500, 4000, -3500]);
		assert!(wav_rms(&quiet).unwrap() < SILENCE_RMS);
		assert!(wav_rms(&loud).unwrap() > SILENCE_RMS);
		assert_eq!(wav_rms(b"not a wav"), None);
		assert_eq!(wav_rms(&wav(&[])), None);
	}

	/// Stand-ins for the recorder and the recognizer, in a throwaway folder.
	#[cfg(target_os = "linux")]
	struct StandIn(tempfile::TempDir);

	#[cfg(target_os = "linux")]
	impl StandIn {
		/// `recognize` is the body of the stand-in `whisper-cli`.
		fn new(recognize: &str) -> Self {
			let root = tempfile::tempdir().unwrap();
			std::fs::write(root.path().join("speech.wav"), wav(&[3000, -2500, 4000, -3500])).unwrap();
			std::fs::write(root.path().join("ggml-base.bin"), "stand-in").unwrap();
			// Written by a child process, so no parallel test can hold it open for writing (ETXTBSY).
			let status = std::process::Command::new("sh")
				.args(["-c", "printf '#!/bin/sh\n%s\n' \"$0\" > \"$1\" && chmod 700 \"$1\""])
				.arg(recognize)
				.arg(root.path().join("whisper-cli"))
				.status()
				.unwrap();
			assert!(status.success());
			Self(root)
		}

		/// Writes the sample, notes where, then records until stopped.
		async fn start(&self, voice: &Voice) -> Result<(), String> {
			let root = self.0.path().to_path_buf();
			let recognizer = Recognizer::at(&root).unwrap();
			voice
				.start(recognizer, move |path: &str| {
					let script = r#"cp "$0" "$1"; echo "$1" > "$2"; exec sleep 60"#;
					let args = vec![
						"-c".into(),
						script.into(),
						root.join("speech.wav").to_string_lossy().into_owned(),
						path.into(),
						root.join("recorded").to_string_lossy().into_owned(),
					];
					[("sh", args)]
				})
				.await
		}

		fn recording_path(&self) -> std::path::PathBuf {
			let noted = std::fs::read_to_string(self.0.path().join("recorded")).unwrap();
			noted.trim().into()
		}
	}

	#[cfg(target_os = "linux")]
	#[tokio::test]
	async fn a_recording_is_transcribed_and_removed() {
		let stand_in = StandIn::new("echo one two");
		let voice = Voice::default();
		stand_in.start(&voice).await.unwrap();
		assert_eq!(voice.stop().await.unwrap(), "one two");
		assert!(!stand_in.recording_path().exists());
	}

	#[cfg(target_os = "linux")]
	#[tokio::test]
	async fn cancel_while_recording_removes_the_recording() {
		let stand_in = StandIn::new("echo one two");
		let voice = Voice::default();
		stand_in.start(&voice).await.unwrap();
		voice.cancel().await;
		assert!(!stand_in.recording_path().exists());
		assert!(voice.stop().await.is_err());
		stand_in.start(&voice).await.unwrap();
		voice.cancel().await;
	}

	#[cfg(target_os = "linux")]
	#[tokio::test]
	async fn cancel_while_transcribing_stops_the_program() {
		let stand_in = StandIn::new(r#"echo $$ > "$(dirname "$0")/pid"; exec sleep 60"#);
		let voice = std::sync::Arc::new(Voice::default());
		stand_in.start(&voice).await.unwrap();
		let stopping = tokio::spawn({
			let voice = voice.clone();
			async move { voice.stop().await }
		});
		let pid_file = stand_in.0.path().join("pid");
		let pid = wait_for(|| {
			std::fs::read_to_string(&pid_file)
				.ok()
				.filter(|pid| pid.ends_with('\n'))
		})
		.await;
		voice.cancel().await;
		assert_eq!(stopping.await.unwrap().unwrap(), "");
		assert!(!stand_in.recording_path().exists());
		// Gone, or a zombie the runtime has yet to reap.
		let stat = format!("/proc/{}/stat", pid.trim());
		wait_for(|| {
			let running = std::fs::read_to_string(&stat).is_ok_and(|stat| !stat.contains(") Z "));
			(!running).then_some(())
		})
		.await;
	}

	#[cfg(target_os = "linux")]
	#[tokio::test]
	async fn a_recorder_that_quits_at_once_names_the_microphone() {
		let stand_in = StandIn::new("echo one two");
		let voice = Voice::default();
		let recognizer = Recognizer::at(stand_in.0.path()).unwrap();
		let error = voice
			.start(recognizer, |_: &str| [("false", Vec::new())])
			.await
			.unwrap_err();
		assert_eq!(error, NO_MICROPHONE);
	}

	#[cfg(target_os = "linux")]
	async fn wait_for<T>(mut ready: impl FnMut() -> Option<T>) -> T {
		for _ in 0..500 {
			if let Some(value) = ready() {
				return value;
			}
			tokio::time::sleep(Duration::from_millis(10)).await;
		}
		panic!("timed out waiting for the stand-in");
	}
}
