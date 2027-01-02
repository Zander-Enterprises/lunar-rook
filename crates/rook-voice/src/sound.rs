//! Reads a WAV that is still being written, and finds where speech pauses.
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::Path;

/// 16 kHz mono 16-bit: what Whisper consumes, and small (32 kB/s).
pub const SAMPLE_RATE: usize = 16_000;

/// Loudness is judged per tenth of a second.
pub const FRAME: usize = SAMPLE_RATE / 10;

/// Below this RMS (16-bit scale, about -50 dBFS) sound is silence:
/// Whisper invents text ("Thank you.") for empty audio.
const SILENCE_RMS: f64 = 100.0;

/// Sound this much weaker than sustained speech is the room, not a voice.
const ROOM: f64 = 0.1;

/// From here on sound always counts as speech, however loud something else was.
const SURELY_SPEECH: f64 = 400.0;

/// The header is far smaller than this.
const HEADER: u64 = 4096;

/// The samples from `start` on; none while the recorder has yet to write.
pub fn read_samples(wav: &Path, start: usize) -> Result<Vec<i16>, String> {
	let failed = |err: std::io::Error| format!("Could not read the recording: {err}");
	let mut file = match File::open(wav) {
		Ok(file) => file,
		Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
		Err(err) => return Err(failed(err)),
	};
	let mut header = Vec::new();
	file.by_ref().take(HEADER).read_to_end(&mut header).map_err(failed)?;
	let Some(body) = body_start(&header) else {
		return Ok(Vec::new());
	};
	file.seek(SeekFrom::Start((body + start * 2) as u64)).map_err(failed)?;
	let mut bytes = Vec::new();
	file.read_to_end(&mut bytes).map_err(failed)?;
	let (samples, _) = bytes.as_chunks::<2>();
	Ok(samples.iter().map(|pair| i16::from_le_bytes(*pair)).collect())
}

/// Where the samples begin. Their size is ignored: a recorder fills it in when it stops.
fn body_start(header: &[u8]) -> Option<usize> {
	if header.len() < 12 || &header[0..4] != b"RIFF" || &header[8..12] != b"WAVE" {
		return None;
	}
	let mut at = 12;
	while at + 8 <= header.len() {
		if &header[at..at + 4] == b"data" {
			return Some(at + 8);
		}
		let size = u32::from_le_bytes(header[at + 4..at + 8].try_into().ok()?) as usize;
		at = (at + 8).saturating_add(size + size % 2);
	}
	None
}

/// Writes samples as a complete WAV.
pub fn write_wav(path: &Path, samples: &[i16]) -> Result<(), String> {
	let size = (samples.len() * 2) as u32;
	let mut out = Vec::with_capacity(44 + samples.len() * 2);
	out.extend_from_slice(b"RIFF");
	out.extend_from_slice(&(36 + size).to_le_bytes());
	out.extend_from_slice(b"WAVEfmt ");
	out.extend_from_slice(&16u32.to_le_bytes());
	out.extend_from_slice(&[1, 0, 1, 0]);
	out.extend_from_slice(&(SAMPLE_RATE as u32).to_le_bytes());
	out.extend_from_slice(&(SAMPLE_RATE as u32 * 2).to_le_bytes());
	out.extend_from_slice(&[2, 0, 16, 0]);
	out.extend_from_slice(b"data");
	out.extend_from_slice(&size.to_le_bytes());
	for sample in samples {
		out.extend_from_slice(&sample.to_le_bytes());
	}
	std::fs::write(path, out).map_err(|err| format!("Could not write the recording: {err}"))
}

/// The RMS of each frame.
pub fn loudness(samples: &[i16]) -> Vec<f64> {
	samples
		.chunks(FRAME)
		.map(|frame| {
			let sum: f64 = frame.iter().map(|sample| f64::from(*sample).powi(2)).sum();
			(sum / frame.len() as f64).sqrt()
		})
		.collect()
}

/// How loud the sound stays for three frames in a row, so that a knock does not count.
pub fn sustained(frames: &[f64]) -> f64 {
	let quietest = |run: &[f64]| run.iter().copied().fold(f64::INFINITY, f64::min);
	frames.windows(3).map(quietest).fold(0.0, f64::max)
}

/// Under what loudness a frame is a pause, given the loudest sustained sound of the recording.
pub fn pause_level(loudest: f64) -> f64 {
	(loudest * ROOM).clamp(SILENCE_RMS, SURELY_SPEECH)
}

/// Whether someone speaks: two loud frames in a row, since one can be a click.
pub fn has_speech(frames: &[f64], level: f64) -> bool {
	frames.windows(2).any(|pair| pair.iter().all(|frame| *frame >= level))
}

/// A silence of this many frames ends whatever was said before it.
const LONG_PAUSE: usize = 20;

/// Frames kept after the last word, so that its end is not clipped.
const MARGIN: usize = 5;

