//! One same-user endpoint per running workspace, outside the socket directory
//! mounted into dev containers. Reading sessions never attaches a desktop.
#![cfg(unix)]

mod canopy;
pub mod changes;
pub mod chat;
pub mod digest;
pub use canopy::{canopy, listen_canopy};
pub use changes::listen_changes;

use anyhow::{bail, ensure, Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use moon_coder::{CoderEvent, CoderHandle, SessionSummary};
use moon_core::WorkspaceRegistry;
use moon_protocol::assistant::{BoardAsk, RookAction, RookFacts, RookPullRequest, RookSession, RookWorkspace};
use moon_protocol::work_map::WorkMap;
use moon_protocol::workspace::{validate_workspace_id, FolderOrigin, WorkspaceMeta};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::time::timeout;

const LIMIT: u64 = 65536;
// Events read to build a digest. Local to the workspace process: only the digest leaves it.
const HISTORY_EVENTS: usize = 300;
const WAIT: Duration = Duration::from_secs(12);
// Leaves time to send what was ready.
const MAP_WAIT: Duration = Duration::from_secs(10);
/// The board asks the server that keeps the issues, and can make a worktree.
const BOARD_WAIT: Duration = Duration::from_secs(90);
/// A look at the pull requests asks their servers, and ends itself within 20 s.
const PULLS_WAIT: Duration = Duration::from_secs(30);

fn socket(dir: &Utf8Path, id: &str) -> Result<Utf8PathBuf> {
	validate_workspace_id(id)?;
	Ok(dir.join(id).join("rook-assistant.sock"))
}

fn summary(s: SessionSummary, project: &str, running: bool) -> RookSession {
	RookSession {
		running,
		id: s.id,
		title: s.title,
		project: project.to_owned(),
		digest: None,
		failed: s.last_error,
		interrupted: s.interrupted,
		archived: s.archived,
		updated_at_ms: s.updated_at_ms,
		facts: None,
	}
}

// A closed workspace has no live state. Only the persisted project index is available.
async fn saved(dir: &Utf8Path, id: &str) -> Result<Vec<RookSession>> {
	let root = dir.parent().context("Missing data directory")?.join("coder-sessions");
	let mut rows = Vec::new();
	for folder in moon_core::session::load(dir, id).await?.folders {
		if folder.origin != FolderOrigin::UserPicked {
			continue;
		}
		let path = Utf8Path::new(&folder.folder_path);
		let sessions = moon_coder::sessions::sessions_dir(&root, path);
		for s in moon_coder::sessions::list_sessions(&sessions).await? {
			rows.push(summary(s, path.file_name().unwrap_or(path.as_str()), false));
		}
	}
	Ok(rows)
}

fn check(action: &RookAction, workspace_id: &str) -> Result<()> {
	let (workspace, id, text, name) = match action {
		RookAction::List => return Ok(()),
		RookAction::Inspect { workspace, id }
		| RookAction::Stop { workspace, id }
		| RookAction::Archive { workspace, id }
		| RookAction::SetAside { workspace, id }
		| RookAction::SetPullAside { workspace, id, .. } => (workspace, id.as_str(), "-", "-"),
		RookAction::Send { workspace, id, text } => (workspace, id.as_str(), text.as_str(), "-"),
		RookAction::Detail { workspace, id, item } => (workspace, id.as_str(), "-", item.as_str()),
		RookAction::Start { workspace, text, .. } => (workspace, "-", text.as_str(), "-"),
		RookAction::Graph { workspace, name, .. } => (workspace, "-", "-", name.as_str()),
		RookAction::Map { workspace } | RookAction::PullRequests { workspace } => (workspace, "-", "-", "-"),
		RookAction::Board { workspace, .. } => (workspace, "-", "-", "-"),
	};
	ensure!(
		workspace == workspace_id && !id.is_empty(),
		"Wrong workspace or empty session id"
	);
	ensure!(!text.trim().is_empty(), "Message is empty");
	ensure!(!name.trim().is_empty(), "Name is empty");
	Ok(())
}

// Desktop windows already expose the companion API. Headless workspaces
// can call the same operations directly without taking over an attachment.
enum Source<'a> {
	Headless(&'a CoderHandle, &'a WorkspaceRegistry),
	Desktop(&'a Utf8Path),
}

async fn desktop(path: &Utf8Path, method: &str, params: serde_json::Value) -> Result<serde_json::Value> {
	use moon_protocol::focus_socket::{encode_request, parse_rpc_response, Request, RpcRequest, MAX_REQUEST_BYTES};
	let request = RpcRequest {
		method: method.into(),
		params,
	};
	let bytes = encode_request(&Request::Rpc {
		json: serde_json::to_string(&request)?,
	})?;
	ensure!(bytes.len() <= MAX_REQUEST_BYTES, "Message too long for the desktop");
	let mut stream = UnixStream::connect(path).await?;
	stream.write_all(&bytes).await?;
	let mut response = Vec::new();
	stream.take(16_000_000).read_to_end(&mut response).await?;
	let (reply, _) = parse_rpc_response(&response)?;
	if let Some(err) = reply.error {
		bail!(err);
	}
	Ok(reply.ok.unwrap_or_default())
}

impl Source<'_> {
	async fn snapshot(&self) -> Result<moon_protocol::workspace::Workspace> {
		match self {
			Source::Headless(_, registry) => Ok(registry.snapshot().await),
			Source::Desktop(socket) => Ok(serde_json::from_value(
				desktop(socket, "workspace_snapshot", serde_json::json!({})).await?,
			)?),
		}
	}

	async fn sessions(&self, folder: Option<&str>) -> Result<(Vec<SessionSummary>, Vec<String>)> {
		match self {
			Source::Headless(coder, _) => Ok((
				coder.list_sessions_in(folder).await?,
				coder.running_sessions_in(folder).await,
			)),
			Source::Desktop(socket) => {
				let params = serde_json::json!({"folder":folder});
				Ok((
					serde_json::from_value(desktop(socket, "coder_list_sessions", params.clone()).await?)?,
					serde_json::from_value(desktop(socket, "coder_running_sessions", params).await?)?,
				))
			}
		}
	}

	// An older workspace process can't say. Its rows then carry no facts.
	async fn facts(&self, folder: Option<&str>) -> Vec<RookFacts> {
		let found = match self {
			Source::Headless(coder, _) => coder.session_facts_in(folder).await.map_err(anyhow::Error::from),
			Source::Desktop(socket) => desktop(socket, "coder_session_facts", serde_json::json!({"folder":folder}))
				.await
				.and_then(|value| Ok(serde_json::from_value(value)?)),
		};
		found.unwrap_or_else(|err| {
			tracing::debug!(%err, "No session facts");
			Vec::new()
		})
	}

	// Observe mounts a cold session without moving the owner's active chat.
	async fn events(&self, folder: Option<&str>, id: &str, max_events: usize) -> Result<Vec<CoderEvent>> {
		match self {
			Source::Headless(coder, _) => Ok(
				coder
					.observe_session_in(folder, id.to_owned(), Some(max_events))
					.await?
					.events,
			),
			Source::Desktop(socket) => {
				let params = serde_json::json!({"folder":folder,"id":id,"max_events":max_events});
				let mut view = desktop(socket, "coder_open_session", params).await?;
				Ok(serde_json::from_value(view["events"].take())?)
			}
		}
	}

	async fn send(&self, id: &str, text: &str) -> Result<()> {
		match self {
			Source::Headless(coder, _) => {
				coder.send_to_as_user(id, text.to_owned(), Vec::new()).await?;
			}
			Source::Desktop(socket) => {
				desktop(socket, "coder_send", serde_json::json!({"session_id":id,"text":text})).await?;
			}
		}
		Ok(())
	}

	async fn abort(&self, id: &str) -> Result<()> {
		match self {
			Source::Headless(coder, _) => coder.abort_session(id).await,
			Source::Desktop(socket) => {
				desktop(socket, "coder_abort", serde_json::json!({"session_id":id})).await?;
			}
		}
		Ok(())
	}

	async fn archive(&self, folder: Option<&str>, id: &str) -> Result<()> {
		match self {
			Source::Headless(coder, _) => {
				coder.set_session_archived_in(folder, id.to_owned(), true).await?;
			}
			Source::Desktop(socket) => {
				let params = serde_json::json!({"folder":folder,"id":id,"archived":true});
				desktop(socket, "coder_set_session_archived", params).await?;
			}
		}
		Ok(())
	}

	// The workspace refuses a session that is not stalled.
	async fn set_aside(&self, folder: Option<&str>, id: &str) -> Result<()> {
		match self {
			Source::Headless(coder, _) => coder.set_stalled_aside_in(folder, id.to_owned()).await?,
			Source::Desktop(socket) => {
				let params = serde_json::json!({"folder":folder,"id":id});
				desktop(socket, "coder_set_aside_stalled", params).await?;
			}
		}
		Ok(())
	}

	async fn pull_requests(&self) -> Result<Vec<RookPullRequest>> {
		match self {
			Source::Headless(coder, _) => Ok(coder.pull_requests().await?),
			Source::Desktop(socket) => Ok(serde_json::from_value(
				desktop(socket, "coder_pull_requests", serde_json::json!({})).await?,
			)?),
		}
	}

	async fn set_pull_aside(&self, folder: Option<&str>, id: &str, url: &str) -> Result<()> {
		// A chat outside a project has no pull request of one.
		let folder = folder.context("This session has no project")?;
		match self {
			Source::Headless(coder, _) => coder.set_pull_aside_in(folder, id.to_owned(), url).await?,
			Source::Desktop(socket) => {
				let params = serde_json::json!({"folder":folder,"id":id,"url":url});
				desktop(socket, "coder_set_pull_aside", params).await?;
			}
		}
		Ok(())
	}

	async fn board(&self, ask: &BoardAsk) -> Result<serde_json::Value> {
		match self {
			Source::Headless(coder, _) => Ok(coder.board_ask(ask.clone()).await?),
			Source::Desktop(socket) => desktop(socket, "coder_board", serde_json::json!({"ask":ask})).await,
		}
	}

	// A blank session that is not made the visible one, so the owner's chat stays put.
	async fn new_session(&self, folder: Option<&str>) -> Result<SessionSummary> {
		match self {
			Source::Headless(coder, _) => Ok(coder.new_session_in(folder).await?),
			Source::Desktop(socket) => Ok(serde_json::from_value(
				desktop(socket, "coder_new_session", serde_json::json!({"folder":folder})).await?,
			)?),
		}
	}

	async fn graph(&self, folder: Option<&str>, name: &str) -> Result<serde_json::Value> {
		match self {
			Source::Headless(coder, _) => Ok(coder.code_graph_in(folder, name).await?),
			Source::Desktop(socket) => {
				desktop(
					socket,
					"coder_code_graph",
					serde_json::json!({"folder":folder,"name":name}),
				)
				.await
			}
		}
	}

	async fn work_map(&self, folder: Option<&str>) -> Result<WorkMap> {
		match self {
			Source::Headless(coder, _) => Ok(coder.work_map_in(folder).await?),
			Source::Desktop(socket) => Ok(serde_json::from_value(
				desktop(socket, "coder_work_map", serde_json::json!({"folder":folder})).await?,
			)?),
		}
	}
}

