//! Keeps which chats the owner set aside
//! ([ADR 0210](../../../../specs/decisions/0210-setting-a-stalled-chat-aside.md)).

use moon_protocol::assistant::RookNeedKind;
use serde::{Deserialize, Serialize};

use super::*;

const FILE: &str = "set_aside.json";
/// Marks kept at most; the oldest fall off.
const MOST_MARKS: usize = 500;

/// The record of one project. Another kind of entry gets a list of its own.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct SetAside {
	/// Oldest first.
	sessions: Vec<Mark>,
}

#[derive(Serialize, Deserialize)]
struct Mark {
	id: String,
	/// When the chat was last written, as it was set aside.
	updated_at_ms: i64,
}

impl SetAside {
	/// A record that can't be read counts as empty: its chats only show again.
	pub(super) async fn read(dir: &Utf8Path) -> SetAside {
		let path = dir.join(FILE);
		let found = match tokio::fs::read_to_string(&path).await {
			Ok(text) => serde_json::from_str(&text).map_err(|err| err.to_string()),
			Err(err) if err.kind() == std::io::ErrorKind::NotFound => return SetAside::default(),
			Err(err) => Err(err.to_string()),
		};
		found.unwrap_or_else(|err| {
			tracing::warn!(error = %err, path = %path, "could not read what was set aside");
			SetAside::default()
		})
	}

	/// A mark holds until the chat is written to again.
	pub(super) fn holds(&self, id: &str, updated_at_ms: i64) -> bool {
		self
			.sessions
			.iter()
			.any(|mark| mark.id == id && mark.updated_at_ms >= updated_at_ms)
	}

	fn add(&mut self, mark: Mark) {
		self.forget(&mark.id);
		self.sessions.push(mark);
		let excess = self.sessions.len().saturating_sub(MOST_MARKS);
		self.sessions.drain(..excess);
	}

	/// True when there was a mark.
	fn forget(&mut self, id: &str) -> bool {
		let before = self.sessions.len();
		self.sessions.retain(|mark| mark.id != id);
		self.sessions.len() < before
	}

	async fn write(&self, dir: &Utf8Path) -> Result<(), String> {
		json_file::write(&dir.join(FILE), self).await
	}
}

/// Drops the mark of a chat that was deleted.
pub(super) async fn forget(state: &CoderState, dir: &Utf8Path, id: &str) {
	let _gate = state.set_aside_gate.lock().await;
	let mut record = SetAside::read(dir).await;
	if !record.forget(id) {
		return;
	}
	if let Err(err) = record.write(dir).await {
		tracing::warn!(error = %err, "could not forget that a deleted chat was set aside");
	}
}

impl CoderHandle {
	/// Sets chats of a folder aside. One that waits for an answer can't be.
	/// The chats' own files stay untouched, so that their time does not change.
	pub async fn set_aside_in(&self, folder: Option<&str>, ids: Vec<String>) -> Result<(), CoderError> {
		let (_, folder_path) = self.state.folder_session_or_active(folder).await?;
		let dir = sessions_dir(&self.state.coder_sessions_dir, &folder_path);
		let mut marks = Vec::with_capacity(ids.len());
		for id in ids {
			sessions::validate_session_id(&id)?;
			if self.has_open_card(&id).await {
				return Err(CoderError::Internal(
					"A session that waits for an answer can't be set aside.".into(),
				));
			}
			let chat = sessions::load_summary(&sessions::session_path(&dir, &id)).await?;
			marks.push(Mark {
				id,
				updated_at_ms: chat.updated_at_ms,
			});
		}
		{
			let _gate = self.state.set_aside_gate.lock().await;
			let mut record = SetAside::read(&dir).await;
			marks.into_iter().for_each(|mark| record.add(mark));
			record.write(&dir).await.map_err(CoderError::Internal)?;
		}
		let sink = FolderEventSink::new(self.state.events.clone(), folder_path.to_string(), String::new());
		sink.send(CoderEvent::SessionListChanged);
		Ok(())
	}

	/// Sets one chat aside for the queue, which offers that for a stall only.
	pub async fn set_stalled_aside_in(&self, folder: Option<&str>, id: String) -> Result<(), CoderError> {
		sessions::validate_session_id(&id)?;
		let facts = self.facts_in(folder, &HashSet::from([id.clone()])).await?;
		let need = facts
			.iter()
			.find(|facts| facts.id == id)
			.and_then(|facts| facts.need.as_ref());
		if !need.is_some_and(|need| need.kind == RookNeedKind::Stalled) {
			return Err(CoderError::Internal(
				"Only a stalled session can be set aside, and this one is not stalled now.".into(),
			));
		}
		self.set_aside_in(folder, vec![id]).await
	}

	async fn has_open_card(&self, id: &str) -> bool {
		match self.state.runtime_for_session(id).await {
			Some((rt, _)) => rt.prompts.has_pending().await,
			None => false,
		}
	}
}

#[cfg(test)]
#[path = "set_aside_tests.rs"]
mod tests;
