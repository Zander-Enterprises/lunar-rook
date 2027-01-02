//! Writes a small record beside a project's chats, whole or not at all.

use camino::Utf8Path;
use serde::Serialize;

pub(super) async fn write(path: &Utf8Path, value: &impl Serialize) -> Result<(), String> {
	let text = serde_json::to_string(value).map_err(|err| err.to_string())?;
	if let Some(dir) = path.parent() {
		tokio::fs::create_dir_all(dir).await.map_err(|err| err.to_string())?;
	}
	let written = path.with_extension("json.new");
	tokio::fs::write(&written, text).await.map_err(|err| err.to_string())?;
	tokio::fs::rename(&written, path).await.map_err(|err| err.to_string())
}