/// What one workspace answers: sessions, for `Detail`, `Graph` and `Map` a text,
/// and for `PullRequests` those.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Outcome {
	sessions: Vec<RookSession>,
	text: Option<String>,
	projects: Vec<String>,
	pull_requests: Vec<RookPullRequest>,
}

impl Outcome {
	fn sessions(sessions: Vec<RookSession>) -> Self {
		Self {
			sessions,
			..Self::default()
		}
	}

	fn text(text: String) -> Self {
		Self {
			text: Some(text),
			..Self::default()
		}
	}
}

struct Project {
	/// None for the scratch space of a workspace without folders.
	path: Option<String>,
	name: String,
}

fn projects_of(snapshot: moon_protocol::workspace::Workspace) -> Vec<Project> {
	let mut projects = snapshot
		.folders
		.into_iter()
		.filter(|f| f.origin == FolderOrigin::UserPicked)
		.map(|f| Project {
			path: Some(f.path),
			name: f.name,
		})
		.collect::<Vec<_>>();
	if projects.is_empty() {
		projects.push(Project {
			path: None,
			name: "Scratch".to_owned(),
		});
	}
	projects
}

// A project is named by its folder name or its path. A workspace with one
// project needs no name.
fn find_project<'a>(projects: &'a [Project], wanted: &str) -> Result<&'a Project> {
	let wanted = wanted.trim();
	let found = projects
		.iter()
		.find(|p| p.name == wanted || p.path.as_deref() == Some(wanted))
		.or_else(|| projects.first().filter(|_| wanted.is_empty() && projects.len() == 1));
	found.with_context(|| {
		let names = projects.iter().map(|p| p.name.as_str()).collect::<Vec<_>>();
		format!("Unknown project `{wanted}`. This workspace has: {}", names.join(", "))
	})
}

