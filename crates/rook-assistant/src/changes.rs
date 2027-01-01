//! Tells Canopy that a session list changed, so it reloads then instead of on a timer (ADR 0179).
//! A notice is one byte with no content, on a same-user socket outside the container mount.
use super::{listen_on, socket};
use anyhow::{Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use moon_coder::{CoderEvent, CoderEventEnvelope, CoderHandle};
use moon_protocol::workspace::WorkspaceMeta;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinSet;

const RETRY_FIRST: Duration = Duration::from_millis(500);
// A closed workspace costs one failed local connect per retry.
const RETRY_LOCAL: Duration = Duration::from_secs(5);
// How often the watcher looks for workspaces added to or removed from the catalog.
const CATALOG_EVERY: Duration = Duration::from_secs(30);
// Notices within this window reload once.
const BURST: Duration = Duration::from_secs(1);

/// The host whose list changed; `None` is this PC.
pub type Changed = Option<String>;

fn changes_socket(dir: &Utf8Path, id: &str) -> Result<Utf8PathBuf> {
	Ok(socket(dir, id)?.with_file_name("rook-changes.sock"))
}

// Only what moves a row of the list. Streamed text and tool output must not.
fn changes_list(event: &CoderEvent) -> bool {
	matches!(
		event,
		CoderEvent::UserMessage { .. }
			| CoderEvent::AssistantMessageStart { .. }
			| CoderEvent::TurnComplete
			| CoderEvent::Aborted
			| CoderEvent::Error { .. }
			| CoderEvent::SessionListChanged
			| CoderEvent::SessionTitleUpdated { .. }
			| CoderEvent::WorkspaceFoldersChanged
			| CoderEvent::GoalChanged { .. }
			| CoderEvent::BackgroundProcessStarted { .. }
			| CoderEvent::BackgroundProcessExited { .. }
	)
}

// Also true when a card opens or is answered. `asked` holds the open ones.
fn moves_a_row(event: &CoderEvent, asked: &mut HashSet<String>) -> bool {
	match event {
		CoderEvent::ToolCall { id, name, .. } if name == "ask_user" => {
			asked.insert(id.clone());
			true
		}
		CoderEvent::ToolResult { id, .. } => asked.remove(id) || id.starts_with("host-command:"),
		_ => changes_list(event),
	}
}

pub async fn listen_changes(dir: Utf8PathBuf, coder: CoderHandle) -> Result<()> {
	let path = changes_socket(&dir, &coder.workspace_id().await)?;
	listen_on(path, move |stream| {
		let coder = coder.clone();
		async move {
			// Subscribed first, so that no answer falls between the two.
			let events = coder.subscribe();
			let cards = coder.canopy_cards().await;
			let asked = cards.into_iter().map(|card| card.call_id).collect();
			push(stream, events, asked).await
		}
	})
	.await
}

// Greets the subscriber, then writes a notice per change until either side ends.
// `asked` holds the cards that are open already.
async fn push(
	mut stream: UnixStream,
	mut events: broadcast::Receiver<CoderEventEnvelope>,
	mut asked: HashSet<String>,
) -> Result<()> {
	stream.write_all(b"\n").await?;
	let mut unused = [0_u8; 1];
	loop {
		let event = tokio::select! {
			// A subscriber never writes, so any read result means it left.
			_ = stream.read(&mut unused) => return Ok(()),
			event = events.recv() => event,
		};
		match event {
			Ok(envelope) if !moves_a_row(&envelope.event, &mut asked) => continue,
			// Lagging may have skipped a change.
			Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => stream.write_all(b"\n").await?,
			Err(broadcast::error::RecvError::Closed) => return Ok(()),
		}
	}
}

// Passes notices on until the stream ends. True if the far side ever answered.
async fn relay(mut stream: impl AsyncRead + Unpin, host: &Changed, changed: &mpsc::Sender<Changed>) -> bool {
	let mut buffer = [0_u8; 64];
	let mut answered = false;
	while matches!(stream.read(&mut buffer).await, Ok(read) if read > 0) {
		answered = true;
		if changed.send(host.clone()).await.is_err() {
			break;
		}
	}
	answered
}

/// Keeps one subscription alive, backing off up to `max_delay`. Connecting,
/// each change and a lost connection all count as a change.
/// `connect` returns the stream and whatever must stay alive while it is read.
pub async fn follow<Stream, Guard, Connecting>(
	connect: impl Fn() -> Connecting,
	max_delay: Duration,
	host: Changed,
	changed: mpsc::Sender<Changed>,
) where
	Stream: AsyncRead + Unpin,
	Connecting: Future<Output = Result<(Stream, Guard)>>,
{
	let mut delay = RETRY_FIRST;
	while !changed.is_closed() {
		if let Ok((stream, _guard)) = connect().await {
			if relay(stream, &host, &changed).await {
				delay = RETRY_FIRST;
				let _ = changed.send(host.clone()).await;
			}
		}
		tokio::time::sleep(delay).await;
		delay = (delay * 2).min(max_delay);
	}
}

async fn connect_local(path: Utf8PathBuf) -> Result<(UnixStream, ())> {
	let stream = UnixStream::connect(&path).await.context("Workspace is not running")?;
	Ok((stream, ()))
}

/// Follows one workspace that no catalog lists, as `host`.
pub async fn follow_one(dir: Utf8PathBuf, id: &str, host: Changed, changed: mpsc::Sender<Changed>) {
	let Ok(path) = changes_socket(&dir, id) else {
		return;
	};
	follow(move || connect_local(path.clone()), RETRY_LOCAL, host, changed).await;
}

/// Follows every local workspace in the catalog. Dropping the future ends all subscriptions.
pub async fn watch_local<Loading>(dir: Utf8PathBuf, catalog: impl Fn() -> Loading, changed: mpsc::Sender<Changed>)
where
	Loading: Future<Output = Result<Vec<WorkspaceMeta>>>,
{
	let mut jobs = JoinSet::new();
	let mut followed = HashMap::new();
	let mut first = true;
	while !changed.is_closed() {
		if let Ok(workspaces) = catalog().await {
			let listed_changed = sync_followers(&dir, workspaces, &mut jobs, &mut followed, &changed);
			// The view loads by itself when it opens.
			if listed_changed && !first {
				let _ = changed.send(None).await;
			}
			first = false;
		}
		tokio::time::sleep(CATALOG_EVERY).await;
	}
}

// Starts followers for new workspaces and ends those of removed ones. True if either happened.
fn sync_followers(
	dir: &Utf8Path,
	workspaces: Vec<WorkspaceMeta>,
	jobs: &mut JoinSet<()>,
	followed: &mut HashMap<String, tokio::task::AbortHandle>,
	changed: &mpsc::Sender<Changed>,
) -> bool {
	let mut local = workspaces
		.into_iter()
		.filter(|meta| meta.remote.is_none())
		.map(|meta| meta.id)
		.collect::<BTreeSet<_>>();
	let before = followed.len();
	followed.retain(|id, job| {
		let kept = local.remove(id);
		if !kept {
			job.abort();
		}
		kept
	});
	let removed = before != followed.len();
	let added = !local.is_empty();
	for id in local {
		let Ok(path) = changes_socket(dir, &id) else {
			continue;
		};
		let job = follow(move || connect_local(path.clone()), RETRY_LOCAL, None, changed.clone());
		followed.insert(id, jobs.spawn(job));
	}
	removed || added
}

/// Waits for a change, then gathers the burst that follows it into one set of hosts.
pub async fn next_changes(notices: &mut mpsc::Receiver<Changed>) -> Option<BTreeSet<Changed>> {
	let mut hosts = BTreeSet::from([notices.recv().await?]);
	tokio::time::sleep(BURST).await;
	while let Ok(host) = notices.try_recv() {
		hosts.insert(host);
	}
	Some(hosts)
}

/// The same watch for a desktop that reached this PC over SSH: a line per burst,
/// the first one at once. Ends when the desktop closes its end.
pub async fn watch_stdio<Loading>(dir: Utf8PathBuf, catalog: impl Fn() -> Loading) -> Result<()>
where
	Loading: Future<Output = Result<Vec<WorkspaceMeta>>>,
{
	let (changed, mut notices) = mpsc::channel(64);
	let write_lines = async {
		let mut output = tokio::io::stdout();
		loop {
			output.write_all(b"\n").await?;
			output.flush().await?;
			if next_changes(&mut notices).await.is_none() {
				return Ok::<_, anyhow::Error>(());
			}
		}
	};
	let mut input = tokio::io::stdin();
	let mut sink = tokio::io::sink();
	tokio::select! {
		result = write_lines => result,
		_ = tokio::io::copy(&mut input, &mut sink) => Ok(()),
		() = watch_local(dir, catalog, changed) => Ok(()),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use tokio::time::timeout;

	fn envelope(event: CoderEvent) -> CoderEventEnvelope {
		CoderEventEnvelope {
			folder: "/p".into(),
			session_id: "s".into(),
			event,
		}
	}

	// A workspace process: its socket and the events behind it.
	fn serve(
		path: &Utf8Path,
	) -> (
		broadcast::Sender<CoderEventEnvelope>,
		tokio::task::JoinHandle<Result<()>>,
	) {
		let (events, _) = broadcast::channel(16);
		let source = events.clone();
		let listener = listen_on(path.to_owned(), move |stream| {
			push(stream, source.subscribe(), HashSet::from(["open".to_owned()]))
		});
		(events, tokio::spawn(listener))
	}

	async fn notice(notices: &mut mpsc::Receiver<Changed>) {
		assert_eq!(timeout(Duration::from_secs(5), notices.recv()).await, Ok(Some(None)));
	}

	async fn silence(notices: &mut mpsc::Receiver<Changed>) {
		assert!(timeout(Duration::from_millis(300), notices.recv()).await.is_err());
	}

	fn subscribe(path: &Utf8Path) -> (mpsc::Receiver<Changed>, JoinSet<()>) {
		let (changed, notices) = mpsc::channel(64);
		let mut jobs = JoinSet::new();
		let path = path.to_owned();
		jobs.spawn(follow(
			move || connect_local(path.clone()),
			Duration::from_secs(1),
			None,
			changed,
		));
		(notices, jobs)
	}

	#[tokio::test]
	async fn a_change_is_delivered_and_streamed_text_is_not() {
		let temp = tempfile::tempdir().unwrap();
		let path = Utf8Path::from_path(temp.path()).unwrap().join("changes.sock");
		let (events, server) = serve(&path);
		let (mut notices, _jobs) = subscribe(&path);
		notice(&mut notices).await;
		silence(&mut notices).await;

		let delta = CoderEvent::AssistantMessageDelta {
			id: "a".into(),
			delta: "token".into(),
		};
		events.send(envelope(delta)).unwrap();
		silence(&mut notices).await;

		for event in [CoderEvent::SessionListChanged, CoderEvent::TurnComplete] {
			events.send(envelope(event)).unwrap();
			notice(&mut notices).await;
		}

		let answered = CoderEvent::ToolResult {
			id: "open".into(),
			result: serde_json::Value::Null,
			is_error: false,
			duration_ms: None,
		};
		events.send(envelope(answered)).unwrap();
		notice(&mut notices).await;
		server.abort();
	}

	#[test]
	fn a_card_moves_a_row_when_it_opens_and_when_it_is_answered() {
		let mut asked = HashSet::new();
		let call = CoderEvent::ToolCall {
			id: "q".into(),
			name: "ask_user".into(),
			args: serde_json::Value::Null,
			started_at_ms: None,
		};
		let result = |id: &str| CoderEvent::ToolResult {
			id: id.into(),
			result: serde_json::Value::Null,
			is_error: false,
			duration_ms: None,
		};
		assert!(moves_a_row(&call, &mut asked));
		assert!(!moves_a_row(&result("other"), &mut asked));
		assert!(moves_a_row(&result("q"), &mut asked));
		assert!(!moves_a_row(&result("q"), &mut asked));
	}

	#[tokio::test]
	async fn an_unreachable_workspace_is_retried_and_reported_when_it_appears() {
		let temp = tempfile::tempdir().unwrap();
		let path = Utf8Path::from_path(temp.path()).unwrap().join("changes.sock");
		let (mut notices, _jobs) = subscribe(&path);
		silence(&mut notices).await;
		let (_events, server) = serve(&path);
		notice(&mut notices).await;
		server.abort();
	}

	#[tokio::test]
	async fn a_lost_connection_is_reported_and_so_is_its_return() {
		let temp = tempfile::tempdir().unwrap();
		let path = Utf8Path::from_path(temp.path()).unwrap().join("changes.sock");
		let listener = tokio::net::UnixListener::bind(&path).unwrap();
		let (mut notices, _jobs) = subscribe(&path);
		for _ in 0..2 {
			let (mut stream, _) = listener.accept().await.unwrap();
			stream.write_all(b"\n").await.unwrap();
			notice(&mut notices).await;
			drop(stream);
			notice(&mut notices).await;
		}
	}

	#[tokio::test]
	async fn closing_the_view_ends_the_subscription() {
		let temp = tempfile::tempdir().unwrap();
		let path = Utf8Path::from_path(temp.path()).unwrap().join("changes.sock");
		let listener = tokio::net::UnixListener::bind(&path).unwrap();
		let (_notices, jobs) = subscribe(&path);
		let (mut stream, _) = listener.accept().await.unwrap();
		drop(jobs);
		let mut unused = [0_u8; 1];
		let read = timeout(Duration::from_secs(5), stream.read(&mut unused)).await;
		assert_eq!(read.unwrap().unwrap(), 0);
	}

	#[tokio::test]
	async fn a_burst_reloads_each_host_once() {
		let (changed, mut notices) = mpsc::channel(64);
		for host in [None, None, Some("server".to_owned()), None] {
			changed.send(host).await.unwrap();
		}
		let hosts = next_changes(&mut notices).await.unwrap();
		assert_eq!(hosts, BTreeSet::from([None, Some("server".to_owned())]));
		assert!(notices.try_recv().is_err());
	}

	#[tokio::test]
	async fn the_catalog_decides_which_workspaces_are_followed() {
		let meta = |id: &str| -> WorkspaceMeta {
			serde_json::from_value(serde_json::json!({"id":id,"name":id,"last_active_at":0})).unwrap()
		};
		let dir = Utf8Path::new("/nonexistent");
		let (changed, _notices) = mpsc::channel(64);
		let (mut jobs, mut followed) = (JoinSet::new(), HashMap::new());
		let mut sync = |workspaces| sync_followers(dir, workspaces, &mut jobs, &mut followed, &changed);
		assert!(sync(vec![meta("one")]));
		assert!(!sync(vec![meta("one")]));
		assert!(sync(vec![meta("two")]));
		assert_eq!(followed.keys().collect::<Vec<_>>(), ["two"]);
	}
}
