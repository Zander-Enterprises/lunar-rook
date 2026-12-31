//! Lets a paired phone look at and fetch a turn's media, inside one bound folder (ADR 0185).

use std::sync::Arc;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use camino::Utf8Path;
use moon_core::workspace::WorkspaceFolderEntry;
use moon_core::WorkspaceRegistry;
use moon_protocol::fs::EntryKind;
use moon_protocol::media::{is_media_path, MediaChunk, MediaStat, PHONE_MEDIA_CHUNK_BYTES, PHONE_MEDIA_MAX_BYTES};
use moon_protocol::MoonError;

/// What a path in `folder` leads to.
pub async fn stat(workspaces: &WorkspaceRegistry, folder: &str, path: &str) -> Result<MediaStat, String> {
	let entry = bound_folder(workspaces, folder).await?;
	Ok(locate(&entry, path).await)
}

/// One chunk of a media file, starting at `offset`.
pub async fn read(workspaces: &WorkspaceRegistry, folder: &str, path: &str, offset: u64) -> Result<MediaChunk, String> {
	let entry = bound_folder(workspaces, folder).await?;
	let (path, modified_ms, size) = match locate(&entry, path).await {
		MediaStat::File {
			path,
			modified_ms,
			size,
		} => (path, modified_ms, size),
		MediaStat::Missing => return Err("this file is missing".into()),
		MediaStat::Outside => return Err("this file is outside the project".into()),
	};
	if size > PHONE_MEDIA_MAX_BYTES {
		return Ok(MediaChunk {
			size,
			modified_ms,
			data: None,
		});
	}
	let bytes = entry
		.host
		.read_file_range(Utf8Path::new(&path), offset, PHONE_MEDIA_CHUNK_BYTES)
		.await
		.map_err(|err| err.to_string())?;
	Ok(MediaChunk {
		size,
		modified_ms,
		data: Some(B64.encode(bytes)),
	})
}

async fn bound_folder(workspaces: &WorkspaceRegistry, folder: &str) -> Result<Arc<WorkspaceFolderEntry>, String> {
	workspaces
		.folder_for_path(folder)
		.await
		.ok_or_else(|| format!("no bound folder at `{folder}`"))
}

/// The host resolves `..` and links, and refuses what ends up outside the folder.
async fn locate(entry: &WorkspaceFolderEntry, path: &str) -> MediaStat {
	if !is_media_path(path) {
		return MediaStat::Missing;
	}
	let absolute = match entry.host.absolute_path(Utf8Path::new(path)).await {
		Ok(absolute) => absolute,
		Err(MoonError::PermissionDenied(_)) => return MediaStat::Outside,
		Err(_) if names_outside(&entry.folder.path, path) => return MediaStat::Outside,
		Err(_) => return MediaStat::Missing,
	};
	// A link with a media name must not serve some other kind of file.
	if !is_media_path(&absolute) {
		return MediaStat::Missing;
	}
	match entry.host.stat(Utf8Path::new(&absolute)).await {
		Ok(found) if found.kind == EntryKind::File => MediaStat::File {
			path: absolute,
			modified_ms: found.mtime_ms.unwrap_or(0),
			size: found.size,
		},
		_ => MediaStat::Missing,
	}
}

/// An absolute path that doesn't start in the folder.
fn names_outside(folder: &str, path: &str) -> bool {
	let path = Utf8Path::new(path);
	path.is_absolute() && !path.starts_with(folder)
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A workspace with one folder, and room beside it for files outside.
	struct Fixture {
		scratch: std::path::PathBuf,
		folder: String,
		workspaces: WorkspaceRegistry,
	}

	impl Fixture {
		async fn new() -> Self {
			let scratch = std::env::temp_dir().join(format!("moon-remote-media-{}", uuid::Uuid::new_v4().simple()));
			std::fs::create_dir_all(scratch.join("project")).unwrap();
			let workspaces = WorkspaceRegistry::new("media-test".to_owned());
			let project = camino::Utf8PathBuf::from_path_buf(scratch.join("project")).unwrap();
			let entry = workspaces.add_folder(project).await.unwrap();
			Self {
				folder: entry.folder.path.clone(),
				scratch,
				workspaces,
			}
		}

		fn write(&self, relative: &str, bytes: &[u8]) {
			std::fs::write(self.scratch.join(relative), bytes).unwrap();
		}

		async fn stat(&self, path: &str) -> MediaStat {
			stat(&self.workspaces, &self.folder, path).await.unwrap()
		}

		async fn read(&self, path: &str, offset: u64) -> Result<MediaChunk, String> {
			read(&self.workspaces, &self.folder, path, offset).await
		}
	}

	impl Drop for Fixture {
		fn drop(&mut self) {
			let _ = std::fs::remove_dir_all(&self.scratch);
		}
	}

	#[tokio::test]
	async fn a_file_inside_the_folder_is_read_in_chunks() {
		let fixture = Fixture::new().await;
		let bytes = vec![7u8; PHONE_MEDIA_CHUNK_BYTES + 3];
		fixture.write("project/shot.png", &bytes);

		assert!(matches!(fixture.stat("shot.png").await, MediaStat::File { size, .. } if size == bytes.len() as u64));
		let first = fixture.read("shot.png", 0).await.unwrap();
		let rest = fixture.read("shot.png", PHONE_MEDIA_CHUNK_BYTES as u64).await.unwrap();
		let mut joined = B64.decode(first.data.unwrap()).unwrap();
		joined.extend(B64.decode(rest.data.unwrap()).unwrap());
		assert_eq!(joined, bytes);
	}

	#[tokio::test]
	async fn a_path_that_climbs_out_is_refused() {
		let fixture = Fixture::new().await;
		fixture.write("secret.png", b"x");

		assert_eq!(fixture.stat("../secret.png").await, MediaStat::Outside);
		assert!(fixture.read("../secret.png", 0).await.is_err());
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn a_link_that_leads_out_or_to_another_kind_is_refused() {
		let fixture = Fixture::new().await;
		fixture.write("secret.png", b"x");
		fixture.write("project/notes.txt", b"x");
		let project = fixture.scratch.join("project");
		std::os::unix::fs::symlink(fixture.scratch.join("secret.png"), project.join("out.png")).unwrap();
		std::os::unix::fs::symlink(project.join("notes.txt"), project.join("notes.png")).unwrap();

		assert_eq!(fixture.stat("out.png").await, MediaStat::Outside);
		assert!(fixture.read("out.png", 0).await.is_err());
		assert_eq!(fixture.stat("notes.png").await, MediaStat::Missing);
		assert!(fixture.read("notes.txt", 0).await.is_err());
	}

	#[tokio::test]
	async fn a_missing_file_and_an_unbound_folder_are_refused() {
		let fixture = Fixture::new().await;

		assert_eq!(fixture.stat("gone.png").await, MediaStat::Missing);
		assert!(fixture.read("gone.png", 0).await.is_err());
		let elsewhere = fixture.scratch.to_string_lossy().into_owned();
		assert!(stat(&fixture.workspaces, &elsewhere, "secret.png").await.is_err());
	}

	#[tokio::test]
	async fn a_file_over_the_cap_sends_no_bytes() {
		let fixture = Fixture::new().await;
		let file = std::fs::File::create(fixture.scratch.join("project/long.mp4")).unwrap();
		file.set_len(PHONE_MEDIA_MAX_BYTES + 1).unwrap();

		let chunk = fixture.read("long.mp4", 0).await.unwrap();
		assert_eq!(chunk.size, PHONE_MEDIA_MAX_BYTES + 1);
		assert_eq!(chunk.data, None);
	}
}