async fn start(source: &Source<'_>, projects: &[Project], project: &str, text: &str) -> Result<Outcome> {
	let target = find_project(projects, project)?;
	let created = source.new_session(target.path.as_deref()).await?;
	source.send(&created.id, text).await?;
	Ok(Outcome::sessions(vec![summary(created, &target.name, true)]))
}

async fn graph(source: &Source<'_>, projects: &[Project], project: &str, name: &str) -> Result<Outcome> {
	let target = find_project(projects, project)?;
	let answer = source.graph(target.path.as_deref(), name).await?;
	Ok(Outcome::text(digest::cut_block(
		&answer.to_string(),
		digest::GRAPH_CHARS,
	)))
}

// One line of JSON per project where a session changed something. One that
// fails or takes too long is named, and doesn't hide the others.
async fn work_map(source: &Source<'_>, projects: &[Project]) -> Result<Outcome> {
	let deadline = tokio::time::Instant::now() + MAP_WAIT;
	let share = digest::MAP_CHARS / projects.len().max(1);
	let mut lines = Vec::new();
	for project in projects {
		let asked = source.work_map(project.path.as_deref());
		let line = match tokio::time::timeout_at(deadline, asked).await {
			Ok(Ok(map)) if map.sessions.is_empty() => continue,
			Ok(Ok(map)) => {
				serde_json::json!({ "project": project.name, "work": moon_coder::work_map::cut_short(map, share) })
			}
			Ok(Err(err)) => serde_json::json!({ "project": project.name, "error": err.to_string() }),
			Err(_) => serde_json::json!({ "project": project.name, "error": "It took too long. Ask again." }),
		};
		lines.push(line.to_string());
	}
	Ok(Outcome::text(lines.join("\n")))
}

// Finds the session in whichever project holds it, then acts on it.
async fn on_session(source: &Source<'_>, projects: &[Project], action: &RookAction) -> Result<Outcome> {
	let mut rows = Vec::new();
	for project in projects {
		let folder = project.path.as_deref();
		let (summaries, running) = source.sessions(folder).await?;
		let mut facts = match action {
			RookAction::List => source.facts(folder).await,
			_ => Vec::new(),
		};
		for found in summaries {
			let live = running.contains(&found.id);
			let wanted = match action {
				RookAction::Send { id, .. }
				| RookAction::Stop { id, .. }
				| RookAction::Inspect { id, .. }
				| RookAction::Archive { id, .. }
				| RookAction::SetAside { id, .. }
				| RookAction::SetPullAside { id, .. }
				| RookAction::Detail { id, .. } => id,
				_ => {
					let mut row = summary(found, &project.name, live);
					row.facts = facts
						.iter()
						.position(|facts| facts.id == row.id)
						.map(|index| facts.swap_remove(index));
					rows.push(row);
					continue;
				}
			};
			if found.id == *wanted {
				return act_on(source, folder, found, &project.name, live, action).await;
			}
		}
	}
	ensure!(matches!(action, RookAction::List), "Session is no longer available");
	Ok(Outcome {
		sessions: rows,
		projects: projects.iter().map(|project| project.name.clone()).collect(),
		..Outcome::default()
	})
}

async fn facts_for(source: &Source<'_>, folder: Option<&str>, id: &str) -> Option<RookFacts> {
	let facts = source.facts(folder).await;
	facts.into_iter().find(|facts| facts.id == id)
}

async fn has_active_goal(source: &Source<'_>, folder: Option<&str>, id: &str) -> bool {
	let facts = facts_for(source, folder, id).await;
	facts
		.and_then(|facts| facts.goal)
		.is_some_and(|goal| goal.status == "active")
}

