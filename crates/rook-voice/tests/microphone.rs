//! The microphone's lock, tested in a process of its own.
//! A program that another test starts holds a copy of the open lock until it
//! runs, so next to such tests a dropped claim can look held. Start none here.

use rook_voice::Recognizer;

#[test]
fn only_one_recording_can_hold_the_microphone() {
	let root = tempfile::tempdir().unwrap();
	for file in ["whisper-cli", "ggml-base.bin"] {
		std::fs::write(root.path().join(file), "").unwrap();
	}
	let recognizer = Recognizer::at(root.path()).unwrap();
	let held = recognizer.claim_microphone().unwrap();
	assert!(recognizer.claim_microphone().is_err());
	drop(held);
	assert!(recognizer.claim_microphone().is_ok());
}