/// A piece of fewer frames gives Whisper too little to go on.
const SHORTEST: usize = 80;

/// A pause between two parts of a sentence, in frames.
const SHORT_PAUSE: usize = 5;

/// A quick pass must fit its halved context, with room to spare.
const LONGEST: usize = 120;

/// The frame up to which the words can be settled, if there is one yet.
pub fn settle_at(frames: &[f64], level: f64) -> Option<usize> {
	let last_word = frames.iter().rposition(|frame| *frame >= level)?;
	if frames.len() - last_word > LONG_PAUSE {
		return Some(last_word + 1 + MARGIN);
	}
	let pause = frames
		.get(SHORTEST..)?
		.windows(SHORT_PAUSE)
		.rposition(|run| run.iter().all(|frame| *frame < level));
	if let Some(at) = pause {
		return Some(SHORTEST + at + SHORT_PAUSE / 2);
	}
	if frames.len() < LONGEST {
		return None;
	}
	// No pause: cut at the quietest moment, which is most likely between words.
	let pairs = frames[LONGEST / 2..LONGEST].windows(2).map(|pair| pair[0] + pair[1]);
	let (at, _) = pairs.enumerate().min_by(|(_, one), (_, other)| one.total_cmp(other))?;
	Some(LONGEST / 2 + at + 1)
}

#[cfg(test)]
mod tests {
	use super::*;

	const LOUD: f64 = 3000.0;
	const LEVEL: f64 = 300.0;

	fn frames(parts: &[(f64, usize)]) -> Vec<f64> {
		parts.iter().flat_map(|(level, count)| vec![*level; *count]).collect()
	}

	#[test]
	fn a_recording_still_being_written_is_read_from_any_sample() {
		let dir = tempfile::tempdir().unwrap();
		let wav = dir.path().join("input.wav");
		assert!(read_samples(&wav, 0).unwrap().is_empty());
		write_wav(&wav, &[1, 2, 3, 4]).unwrap();
		// A recorder that has not stopped leaves the sizes at zero, and may be halfway a sample.
		let mut bytes = std::fs::read(&wav).unwrap();
		bytes[4..8].fill(0);
		bytes[40..44].fill(0);
		bytes.push(9);
		std::fs::write(&wav, bytes).unwrap();
		assert_eq!(read_samples(&wav, 0).unwrap(), [1, 2, 3, 4]);
		assert_eq!(read_samples(&wav, 3).unwrap(), [4]);
		assert!(read_samples(&wav, 9).unwrap().is_empty());
		std::fs::write(&wav, "not a wav at all").unwrap();
		assert!(read_samples(&wav, 0).unwrap().is_empty());
	}

	#[test]
	fn speech_is_told_from_silence_a_click_and_the_room() {
		let quiet = loudness(&[3, -2, 5, 0, -4].repeat(FRAME));
		assert!(!has_speech(&quiet, pause_level(0.0)));
		let speech = loudness(&[3000, -2500, 4000, -3500].repeat(FRAME));
		assert!(has_speech(&speech, pause_level(0.0)));
		assert!(!has_speech(&frames(&[(0.0, 5), (LOUD, 1), (0.0, 5)]), LEVEL));
		assert!(!has_speech(&frames(&[(200.0, 30)]), pause_level(LOUD)));
	}

	#[test]
	fn a_loud_noise_does_not_turn_soft_speech_into_silence() {
		let soft = frames(&[(600.0, 20), (9000.0, 1), (600.0, 20)]);
		assert!(has_speech(&soft, pause_level(sustained(&soft))));
		let noise = frames(&[(20_000.0, 10), (600.0, 20)]);
		assert!(has_speech(&noise[10..], pause_level(sustained(&noise))));
	}

	#[test]
	fn words_settle_at_a_pause_once_there_are_enough() {
		assert_eq!(settle_at(&frames(&[(LOUD, 70), (0.0, 6), (LOUD, 3)]), LEVEL), None);
		let at = settle_at(&frames(&[(LOUD, 90), (0.0, 6), (LOUD, 10)]), LEVEL).unwrap();
		assert!((90..96).contains(&at), "{at}");
		assert_eq!(settle_at(&frames(&[(0.0, 90)]), LEVEL), None);
	}

	#[test]
	fn a_long_silence_settles_even_one_word() {
		assert_eq!(settle_at(&frames(&[(LOUD, 4), (0.0, 19)]), LEVEL), None);
		assert_eq!(settle_at(&frames(&[(LOUD, 4), (0.0, 20)]), LEVEL), Some(9));
	}

	#[test]
	fn speech_without_a_pause_is_cut_at_its_quietest_moment() {
		assert_eq!(settle_at(&frames(&[(LOUD, 119)]), LEVEL), None);
		let speech = frames(&[(LOUD, 80), (900.0, 2), (LOUD, 60)]);
		assert_eq!(settle_at(&speech, LEVEL), Some(81));
	}
}
