//! Takes up the goals of a workspace when it opens
//! ([ADR 0186](../../../../specs/decisions/0186-goals-after-a-restart.md)).

use std::sync::atomic::Ordering;

use super::*;
use crate::goal::{self, Goal, GoalStatus};
use crate::jobs::{fold_into, is_alive, Job, JobStatus};

/// Locked while a chat is claimed, so that two Rooks can't both take it up.
const LOCK: &str = ".goals.lock";

/// How much of one cut off step the message quotes.
const MAX_QUOTE: usize = 200;

/// A chat with a goal that this Rook has claimed.
struct Claimed {
	folder: Utf8PathBuf,
	id: String,
	/// Jobs that ran when Rook ended.
	running: Vec<String>,
	/// Tool calls without a result.
	calls: Vec<String>,
}

impl CoderHandle {
	/// Loads every chat of the workspace with an active goal and tells it that
	/// it was cut off. Nothing is run again. Once per process.
	pub async fn resume_goals(&self) {
		if self.state.overseer.get().is_some() || self.state.goals_resumed.swap(true, Ordering::SeqCst) {
			return;
		}
		// All claimed before the first is loaded: loading a coordinator loads its
		// workers too.
		let mut claimed = Vec::new();
		// Workers whose goal got stuck here, to tell once all are claimed.
		let mut gone = Vec::new();
		for folder in self.chat_folders().await {
			let dir = sessions_dir(&self.state.coder_sessions_dir, &folder);
			for id in chats_with_a_goal(&dir).await {
				let Some(chat) = self.claim(&folder, &dir, id, &mut gone).await else {
					continue;
				};
				self.resuming().insert(chat.id.clone());
				claimed.push(chat);
			}
		}
		for chat in claimed {
			self.take_up(&chat).await;
			self.resuming().remove(&chat.id);
		}
		for (worker, coordinator) in gone {
			self.tell_of_a_lost_worktree(&worker, &coordinator).await;
		}
	}

	/// Tells a coordinator of a worker whose chat is not loaded.
	async fn tell_of_a_lost_worktree(&self, worker: &str, coordinator: &str) {
		if self.state.runtime_for_session(coordinator).await.is_none() {
			let Some(folder) = find_session_folder(&self.state, coordinator).await else {
				return;
			};
			let _ = self
				.open_session_boxed(folder.to_string(), coordinator.to_owned())
				.await;
		}
		if !self.state.coordinator_workers.read().await.feeds(coordinator, worker) {
			return;
		}
		let notice =
			format!("Worker {worker}: its goal is stuck. Its worktree is gone.\nTell the user, or carry on another way.");
		jobs::wake(&self.state, coordinator, notice).await;
	}

	fn resuming(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
		self.state.resuming.lock().unwrap_or_else(|err| err.into_inner())
	}

	/// Whether this chat is about to get the message that it was cut off.
	pub(super) fn is_resuming(&self, session_id: &str) -> bool {
		self.resuming().contains(session_id)
	}

	/// The folders that the workspace's chats are filed under.
	async fn chat_folders(&self) -> Vec<Utf8PathBuf> {
		let mut found: Vec<Utf8PathBuf> = Vec::new();
		for entry in self.state.workspaces.folders().await {
			let root = Utf8PathBuf::from(&self.state.coder_root_of(entry).await.folder.path);
			if !found.contains(&root) {
				found.push(root);
			}
		}
		if found.is_empty() {
			found.extend(no_folder_root().await.ok());
		}
		found
	}