async fn act_on(
	source: &Source<'_>,
	folder: Option<&str>,
	found: SessionSummary,
	project: &str,
	live: bool,
	action: &RookAction,
) -> Result<Outcome> {
	match action {
		RookAction::Stop { .. } => {
			// Between two turns, a stop keeps the goal from starting the next.
			ensure!(
				live || has_active_goal(source, folder, &found.id).await,
				"Session is no longer running"
			);
			source.abort(&found.id).await?;
			Ok(Outcome::default())
		}
		RookAction::Archive { .. } => {
			ensure!(!live, "The session is working. Stop it first");
			source.archive(folder, &found.id).await?;
			Ok(Outcome::default())
		}
		RookAction::SetAside { .. } => {
			source.set_aside(folder, &found.id).await?;
			Ok(Outcome::default())
		}
		RookAction::SetPullAside { url, .. } => {
			source.set_pull_aside(folder, &found.id, url).await?;
			Ok(Outcome::default())
		}
		RookAction::Send { text, .. } => {
			// Mounts the session if it is cold, so the message has somewhere to land.
			source.events(folder, &found.id, 1).await?;
			ensure!(!found.archived, "Unarchive the session before sending");
			source.send(&found.id, text).await?;
			Ok(Outcome::default())
		}
		RookAction::Detail { item, .. } => {
			let events = source.events(folder, &found.id, HISTORY_EVENTS).await?;
			Ok(Outcome::text(digest::detail(&events, item)?))
		}
		_ => {
			let events = source.events(folder, &found.id, HISTORY_EVENTS).await?;
			let mut info = summary(found, project, live);
			info.digest = Some(digest::digest(&events));
			// After the read, which mounted the chat.
			info.facts = facts_for(source, folder, &info.id).await;
			Ok(Outcome::sessions(vec![info]))
		}
	}
}

async fn handle(source: Source<'_>, action: RookAction) -> Result<Outcome> {
	let snapshot = source.snapshot().await?;
	check(&action, &snapshot.id)?;
	let projects = projects_of(snapshot);
	match &action {
		RookAction::Start { project, text, .. } => start(&source, &projects, project, text).await,
		RookAction::Graph { project, name, .. } => graph(&source, &projects, project, name).await,
		RookAction::Map { .. } => work_map(&source, &projects).await,
		RookAction::Board { ask, .. } => Ok(Outcome::text(source.board(ask).await?.to_string())),
		RookAction::PullRequests { .. } => Ok(Outcome {
			pull_requests: source.pull_requests().await?,
			..Outcome::default()
		}),
		_ => on_session(&source, &projects, &action).await,
	}
}

type Reply = Result<Outcome, String>;

async fn serve(mut stream: UnixStream, coder: CoderHandle, registry: Arc<WorkspaceRegistry>) -> Result<()> {
	let mut data = Vec::new();
	timeout(WAIT, (&mut stream).take(LIMIT + 1).read_to_end(&mut data)).await??;
	ensure!(data.len() as u64 <= LIMIT, "Request too large");
	let action = serde_json::from_slice(&data)?;
	let reply: Reply = handle(Source::Headless(&coder, &registry), action)
		.await
		.map_err(|e| e.to_string());
	stream.write_all(&serde_json::to_vec(&reply)?).await?;
	Ok(())
}

pub async fn listen(dir: Utf8PathBuf, coder: CoderHandle, registry: Arc<WorkspaceRegistry>) -> Result<()> {
	let path = socket(&dir, &registry.workspace_id().await)?;
	listen_on(path, |stream| serve(stream, coder.clone(), registry.clone())).await
}

async fn listen_on<F>(path: Utf8PathBuf, handle: impl Fn(UnixStream) -> F) -> Result<()>
where
	F: std::future::Future<Output = Result<()>> + Send + 'static,
{
	use std::os::unix::fs::{MetadataExt, PermissionsExt};
	// The workspace already owns the instance lock. Never unlink a regular file.
	if let Ok(meta) = tokio::fs::symlink_metadata(&path).await {
		use std::os::unix::fs::FileTypeExt;
		ensure!(meta.file_type().is_socket(), "Unexpected file at {path}");
		tokio::fs::remove_file(&path).await?;
	}
	let listener = UnixListener::bind(&path)?;
	tokio::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).await?;
	let owner = tokio::fs::metadata(&path).await?.uid();
	loop {
		let (stream, _) = listener.accept().await?;
		if stream.peer_cred().map(|c| c.uid()).ok() != Some(owner) {
			continue;
		}
		let request = handle(stream);
		tokio::spawn(async move {
			if let Err(err) = request.await {
				tracing::debug!(%err, "Rook assistant disconnected");
			}
		});
	}
}

async fn call(path: &Utf8Path, action: &RookAction) -> Result<Outcome> {
	let data = serde_json::to_vec(action)?;
	ensure!(data.len() as u64 <= LIMIT, "Message too long");
	let mut stream = match UnixStream::connect(path).await {
		Ok(stream) => stream,
		Err(e)
			if matches!(
				e.kind(),
				std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
			) =>
		{
			let desktop_path = path.with_file_name("run").join("instance.sock");
			return handle(Source::Desktop(&desktop_path), action.clone()).await;
		}
		Err(e) => return Err(e.into()),
	};
	stream.write_all(&data).await?;
	stream.shutdown().await?;
	let mut response = Vec::new();
	stream.take(16_000_000).read_to_end(&mut response).await?;
	serde_json::from_slice::<Reply>(&response)?.map_err(anyhow::Error::msg)
}

// Send, Stop, Archive, SetAside and SetPullAside answer with nothing; the rest bring something back to read.
fn returns_data(action: &RookAction) -> bool {
	!matches!(
		action,
		RookAction::List
			| RookAction::Send { .. }
			| RookAction::Stop { .. }
			| RookAction::Archive { .. }
			| RookAction::SetAside { .. }
			| RookAction::SetPullAside { .. }
	)
}

