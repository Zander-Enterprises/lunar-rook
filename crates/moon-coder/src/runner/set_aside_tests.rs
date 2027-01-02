//! Setting a chat aside, on files as a restart finds them.

use moon_protocol::assistant::{RookFacts, RookState};

use super::*;
use crate::goal::{Goal, GoalStatus};

pub(in crate::runner) struct Project {
	_dirs: Vec<tempfile::TempDir>,
	pub(in crate::runner) folder: Utf8PathBuf,
	pub(in crate::runner) data: Utf8PathBuf,
	pub(in crate::runner) coder: CoderHandle,
}

pub(in crate::runner) async fn rook(folder: &Utf8Path, data: &Utf8Path) -> CoderHandle {
	let registry = Arc::new(WorkspaceRegistry::new("ws".into()));
	registry.add_folder(folder.to_owned()).await.unwrap();
	registry.set_active_folder(folder.as_str()).await.unwrap();
	CoderHandle::new(
		registry,
		data.join("workspaces"),
		data.join("coder-sessions"),
		data.join("folder-summaries"),
		CoderModels::default(),
		Arc::new(moon_terminal::TerminalRegistry::default()),
	)
	.unwrap()
}

pub(in crate::runner) async fn project() -> Project {
	keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
	let dirs = vec![tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap()];
	let folder = Utf8PathBuf::from_path_buf(moon_gate::canonical(dirs[0].path()).unwrap()).unwrap();
	let data = Utf8PathBuf::from_path_buf(dirs[1].path().to_path_buf()).unwrap();
	let coder = rook(&folder, &data).await;
	Project {
		_dirs: dirs,
		folder,
		data,
		coder,
	}
}

impl Project {
	pub(in crate::runner) fn chats(&self) -> Utf8PathBuf {
		sessions_dir(&self.data.join("coder-sessions"), &self.folder)
	}

	/// A message that nothing answered, which leaves the chat stalled.
	pub(in crate::runner) async fn ask(&self, header: &SessionHeader) {
		let asked = SessionRecord::User {
			text: "go".into(),
			images: Vec::new(),
			from_coordinator: false,
		};
		sessions::append_record(&self.chats(), header, &asked).await.unwrap();
	}

	/// A stalled chat that is only on disk.
	pub(in crate::runner) async fn stalled(&self) -> SessionHeader {
		let header = Session::new_blank().header;
		self.ask(&header).await;
		header
	}

	/// The same, loaded, so that a test can say what runs in it.
	pub(in crate::runner) async fn loaded(&self) -> (String, Arc<SessionRuntime>) {
		let id = self.coder.new_session_in(None).await.unwrap().id;
		let (rt, _) = self.coder.state.runtime_for_session(&id).await.unwrap();
		let header = rt.session.lock().await.header.clone();
		self.ask(&header).await;
		(id, rt)
	}

	async fn is_marked(&self, id: &str) -> bool {
		SetAside::read(&self.chats()).await.holds(id, 0)
	}

	fn written_at(&self, id: &str) -> std::time::SystemTime {
		let file = sessions::session_path(&self.chats(), id);
		std::fs::metadata(file).unwrap().modified().unwrap()
	}
}

async fn facts(coder: &CoderHandle, id: &str) -> RookFacts {
	let all = coder.session_facts_in(None).await.unwrap();
	all.into_iter().find(|facts| facts.id == id).unwrap()
}

async fn is_listed_aside(coder: &CoderHandle, id: &str) -> bool {
	let all = coder.list_sessions_in(None).await.unwrap();
	all.into_iter().find(|chat| chat.id == id).unwrap().set_aside
}

#[tokio::test]
async fn a_mark_survives_a_restart_and_ends_when_the_chat_is_written_to() {
	let project = project().await;
	let header = project.stalled().await;
	let id = header.id.as_str();
	let written = project.written_at(id);
	let mut events = project.coder.subscribe();

	project.coder.set_stalled_aside_in(None, id.to_owned()).await.unwrap();

	let mut is_told = false;
	while let Ok(envelope) = events.try_recv() {
		is_told |= matches!(envelope.event, CoderEvent::SessionListChanged) && envelope.session_id.is_empty();
	}
	assert!(is_told);
	assert_eq!(project.written_at(id), written);

	let restarted = rook(&project.folder, &project.data).await;
	let found = facts(&restarted, id).await;
	assert_eq!(
		(found.state, found.need, found.set_aside),
		(RookState::Stalled, None, true)
	);
	assert!(is_listed_aside(&restarted, id).await);

	// The file's time counts whole milliseconds.
	tokio::time::sleep(std::time::Duration::from_millis(20)).await;
	project.ask(&header).await;
	let found = facts(&restarted, id).await;
	assert_eq!(found.need.map(|need| need.kind), Some(RookNeedKind::Stalled));
	assert!(!found.set_aside);
	assert!(!is_listed_aside(&restarted, id).await);
}

