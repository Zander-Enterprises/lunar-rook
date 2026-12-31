//! A turn's media files, as the phone asks the bridge for them (ADR 0185).

use serde::{Deserialize, Serialize};

/// The largest file the bridge sends to a phone.
pub const PHONE_MEDIA_MAX_BYTES: u64 = 16 * 1_000_000;

/// How much of a file one call carries, so a reply fits the relay's timeout.
pub const PHONE_MEDIA_CHUNK_BYTES: usize = 256 * 1_000;

/// Mirrors `KINDS` in `src/lib/turnMedia.ts`.
const PHONE_MEDIA_EXTENSIONS: &[&str] = &[
	"png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp", "mp4", "m4v", "webm", "mov", "mp3", "wav", "ogg", "oga",
	"opus", "m4a", "flac",
];

/// Whether the path names a picture, video or sound.
pub fn is_media_path(path: &str) -> bool {
	path
		.rsplit_once('.')
		.is_some_and(|(_, extension)| PHONE_MEDIA_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Reply of `workspace_media_stat`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MediaStat {
	/// `path` is absolute, with links resolved.
	File {
		path: String,
		modified_ms: i64,
		size: u64,
	},
	Missing,
	Outside,
}

/// Reply of `workspace_media_read`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaChunk {
	/// Size of the whole file.
	pub size: u64,
	pub modified_ms: i64,
	/// Base64 of the bytes at the asked offset; `None` when the file is too large to send.
	pub data: Option<String>,
}