	/// Writes this Rook into the chat's goal. `None` when the chat is not to be
	/// taken up: no active goal, put away, or another Rook's.
	async fn claim(
		&self,
		folder: &Utf8Path,
		dir: &Utf8Path,
		id: String,
		gone: &mut Vec<(String, String)>,
	) -> Option<Claimed> {
		let _lock = lock(dir).await?;
		let Ok(LoadedSession { header, records, .. }) = sessions::load(dir, &id).await else {
			// Not the error: it may quote the chat.
			tracing::warn!(session_id = %id, "a chat with a goal could not be read");
			return None;
		};
		let mut goal = latest_goal(&records)?;
		let is_anothers = !goal.owner.is_empty() && is_alive(&goal.owner);
		if !goal.is_active() || header.archived || is_anothers {
			return None;
		}
		if let Some(worktree) = &header.worktree_root {
			if !Utf8Path::new(worktree).is_dir() {
				self.give_up_on(folder, dir, &header, goal).await;
				gone.extend(
					header
						.orchestrator_session_id
						.map(|coordinator| (header.id, coordinator)),
				);
				return None;
			}
			// Its commands would run in the main checkout.
			self.state.workspaces.folder_for_path(worktree).await?;
		}
		goal.owner = crate::jobs::this_rook();
		let record = SessionRecord::Goal(Some(goal));
		if let Err(err) = sessions::append_record(dir, &header, &record).await {
			tracing::warn!(error = %err, session_id = %id, "could not claim a chat's goal");
			return None;
		}
		Some(Claimed {
			folder: folder.to_owned(),
			running: running_jobs(&records),
			calls: cut_off_calls(&records),
			id,
		})
	}

	/// Rests the goal of a chat whose worktree was removed. The chat is not
	/// loaded: there is no place for it to work in.
	async fn give_up_on(&self, folder: &Utf8Path, dir: &Utf8Path, header: &SessionHeader, mut goal: Goal) {
		goal.rest(GoalStatus::Stuck, "Its worktree is gone.");
		goal.told = header.orchestrator_session_id.is_some();
		let record = SessionRecord::Goal(Some(goal.clone()));
		if let Err(err) = sessions::append_record(dir, header, &record).await {
			tracing::warn!(error = %err, session_id = %header.id, "could not record a chat's goal");
		}
		let sink = FolderEventSink::new(self.state.events.clone(), folder.to_string(), header.id.clone());
		sink.send(CoderEvent::GoalChanged { goal: Some(goal) });
	}

	/// Loads a claimed chat, without showing it, and lets it go on.
	async fn take_up(&self, chat: &Claimed) {
		let opened = self.open_session_boxed(chat.folder.to_string(), chat.id.clone()).await;
		if let Err(err) = opened {
			tracing::warn!(error = %err, session_id = %chat.id, "could not load a chat with a goal");
			return;
		}
		let Some((rt, folder)) = self.state.runtime_for_session(&chat.id).await else {
			return;
		};
		let sink = FolderEventSink::new(self.state.events.clone(), folder.to_string(), chat.id.clone());
		// A question of the agent's is asked again, and only the user answers it.
		// Nothing else was cut off.
		if goals::is_at_work(&rt).await {
			jobs::deliver_owed(&self.state, &rt, &chat.id).await;
			return;
		}
		let running = rt.jobs.matching(|job| chat.running.contains(&job.id));
		jobs::settle_all(&self.state, &rt, &sink, &running, JobStatus::Lost).await;
		let Some(goal) = goals::of(&rt).filter(Goal::is_active) else {
			return;
		};
		if let Some(at) = goal.resume_at_ms {
			goals::follow(&self.state, &rt, &sink, goals::Next::AwaitReset(at));
			return;
		}
		self.tell_of_the_cut(&rt, &goal, chat).await;
	}

	/// Sends the one message that says what was cut off.
	async fn tell_of_the_cut(&self, rt: &Arc<SessionRuntime>, goal: &Goal, chat: &Claimed) {
		// Taken now, so that the turn this starts doesn't tell of them again.
		let lost: Vec<Job> = rt
			.jobs
			.matching(|job| job.status == JobStatus::Lost && job.is_owed())
			.into_iter()
			.filter(|job| rt.jobs.begin_telling(&job.id))
			.collect();
		let mut lines = chat.calls.clone();
		lines.extend(lost.iter().map(job_line));
		let text = goal::cut_off(goal, &lines);
		let sent = jobs::send_and_go_on(&self.state, &chat.id, text, MessageOrigin::Rook).await;
		let ids: Vec<String> = lost.into_iter().map(|job| job.id).collect();
		if sent {
			jobs::told(rt, &ids).await;
			return;
		}
		ids.iter().for_each(|id| rt.jobs.failed_telling(id));
	}
}

