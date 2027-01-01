//! Puts a line of Rook's own in a chat without asking a model
//! ([ADR 0200](../../../../specs/decisions/0200-pull-request-clean-up.md)).

use super::*;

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
