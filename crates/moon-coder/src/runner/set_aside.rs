//! Keeps which chats and pull requests the owner set aside
//! ([ADR 0210](../../../../specs/decisions/0210-setting-a-stalled-chat-aside.md),
//! [ADR 0211](../../../../specs/decisions/0211-pull-requests-in-the-queue.md)).

use moon_protocol::assistant::RookNeedKind;
use serde::{Deserialize, Serialize};

use super::*;

const FILE: &str = "set_aside.json";
/// Marks kept at most; the oldest fall off.
const MOST_MARKS: usize = 500;

/// The record of one project, with a list for each kind of entry.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct SetAside {
	sessions: Marks,
	pulls: Marks,
}

/// Oldest first.
#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
struct Marks(Vec<Mark>);

#[derive(Serialize, Deserialize)]
struct Mark {
	id: String,
	/// When the chat was last written, as it was set aside.
	updated_at_ms: i64,
	/// The address, of a pull request's mark.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	url: Option<String>,
}

impl Marks {
	/// The chat's mark, which holds until the chat is written to again.
	fn holding(&self, id: &str, updated_at_ms: i64) -> Option<&Mark> {
		self
			.0
			.iter()
			.find(|mark| mark.id == id && mark.updated_at_ms >= updated_at_ms)
	}

	fn add(&mut self, mark: Mark) {
		self.forget(&mark.id);
		self.0.push(mark);
		let excess = self.0.len().saturating_sub(MOST_MARKS);
		self.0.drain(..excess);
	}

	/// True when there was a mark.
	fn forget(&mut self, id: &str) -> bool {
		let before = self.0.len();
		self.0.retain(|mark| mark.id != id);
		self.0.len() < before
	}
}

impl SetAside {
	/// A record that can't be read counts as empty: its entries only show again.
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

	/// Whether the chat is set aside.
	pub(super) fn holds(&self, id: &str, updated_at_ms: i64) -> bool {
		self.sessions.holding(id, updated_at_ms).is_some()
	}

	/// The address of the pull request set aside on this chat.
	pub(super) fn pull_of(&self, id: &str, updated_at_ms: i64) -> Option<&str> {
		self.pulls.holding(id, updated_at_ms)?.url.as_deref()
	}

	/// The chats with a pull request set aside, whether the mark still holds or not.
	pub(super) fn pull_chats(&self) -> impl Iterator<Item = &str> {
		self.pulls.0.iter().map(|mark| mark.id.as_str())
	}

	async fn write(&self, dir: &Utf8Path) -> Result<(), String> {
		json_file::write(&dir.join(FILE), self).await
	}
}

/// Rewrites the record of one project.
async fn change(state: &CoderState, dir: &Utf8Path, apply: impl FnOnce(&mut SetAside)) -> Result<(), CoderError> {
	let _gate = state.set_aside_gate.lock().await;
	let mut record = SetAside::read(dir).await;
	apply(&mut record);
	record.write(dir).await.map_err(CoderError::Internal)
}

/// Sets aside the pull request of a chat, until the chat is written to again.
pub(super) async fn add_pull(
	state: &CoderState,
	dir: &Utf8Path,
	id: String,
	updated_at_ms: i64,
	url: String,
) -> Result<(), CoderError> {
	let mark = Mark {
		id,
		updated_at_ms,
		url: Some(url),
	};
	change(state, dir, |record| record.pulls.add(mark)).await
}

/// Drops the mark of a chat that was deleted.
pub(super) async fn forget(state: &CoderState, dir: &Utf8Path, id: &str) {
	let _gate = state.set_aside_gate.lock().await;
	let mut record = SetAside::read(dir).await;
	// Both lists, so no short cut after the first.
	let had_mark = record.sessions.forget(id) | record.pulls.forget(id);
	if !had_mark {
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
				url: None,
			});
		}
		change(&self.state, &dir, |record| {
			marks.into_iter().for_each(|mark| record.sessions.add(mark));
		})
		.await?;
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
pub(super) mod tests;
