//! Microphone capture and local transcription for every chat box's mic (ADR 0182), with
//! words while the owner speaks (ADR 0209).
use std::time::Duration;

use moon_protocol::voice::LiveWords;
use moon_protocol::MoonError;
use rook_voice::{Live, Recognizer};
use tauri::ipc::Channel;
use tokio::process::{Child, Command};
use tokio::sync::{oneshot, Mutex};

/// 16 kHz mono 16-bit: what Whisper consumes, and small (32 kB/s).
const SAMPLE_RATE: &str = "16000";

/// A recorder that quits within this has no microphone to read.
const STARTUP: Duration = Duration::from_millis(200);

const NO_MICROPHONE: &str = "No sound reached Rook. Check that a microphone is connected.";

struct Recording {
	child: Child,
	/// Removes the recording when dropped.
	_dir: tempfile::TempDir,
	live: Live,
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
	/// Record with the first of `programs` that is installed, and `show` the words heard so far.
	async fn start<F, P>(
		&self,
		recognizer: Recognizer,
		show: impl Fn(LiveWords) + Send + Sync + 'static,
		programs: F,
	) -> Result<(), String>
	where
		F: FnOnce(&str) -> P,
		P: IntoIterator<Item = (&'static str, Vec<String>)>,
	{
		let dir = tempfile::Builder::new()
			.prefix("rook-voice-")
			.tempdir()
			.map_err(|err| format!("Could not create a recording directory: {err}"))?;
		let recording = dir.path().join("input.wav");
		let programs: Vec<_> = programs(&recording.to_string_lossy()).into_iter().collect();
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
			_dir: dir,
			live: Live::follow(recognizer, recording, show),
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
			recording.live.halt().await;
			let _ = recording.child.kill().await;
		}
	}
}

impl Recording {
	async fn transcribe(mut self) -> Result<String, String> {
		// Before anything can drop the folder: nothing may still write in it then.
		self.live.halt().await;
		// A recorder that quit by itself lost the microphone.
		let quit = !matches!(self.child.try_wait(), Ok(None));
		finish(&mut self.child).await;
		if quit {
			return Err(NO_MICROPHONE.into());
		}
		self.live.finish().await?.ok_or_else(|| NO_MICROPHONE.into())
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

/// Start recording from the default input; `words` gets everything heard so far, at each change.
#[tauri::command]
pub async fn voice_start(voice: tauri::State<'_, Voice>, words: Channel<LiveWords>) -> Result<(), MoonError> {
	let recognizer = Recognizer::local().map_err(MoonError::internal)?;
	let show = move |heard: LiveWords| {
		if let Err(err) = words.send(heard) {
			tracing::warn!(%err, "could not show dictated words");
		}
	};
	voice
		.start(recognizer, show, recorders)
		.await
		.map_err(MoonError::internal)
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

	/// Leaves the passes made while recording without words.
	#[cfg(target_os = "linux")]
	const QUICK_IS_SILENT: &str = r#"case "$*" in *-ac*) exit 0;; esac; "#;

	#[cfg(target_os = "linux")]
	const NOTE_AND_HANG: &str = r#"echo $$ > "$(dirname "$0")/pid"; exec sleep 60"#;

	/// Stand-ins for the recorder and the recognizer, in a throwaway folder.
	#[cfg(target_os = "linux")]
	struct StandIn(tempfile::TempDir);

	#[cfg(target_os = "linux")]
	impl StandIn {
		/// `recognize` is the body of the stand-in `whisper-cli`.
		fn new(recognize: &str) -> Self {
			let root = tempfile::tempdir().unwrap();
			std::fs::write(
				root.path().join("speech.wav"),
				wav(&[3000, -2500, 4000, -3500].repeat(4000)),
			)
			.unwrap();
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
			self.start_showing(voice, |_| {}).await
		}

		async fn start_showing(
			&self,
			voice: &Voice,
			show: impl Fn(LiveWords) + Send + Sync + 'static,
		) -> Result<(), String> {
			let root = self.0.path().to_path_buf();
			let recognizer = Recognizer::at(&root).unwrap();
			voice
				.start(recognizer, show, move |path: &str| {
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
	async fn words_are_shown_while_recording() {
		let stand_in = StandIn::new("echo one two");
		let voice = Voice::default();
		let (heard, mut shown) = tokio::sync::mpsc::unbounded_channel();
		let show = move |words| {
			let _ = heard.send(words);
		};
		stand_in.start_showing(&voice, show).await.unwrap();
		let words = tokio::time::timeout(Duration::from_secs(5), shown.recv()).await;
		assert_eq!(words.unwrap().unwrap().tail, "one two");
		voice.cancel().await;
		assert!(!stand_in.recording_path().parent().unwrap().exists());
		assert!(shown.recv().await.is_none());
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
		let stand_in = StandIn::new(&format!("{QUICK_IS_SILENT}{NOTE_AND_HANG}"));
		let voice = std::sync::Arc::new(Voice::default());
		stand_in.start(&voice).await.unwrap();
		let stopping = tauri::async_runtime::spawn({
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
			.start(recognizer, |_| {}, |_: &str| [("false", Vec::new())])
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