pub async fn dispatch(dir: &Utf8Path, catalog: Vec<WorkspaceMeta>, action: RookAction) -> Result<Vec<RookWorkspace>> {
	let mut results = Vec::new();
	let mut jobs = tokio::task::JoinSet::new();
	for meta in catalog.into_iter().filter(|m| m.remote.is_none()) {
		if !matches!(action, RookAction::List) && check(&action, &meta.id).is_err() {
			continue;
		}
		let path = socket(dir, &meta.id)?;
		let cards = canopy::socket(dir, &meta.id)?;
		let action = action.clone();
		jobs.spawn(async move {
			let wait = match action {
				RookAction::Board { .. } => BOARD_WAIT,
				RookAction::PullRequests { .. } => PULLS_WAIT,
				_ => WAIT,
			};
			let result = timeout(wait, call(&path, &action))
				.await
				.context("Workspace timed out")
				.and_then(|r| r);
			let unanswered = result.is_err() && canopy::is_running(&cards).await;
			(meta, result, unanswered)
		});
	}
	while let Some(job) = jobs.join_next().await {
		let (meta, result, unanswered) = job?;
		if !matches!(action, RookAction::List) {
			let outcome = result?;
			if returns_data(&action) {
				return Ok(vec![RookWorkspace {
					id: meta.id,
					name: meta.name,
					sessions: outcome.sessions,
					error: None,
					unanswered: false,
					text: outcome.text,
					projects: Vec::new(),
					pull_requests: outcome.pull_requests,
				}]);
			}
			return Ok(Vec::new());
		}
		let (sessions, projects, error) = match result {
			Ok(outcome) => (outcome.sessions, outcome.projects, None),
			Err(err) => {
				let rows = saved(dir, &meta.id).await.unwrap_or_default();
				(rows, Vec::new(), Some(err.to_string()))
			}
		};
		results.push(RookWorkspace {
			id: meta.id,
			name: meta.name,
			sessions,
			error,
			unanswered,
			text: None,
			projects,
			pull_requests: Vec::new(),
		});
	}
	if !matches!(action, RookAction::List) {
		bail!("Unknown or unavailable workspace");
	}
	results.sort_by(|a, b| a.name.cmp(&b.name));
	Ok(results)
}