/// Takes the lock of a folder's goals. Dropped, it is free again.
async fn lock(dir: &Utf8Path) -> Option<std::fs::File> {
	let path = dir.join(LOCK);
	let locked = tokio::task::spawn_blocking(move || {
		let file = std::fs::File::create(path)?;
		file.lock()?;
		Ok::<_, std::io::Error>(file)
	})
	.await;
	match locked {
		Ok(Ok(file)) => Some(file),
		_ => {
			tracing::warn!(dir = %dir, "could not lock a folder's goals");
			None
		}
	}
}

/// The chats in `dir` whose file has a goal record. Most have none, and need no
/// full read.
async fn chats_with_a_goal(dir: &Utf8Path) -> Vec<String> {
	let mut found = Vec::new();
	let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
		return found;
	};
	while let Ok(Some(entry)) = entries.next_entry().await {
		let path = entry.path();
		if path.extension().is_none_or(|extension| extension != "jsonl") {
			continue;
		}
		let Ok(content) = tokio::fs::read(&path).await else {
			continue;
		};
		if !String::from_utf8_lossy(&content).contains("moon_goal") {
			continue;
		}
		let id = path.file_stem().and_then(|stem| stem.to_str());
		found.extend(id.map(str::to_owned));
	}
	found.sort();
	found
}

pub(super) fn latest_goal(records: &[SessionRecord]) -> Option<Goal> {
	let latest = records.iter().rev().find_map(|record| match record {
		SessionRecord::Goal(goal) => Some(goal.clone()),
		_ => None,
	});
	latest.flatten()
}

/// The jobs that ran, but for those of a Rook that still runs.
fn running_jobs(records: &[SessionRecord]) -> Vec<String> {
	let mut jobs = Vec::new();
	for record in records {
		if let SessionRecord::Job(job) = record {
			fold_into(&mut jobs, job.clone());
		}
	}
	jobs.retain(|job| job.status == JobStatus::Running && !is_alive(&job.owner));
	jobs.into_iter().map(|job| job.id).collect()
}

/// The tool calls since the last message to the agent that have no result, or
/// the one that says they were interrupted.
fn cut_off_calls(records: &[SessionRecord]) -> Vec<String> {
	let is_message = |record: &SessionRecord| matches!(record, SessionRecord::User { .. });
	let start = records.iter().rposition(is_message).unwrap_or(0);
	let turn = &records[start..];
	let mut cut = sessions::orphan_tool_call_ids(turn);
	for record in turn {
		if let SessionRecord::Tool {
			tool_call_id, content, ..
		} = record
		{
			if content == sessions::INTERRUPTED_TOOL_RESULT_JSON {
				cut.push(tool_call_id.clone());
			}
		}
	}
	let mut lines = Vec::new();
	for record in turn {
		let SessionRecord::Assistant { tool_calls, .. } = record else {
			continue;
		};
		for call in tool_calls.iter().filter(|call| cut.contains(&call.id)) {
			let args = truncate_for_notice(&call.function.arguments, MAX_QUOTE);
			lines.push(format!("- tool call `{}`: {args}", call.function.name));
		}
	}
	lines
}

fn job_line(job: &Job) -> String {
	let command = truncate_for_notice(job.command.trim(), MAX_QUOTE);
	match &job.output_file {
		Some(path) => format!("- background job `{command}` (its output: {path})"),
		None => format!("- background job `{command}`"),
	}
}
