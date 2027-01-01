//! Puts a line of Rook's own in a chat without asking a model
//! ([ADR 0189](../../../../specs/decisions/0189-canopy-goals.md)).

use super::*;

impl CoderHandle {
	/// Adds `text` to the visible chat as the agent's own line. False, with
	/// nothing added, while a turn runs there.
	pub async fn add_to_chat(&self, text: &str) -> Result<bool, CoderError> {
		let (rt, _, folder) = self.state.active_visible_runtime().await?;
		// Held to the end, so that no turn starts in between.
		let turn = rt.turn.lock().await;
		if turn.cancel.is_some() {
			return Ok(false);
		}
		add_line(&self.state, &rt, &folder, text).await;
		drop(turn);
		Ok(true)
	}
}

/// Writes the line into `rt`'s chat. The caller holds the turn's lock and has
/// seen that no turn runs.
pub(super) async fn add_line(state: &CoderState, rt: &SessionRuntime, folder: &Utf8Path, text: &str) {
	let (id, dir, header, new_chat) = {
		let mut session = rt.session.lock().await;
		let is_new = session.persisted_records == 0;
		let dir = session
			.session_dir
			.get_or_insert_with(|| sessions_dir(&state.coder_sessions_dir, folder))
			.clone();
		if session.header.cwd.is_empty() {
			session.header.cwd = folder.to_string();
		}
		if session.header.title.is_empty() {
			session.header.title = session_title_from_prompt(text);
			session.auto_rename_pending = true;
		}
		session.header.updated_at_ms = current_time_ms();
		session.messages.push(ChatMessage::Assistant {
			content: Some(text.to_owned()),
			thinking_blocks: Vec::new(),
			tool_calls: Vec::new(),
		});
		(
			session.header.id.clone(),
			dir,
			session.header.clone(),
			is_new.then(|| session.summary()),
		)
	};
	let record = SessionRecord::Assistant {
		content: Some(text.to_owned()),
		thinking: None,
		thinking_blocks: Vec::new(),
		tool_calls: Vec::new(),
		model: None,
		stop_reason: None,
	};
	match sessions::append_record(&dir, &header, &record).await {
		Ok(()) => rt.session.lock().await.persisted_records += 1,
		Err(err) => tracing::warn!(error = %err, "could not record a message of Rook's"),
	}
	let sink = FolderEventSink::new(state.events.clone(), folder.to_string(), id);
	if let Some(summary) = new_chat {
		sink.send(CoderEvent::SessionLoaded {
			id: summary.id,
			title: summary.title,
			created_at_ms: summary.created_at_ms,
			updated_at_ms: summary.updated_at_ms,
			worktree_root: summary.worktree_root,
			worktree_branch: summary.worktree_branch,
			committed_branch: summary.committed_branch,
		});
		sink.folder_scoped().send(CoderEvent::SessionListChanged);
	}
	let message = new_message_id();
	sink.send(CoderEvent::AssistantMessageStart { id: message.clone() });
	sink.send(CoderEvent::AssistantMessageEnd {
		id: message,
		text: text.to_owned(),
		thinking: None,
		created_at_ms: Some(current_time_ms()),
	});
}

#[cfg(all(test, unix))]
mod tests {
	use super::super::job_tests::{answers, Stage};
	use super::*;

	#[tokio::test]
	async fn a_message_waits_for_the_running_turn_and_starts_none() {
		let mut stage = Stage::with_a_running_turn().await;
		assert!(!stage.coder.add_to_chat("news").await.unwrap());
		stage.say(&answers("Done."));
		stage.turn_ends().await;
		assert!(stage.coder.add_to_chat("news").await.unwrap());
		let mut is_shown = false;
		while let Ok(envelope) = stage.events.try_recv() {
			is_shown |= matches!(envelope.event, CoderEvent::AssistantMessageEnd { ref text, .. } if text == "news");
		}
		assert!(is_shown);
		let (rt, _) = stage.coder.state.runtime_for_session(&stage.session_id).await.unwrap();
		assert!(rt.turn.lock().await.cancel.is_none());
	}
}