pub async fn stdio(dir: &Utf8Path, catalog: Vec<WorkspaceMeta>) -> Result<()> {
	let mut input = Vec::new();
	tokio::io::stdin().take(LIMIT + 1).read_to_end(&mut input).await?;
	ensure!(input.len() as u64 <= LIMIT, "Request too large");
	let result = dispatch(dir, catalog, serde_json::from_slice(&input)?).await?;
	println!("{}", serde_json::to_string(&result)?);
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn meta(id: &str) -> WorkspaceMeta {
		serde_json::from_value(serde_json::json!({"id":id,"name":id,"last_active_at":0})).unwrap()
	}

	#[test]
	fn targets_are_scoped() {
		assert!(socket(Utf8Path::new("/tmp"), "../escape").is_err());
		let stop = RookAction::Stop {
			workspace: "one".into(),
			id: "target".into(),
		};
		assert!(check(&stop, "two").is_err());
		assert!(check(&stop, "one").is_ok());
		let empty = RookAction::Send {
			workspace: "one".into(),
			id: "target".into(),
			text: " ".into(),
		};
		assert!(check(&empty, "one").is_err());
		assert!(serde_json::from_str::<RookAction>(r#"{"kind":"stop","workspace":"one"}"#).is_err());
	}

	#[tokio::test]
	async fn list_survives_closed_workspace_and_send_reaches_only_its_owner() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		std::fs::create_dir(root.join("live")).unwrap();
		let listener = UnixListener::bind(socket(root, "live").unwrap()).unwrap();
		let server = tokio::spawn(async move {
			for index in 0..2 {
				let (mut stream, _) = listener.accept().await.unwrap();
				let mut input = Vec::new();
				stream.read_to_end(&mut input).await.unwrap();
				let action = serde_json::from_slice::<RookAction>(&input).unwrap();
				if index == 0 {
					assert!(matches!(action, RookAction::List));
				} else {
					assert!(matches!(action,RookAction::Send { id, text, .. } if id=="s1" && text=="hello\nworld"));
				}
				stream
					.write_all(br#"{"Ok":{"sessions":[],"text":null}}"#)
					.await
					.unwrap();
			}
		});
		let catalog = vec![meta("closed"), meta("live")];
		let rows = dispatch(root, catalog.clone(), RookAction::List).await.unwrap();
		assert_eq!(rows.len(), 2);
		assert!(rows[0].error.is_some());
		assert!(rows[1].error.is_none());
		dispatch(
			root,
			catalog,
			RookAction::Send {
				workspace: "live".into(),
				id: "s1".into(),
				text: "hello\nworld".into(),
			},
		)
		.await
		.unwrap();
		server.await.unwrap();
	}

	#[tokio::test]
	async fn a_workspace_that_closes_mid_request_leaves_the_others_listed() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		for id in ["closing", "live"] {
			std::fs::create_dir(root.join(id)).unwrap();
		}
		let closing = UnixListener::bind(socket(root, "closing").unwrap()).unwrap();
		let live = UnixListener::bind(socket(root, "live").unwrap()).unwrap();
		tokio::spawn(async move {
			let (stream, _) = closing.accept().await.unwrap();
			drop(stream);
		});
		tokio::spawn(async move {
			let (mut stream, _) = live.accept().await.unwrap();
			let mut input = Vec::new();
			stream.read_to_end(&mut input).await.unwrap();
			let reply = br#"{"Ok":{"sessions":[{"id":"s","title":"T","project":"p","digest":null,"running":true,"failed":false,"interrupted":false,"archived":false,"updated_at_ms":1,"facts":{"id":"s","state":"waiting_for_owner"}}]}}"#;
			stream.write_all(reply).await.unwrap();
		});
		let rows = dispatch(root, vec![meta("closing"), meta("live")], RookAction::List)
			.await
			.unwrap();
		assert!(rows[0].error.is_some());
		let facts = rows[1].sessions[0].facts.as_ref().unwrap();
		assert_eq!(facts.state, moon_protocol::assistant::RookState::WaitingForOwner);
	}

	#[tokio::test]
	async fn desktop_targets_the_requested_session_and_rejects_unknown_ids() {
		use moon_protocol::focus_socket::{encode_rpc_response, RpcRequest, RpcResponse};
		use serde_json::json;
		use tokio::io::{AsyncBufReadExt, BufReader};

		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		std::fs::create_dir_all(root.join("live/run")).unwrap();
		let listener = UnixListener::bind(root.join("live/run/instance.sock")).unwrap();
		let server = tokio::spawn(async move {
			let mut writes = Vec::new();
			loop {
				let (mut stream, _) = listener.accept().await.unwrap();
				let mut lines = BufReader::new(&mut stream).lines();
				assert_eq!(lines.next_line().await.unwrap().as_deref(), Some("R"));
				let req: RpcRequest = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
				let reply = match req.method.as_str() {
					"workspace_snapshot" => json!({"id":"live","folders":[]}),
					"coder_list_sessions" => json!([
						{"id":"visible","title":"Current","created_at_ms":1,"updated_at_ms":1},
						{"id":"target","title":"Background","created_at_ms":2,"updated_at_ms":2}
					]),
					"coder_running_sessions" => json!(["target"]),
					"coder_open_session" => {
						assert_eq!(req.params["id"], "target");
						json!({"events":[]})
					}
					"coder_send" | "coder_abort" => {
						writes.push((req.method, req.params));
						json!(null)
					}
					other => panic!("Unexpected desktop RPC {other}"),
				};
				stream
					.write_all(&encode_rpc_response(&RpcResponse::ok(reply)))
					.await
					.unwrap();
				if writes.len() == 2 {
					return writes;
				}
			}
		});
		let send = |id: &str| RookAction::Send {
			workspace: "live".into(),
			id: id.into(),
			text: "new instructions".into(),
		};
		assert!(dispatch(root, vec![meta("live")], send("unknown")).await.is_err());
		dispatch(root, vec![meta("live")], send("target")).await.unwrap();
		let stop = RookAction::Stop {
			workspace: "live".into(),
			id: "target".into(),
		};
		dispatch(root, vec![meta("live")], stop).await.unwrap();
		assert_eq!(
			server.await.unwrap(),
			vec![
				(
					"coder_send".into(),
					json!({"session_id":"target","text":"new instructions"})
				),
				("coder_abort".into(), json!({"session_id":"target"}))
			]
		);
	}

	// Serves the desktop RPCs of one workspace and records every call.
	async fn desktop_double(
		root: &Utf8Path,
		reply: impl Fn(&str, &serde_json::Value) -> serde_json::Value + Send + 'static,
		calls: usize,
	) -> tokio::task::JoinHandle<Vec<(String, serde_json::Value)>> {
		use moon_protocol::focus_socket::{encode_rpc_response, RpcRequest, RpcResponse};
		use tokio::io::{AsyncBufReadExt, BufReader};
		std::fs::create_dir_all(root.join("live/run")).unwrap();
		let listener = UnixListener::bind(root.join("live/run/instance.sock")).unwrap();
		tokio::spawn(async move {
			let mut seen = Vec::new();
			while seen.len() < calls {
				let (mut stream, _) = listener.accept().await.unwrap();
				let mut lines = BufReader::new(&mut stream).lines();
				lines.next_line().await.unwrap();
				let req: RpcRequest = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
				let answer = reply(&req.method, &req.params);
				seen.push((req.method, req.params));
				stream
					.write_all(&encode_rpc_response(&RpcResponse::ok(answer)))
					.await
					.unwrap();
			}
			seen
		})
	}

	fn snapshot() -> serde_json::Value {
		serde_json::json!({"id":"live","folders":[{"path":"/p/app","name":"app","host":"local","origin":{"kind":"user_picked"}}]})
	}

	#[tokio::test]
	async fn inspect_sends_a_digest_and_never_the_transcript() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		let huge = "z".repeat(200_000);
		let events = serde_json::json!([
			{"kind":"user_message","id":"u","text":"fix it"},
			{"kind":"tool_call","id":"c1","name":"read_file","args":{"path":"a.rs"}},
			{"kind":"tool_result","id":"c1","result":huge,"is_error":false},
			{"kind":"assistant_message_end","id":"a","text":huge}
		]);
		let server = desktop_double(
			root,
			move |method, _| match method {
				"workspace_snapshot" => snapshot(),
				"coder_list_sessions" => serde_json::json!([{"id":"s1","title":"T","created_at_ms":1,"updated_at_ms":1}]),
				"coder_running_sessions" => serde_json::json!(["s1"]),
				"coder_open_session" => serde_json::json!({"events":events}),
				"coder_session_facts" => serde_json::json!([
					{"id":"s1","state":"stalled","goal":{"text":"ship","status":"stuck","note":"A turn failed."}}
				]),
				other => panic!("Unexpected {other}"),
			},
			5,
		)
		.await;
		let action = RookAction::Inspect {
			workspace: "live".into(),
			id: "s1".into(),
		};
		let rows = dispatch(root, vec![meta("live")], action).await.unwrap();
		server.await.unwrap();
		let wire = serde_json::to_string(&rows).unwrap();
		assert!(wire.len() < 2000, "{} bytes crossed", wire.len());
		let digest = rows[0].sessions[0].digest.as_ref().unwrap();
		assert_eq!(digest.ask, "fix it");
		assert_eq!(digest.calls[0].target, "a.rs");
		assert!(rows[0].sessions[0].running);
		let facts = rows[0].sessions[0].facts.as_ref().unwrap();
		assert_eq!(facts.goal.as_ref().unwrap().status, "stuck");
	}

	#[tokio::test]
	async fn the_board_and_archiving_reach_the_workspace() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		let server = desktop_double(
			root,
			|method, params| match method {
				"workspace_snapshot" => snapshot(),
				"coder_board" => serde_json::json!({ "asked": params["ask"]["kind"] }),
				"coder_list_sessions" => serde_json::json!([
					{"id":"s1","title":"T","created_at_ms":1,"updated_at_ms":1},
					{"id":"s2","title":"T","created_at_ms":1,"updated_at_ms":1}
				]),
				"coder_running_sessions" => serde_json::json!(["s2"]),
				"coder_set_session_archived" => {
					assert_eq!((&params["id"], &params["archived"]), (&"s1".into(), &true.into()));
					serde_json::json!(null)
				}
				other => panic!("Unexpected {other}"),
			},
			9,
		)
		.await;
		let board = RookAction::Board {
			workspace: "live".into(),
			ask: BoardAsk::Read,
		};
		let rows = dispatch(root, vec![meta("live")], board).await.unwrap();
		assert_eq!(rows[0].text.as_deref(), Some(r#"{"asked":"read"}"#));
		let archive = |id: &str| RookAction::Archive {
			workspace: "live".into(),
			id: id.into(),
		};
		dispatch(root, vec![meta("live")], archive("s1")).await.unwrap();
		let err = dispatch(root, vec![meta("live")], archive("s2")).await.unwrap_err();
		assert!(format!("{err:#}").contains("Stop it first"), "{err:#}");
		server.await.unwrap();
	}

	#[tokio::test]
	async fn setting_aside_reaches_only_the_named_workspace_and_session() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		let server = desktop_double(
			root,
			|method, _| match method {
				"workspace_snapshot" => snapshot(),
				"coder_list_sessions" => serde_json::json!([
					{"id":"s1","title":"T","created_at_ms":1,"updated_at_ms":1},
					{"id":"s2","title":"T","created_at_ms":1,"updated_at_ms":1}
				]),
				"coder_running_sessions" => serde_json::json!([]),
				"coder_set_aside_stalled" => serde_json::json!(null),
				other => panic!("Unexpected {other}"),
			},
			4,
		)
		.await;
		let action = RookAction::SetAside {
			workspace: "live".into(),
			id: "s2".into(),
		};
		let rows = dispatch(root, vec![meta("live"), meta("other")], action).await.unwrap();
		assert!(rows.is_empty());
		let seen = server.await.unwrap();
		assert_eq!(
			seen[3],
			(
				"coder_set_aside_stalled".to_owned(),
				serde_json::json!({"folder":"/p/app","id":"s2"})
			)
		);
	}

	#[tokio::test]
	async fn pull_requests_and_setting_one_aside_reach_the_workspace() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		let listed = serde_json::json!([
			{"session":"s1","url":"https://forge.example/o/r/pulls/7","title":"T","since_ms":1,"problem":null}
		]);
		let server = desktop_double(
			root,
			move |method, _| match method {
				"workspace_snapshot" => snapshot(),
				"coder_pull_requests" => listed.clone(),
				"coder_list_sessions" => serde_json::json!([{"id":"s1","title":"T","created_at_ms":1,"updated_at_ms":1}]),
				"coder_running_sessions" => serde_json::json!([]),
				"coder_set_pull_aside" => serde_json::json!(null),
				other => panic!("Unexpected {other}"),
			},
			6,
		)
		.await;
		let action = RookAction::PullRequests {
			workspace: "live".into(),
		};
		let rows = dispatch(root, vec![meta("live"), meta("other")], action).await.unwrap();
		assert_eq!(rows[0].pull_requests[0].session, "s1");
		let action = RookAction::SetPullAside {
			workspace: "live".into(),
			id: "s1".into(),
			url: "https://forge.example/o/r/pulls/7".into(),
		};
		assert!(dispatch(root, vec![meta("live")], action).await.unwrap().is_empty());
		let seen = server.await.unwrap();
		assert_eq!(
			seen[5],
			(
				"coder_set_pull_aside".to_owned(),
				serde_json::json!({"folder":"/p/app","id":"s1","url":"https://forge.example/o/r/pulls/7"})
			)
		);
	}

	#[tokio::test]
	async fn detail_and_graph_answers_are_capped() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		let huge = "q".repeat(100_000);
		let events = serde_json::json!([
			{"kind":"tool_call","id":"c1","name":"read_file","args":{"path":"a.rs"}},
			{"kind":"tool_result","id":"c1","result":huge,"is_error":false}
		]);
		let graph = serde_json::json!({"matches":[{"is":huge}],"found":1});
		let server = desktop_double(
			root,
			move |method, _| match method {
				"workspace_snapshot" => snapshot(),
				"coder_list_sessions" => serde_json::json!([{"id":"s1","title":"T","created_at_ms":1,"updated_at_ms":1}]),
				"coder_running_sessions" => serde_json::json!([]),
				"coder_open_session" => serde_json::json!({"events":events}),
				"coder_code_graph" => graph.clone(),
				other => panic!("Unexpected {other}"),
			},
			6,
		)
		.await;
		let detail = RookAction::Detail {
			workspace: "live".into(),
			id: "s1".into(),
			item: "c1".into(),
		};
		let rows = dispatch(root, vec![meta("live")], detail).await.unwrap();
		assert!(rows[0].text.as_ref().unwrap().chars().count() <= digest::DETAIL_CHARS + 10);
		let graph = RookAction::Graph {
			workspace: "live".into(),
			project: "app".into(),
			name: "load".into(),
		};
		let rows = dispatch(root, vec![meta("live")], graph).await.unwrap();
		assert!(rows[0].text.as_ref().unwrap().chars().count() <= digest::GRAPH_CHARS + 10);
		let seen = server.await.unwrap();
		assert_eq!(
			seen.last().unwrap(),
			&(
				"coder_code_graph".to_owned(),
				serde_json::json!({"folder":"/p/app","name":"load"})
			)
		);
	}

	#[tokio::test]
	async fn the_work_map_names_its_project_and_is_capped() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		let work = moon_protocol::work_map::SessionWork {
			session: "s1".into(),
			changed: vec!["q".repeat(100_000)],
			..Default::default()
		};
		let map = serde_json::json!(WorkMap {
			has_graph: true,
			sessions: vec![work],
			more_sessions: 0
		});
		let server = desktop_double(
			root,
			move |method, _| match method {
				"workspace_snapshot" => snapshot(),
				"coder_work_map" => map.clone(),
				other => panic!("Unexpected {other}"),
			},
			2,
		)
		.await;
		let action = RookAction::Map {
			workspace: "live".into(),
		};
		let rows = dispatch(root, vec![meta("live"), meta("other")], action).await.unwrap();
		let text = rows[0].text.as_ref().unwrap();
		// Still whole JSON, which says what it left out.
		let told: serde_json::Value = serde_json::from_str(text).unwrap();
		assert_eq!(told["project"], "app");
		assert_eq!(told["work"]["more_sessions"], 1);
		let seen = server.await.unwrap();
		assert_eq!(
			seen[1],
			("coder_work_map".to_owned(), serde_json::json!({"folder":"/p/app"}))
		);
	}

	#[tokio::test]
	async fn a_project_that_fails_is_named_and_hides_no_other() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		let work = moon_protocol::work_map::SessionWork {
			session: "s1".into(),
			..Default::default()
		};
		let map = serde_json::json!(WorkMap {
			sessions: vec![work],
			..WorkMap::default()
		});
		let server = desktop_double(
			root,
			move |_, params| match params["folder"].as_str().unwrap() {
				"/p/app" => serde_json::json!("no map"),
				_ => map.clone(),
			},
			2,
		)
		.await;
		let socket = root.join("live/run/instance.sock");
		let project = |name: &str| Project {
			path: Some(format!("/p/{name}")),
			name: name.into(),
		};
		let projects = [project("app"), project("site")];
		let told = work_map(&Source::Desktop(&socket), &projects)
			.await
			.unwrap()
			.text
			.unwrap();
		server.await.unwrap();
		let lines: Vec<serde_json::Value> = told.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
		assert_eq!(lines[0]["project"], "app");
		assert!(lines[0]["error"].is_string());
		assert_eq!(lines[1]["work"]["sessions"][0]["session"], "s1");
	}

	#[tokio::test]
	async fn start_opens_a_session_in_the_named_project_then_sends_the_first_message() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		let server = desktop_double(
			root,
			|method, _| match method {
				"workspace_snapshot" => snapshot(),
				"coder_new_session" => serde_json::json!({"id":"new","title":"","created_at_ms":1,"updated_at_ms":1}),
				"coder_send" => serde_json::json!(null),
				other => panic!("Unexpected {other}"),
			},
			3,
		)
		.await;
		let start = |project: &str| RookAction::Start {
			workspace: "live".into(),
			project: project.into(),
			text: "do the thing".into(),
		};
		let rows = dispatch(root, vec![meta("live")], start("app")).await.unwrap();
		assert_eq!(rows[0].sessions[0].id, "new");
		assert!(rows[0].sessions[0].running);
		let seen = server.await.unwrap();
		assert_eq!(
			seen[1],
			("coder_new_session".to_owned(), serde_json::json!({"folder":"/p/app"}))
		);
		assert_eq!(
			seen[2],
			(
				"coder_send".to_owned(),
				serde_json::json!({"session_id":"new","text":"do the thing"})
			)
		);
	}

	#[tokio::test]
	async fn start_refuses_an_unknown_project_before_creating_anything() {
		let temp = tempfile::tempdir().unwrap();
		let root = Utf8Path::from_path(temp.path()).unwrap();
		let server = desktop_double(
			root,
			|method, _| match method {
				"workspace_snapshot" => snapshot(),
				other => panic!("Unexpected {other}"),
			},
			1,
		)
		.await;
		let action = RookAction::Start {
			workspace: "live".into(),
			project: "nope".into(),
			text: "x".into(),
		};
		let err = dispatch(root, vec![meta("live")], action).await.unwrap_err();
		assert!(err.to_string().contains("Unknown project `nope`") && err.to_string().contains("app"));
		server.await.unwrap();
	}

	// The headless path: a real coder and workspace registry, no desktop.
	#[tokio::test]
	async fn headless_workspace_lists_starts_and_looks_up_without_a_desktop() {
		keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
		let folder_dir = tempfile::tempdir().unwrap();
		let folder = Utf8PathBuf::from_path_buf(moon_gate::canonical(folder_dir.path()).unwrap()).unwrap();
		let registry = Arc::new(WorkspaceRegistry::new("headless".into()));
		registry.add_folder(folder.clone()).await.unwrap();
		registry.set_active_folder(folder.as_str()).await.unwrap();
		let data = tempfile::tempdir().unwrap();
		let at = |name: &str| Utf8PathBuf::from_path_buf(data.path().join(name)).unwrap();
		let coder = CoderHandle::new(
			registry.clone(),
			at("workspaces"),
			at("coder-sessions"),
			at("summaries"),
			moon_coder::CoderModels::default(),
			Arc::new(moon_terminal::TerminalRegistry::default()),
		)
		.unwrap();
		let source = || Source::Headless(&coder, &registry);
		let project = folder.file_name().unwrap().to_owned();

		let graph = RookAction::Graph {
			workspace: "headless".into(),
			project: project.clone(),
			name: "x".into(),
		};
		let err = handle(source(), graph).await.unwrap_err();
		assert!(err.to_string().to_lowercase().contains("sandbox"), "{err}");

		// A project nobody worked on has no line.
		let map = RookAction::Map {
			workspace: "headless".into(),
		};
		assert_eq!(handle(source(), map).await.unwrap().text.as_deref(), Some(""));

		let wrong = RookAction::Inspect {
			workspace: "other".into(),
			id: "s".into(),
		};
		assert!(handle(source(), wrong).await.is_err());

		let listed = handle(source(), RookAction::List).await.unwrap();
		assert_eq!(listed.projects, std::slice::from_ref(&project));
		assert!(listed.sessions.is_empty());

		// The chat the owner has open stays the visible one.
		let open_chat = || async { coder.active_session().await.map(|s| s.id) };
		let before = open_chat().await;
		let start = RookAction::Start {
			workspace: "headless".into(),
			project,
			text: "hello".into(),
		};
		// Without an account the turn fails, but the session was opened in the project.
		let _ = handle(source(), start).await;
		assert_eq!(open_chat().await, before);
	}
}