#[tokio::test]
async fn a_record_that_can_not_be_read_counts_as_empty() {
	let project = project().await;
	let id = project.stalled().await.id;
	std::fs::write(project.chats().join(FILE), "not json").unwrap();
	assert!(!is_listed_aside(&project.coder, &id).await);

	project.coder.set_aside_in(None, vec![id.clone()]).await.unwrap();

	assert!(is_listed_aside(&project.coder, &id).await);
}

#[tokio::test]
async fn a_record_from_before_pull_requests_keeps_its_marks() {
	let dir = tempfile::TempDir::new().unwrap();
	let dir = Utf8Path::from_path(dir.path()).unwrap();
	let old = r#"{"sessions":[{"id":"x","updated_at_ms":5}]}"#;
	std::fs::write(dir.join(FILE), old).unwrap();

	let record = SetAside::read(dir).await;

	assert!(record.holds("x", 5));
	assert_eq!(record.pull_chats().count(), 0);
}

#[tokio::test]
async fn deleting_a_chat_forgets_its_mark_and_no_other() {
	let project = project().await;
	let (first, second) = (project.stalled().await.id, project.stalled().await.id);
	let both = vec![first.clone(), second.clone()];
	project.coder.set_aside_in(None, both).await.unwrap();

	project.coder.delete_session_in(None, first.clone()).await.unwrap();

	assert!(!project.is_marked(&first).await);
	assert!(project.is_marked(&second).await);
}

#[tokio::test]
async fn a_chat_that_waits_for_an_answer_is_not_set_aside() {
	let project = project().await;
	let (id, rt) = project.loaded().await;
	let _parked = rt.prompts.register("host-command:1").await;

	assert!(project.coder.set_aside_in(None, vec![id.clone()]).await.is_err());
	assert!(project.coder.set_stalled_aside_in(None, id.clone()).await.is_err());

	assert!(!project.is_marked(&id).await);
}

#[tokio::test]
async fn the_queue_sets_only_a_stalled_chat_aside() {
	let project = project().await;
	let (blocked, rt) = project.loaded().await;
	let mut goal = Goal::new("ship");
	goal.rest(GoalStatus::Blocked, "a key");
	goals::restore(&rt, Some(goal));
	let (working, rt) = project.loaded().await;
	rt.turn.lock().await.cancel = Some(CancellationToken::new());
	let (idle, rt) = project.loaded().await;
	rt.was_stopped.store(true, std::sync::atomic::Ordering::Relaxed);

	for id in [&blocked, &working, &idle] {
		let refused = project.coder.set_stalled_aside_in(None, id.clone()).await;
		assert!(refused.unwrap_err().to_string().contains("not stalled"));
		assert!(!project.is_marked(id).await);
	}
	// Its row can still be dismissed, and the queue shows it all the same.
	project.coder.set_aside_in(None, vec![blocked.clone()]).await.unwrap();
	let found = facts(&project.coder, &blocked).await;
	assert_eq!(found.need.map(|need| need.kind), Some(RookNeedKind::Blocked));
	assert!(!found.set_aside);
}

#[test]
fn the_oldest_mark_falls_off() {
	let mut record = SetAside::default();
	let mark = |number: usize| Mark {
		id: number.to_string(),
		updated_at_ms: 1,
		url: None,
	};
	(0..MOST_MARKS).for_each(|number| record.sessions.add(mark(number)));
	// Set aside again, the first is the newest.
	record.sessions.add(mark(0));
	record.sessions.add(mark(MOST_MARKS));

	assert_eq!(record.sessions.0.len(), MOST_MARKS);
	assert!(record.holds("0", 1));
	assert!(!record.holds("1", 1));
	assert!(record.holds(&MOST_MARKS.to_string(), 1));
	assert!(!record.holds("0", 2));
}
