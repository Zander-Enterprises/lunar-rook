//! One same-user endpoint per running workspace, outside the socket directory
//! mounted into dev containers. Reading sessions never attaches a desktop.
#![cfg(unix)]

mod canopy;
pub use canopy::{canopy, listen_canopy};

use anyhow::{bail, ensure, Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use moon_coder::{CoderEvent, CoderHandle, SessionSummary};
use moon_core::WorkspaceRegistry;
use moon_protocol::assistant::{RookAction, RookSession, RookWorkspace};
use moon_protocol::workspace::{validate_workspace_id, FolderOrigin, WorkspaceMeta};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::time::timeout;

const LIMIT: u64 = 65536;
const WAIT: Duration = Duration::from_secs(12);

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
		preview: None,
		failed: s.last_error,
		interrupted: s.interrupted,
		archived: s.archived,
		updated_at_ms: s.updated_at_ms,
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
	match action {
		RookAction::List => return Ok(()),
		RookAction::Inspect { workspace, id }
		| RookAction::Send { workspace, id, .. }
		| RookAction::Stop { workspace, id } => {
			ensure!(
				workspace == workspace_id && !id.is_empty(),
				"Wrong workspace or empty session id"
			);
		}
	}
	if let RookAction::Send { text, .. } = action {
		ensure!(!text.trim().is_empty(), "Message is empty");
	}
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

async fn handle(source: Source<'_>, action: RookAction) -> Result<Vec<RookSession>> {
	use serde_json::json;
	let snapshot: moon_protocol::workspace::Workspace = match source {
		Source::Headless(_, registry) => registry.snapshot().await,
		Source::Desktop(socket) => serde_json::from_value(desktop(socket, "workspace_snapshot", json!({})).await?)?,
	};
	check(&action, &snapshot.id)?;
	let mut projects = snapshot
		.folders
		.into_iter()
		.filter(|f| f.origin == FolderOrigin::UserPicked)
		.map(|f| (Some(f.path), f.name))
		.collect::<Vec<_>>();
	if projects.is_empty() {
		projects.push((None, "Scratch".to_owned()));
	}
	let mut rows = Vec::new();
	for (path, project) in projects {
		let folder = path.as_deref();
		let (summaries, running): (Vec<SessionSummary>, Vec<String>) = match source {
			Source::Headless(coder, _) => (
				coder.list_sessions_in(folder).await?,
				coder.running_sessions_in(folder).await,
			),
			Source::Desktop(socket) => {
				let params = json!({"folder":folder});
				(
					serde_json::from_value(desktop(socket, "coder_list_sessions", params.clone()).await?)?,
					serde_json::from_value(desktop(socket, "coder_running_sessions", params).await?)?,
				)
			}
		};
		for s in summaries {
			let live = running.contains(&s.id);
			let id = match &action {
				RookAction::List => {
					rows.push(summary(s, &project, live));
					continue;
				}
				RookAction::Send { id, .. } | RookAction::Stop { id, .. } | RookAction::Inspect { id, .. } => id,
			};
			if s.id != *id {
				continue;
			}
			if matches!(action, RookAction::Stop { .. }) {
				ensure!(live, "Session is no longer running");
				match source {
					Source::Headless(coder, _) => coder.abort_session(id).await,
					Source::Desktop(socket) => {
						desktop(socket, "coder_abort", json!({"session_id":id})).await?;
					}
				}
				return Ok(vec![]);
			}
			// Observe mounts a cold session without moving the owner's active chat.
			let events: Vec<CoderEvent> = match source {
				Source::Headless(coder, _) => coder.observe_session_in(folder, id.clone(), Some(40)).await?.events,
				Source::Desktop(socket) => {
					let mut view = desktop(
						socket,
						"coder_open_session",
						json!({"folder":folder,"id":id,"max_events":40}),
					)
					.await?;
					serde_json::from_value(view["events"].take())?
				}
			};
			if let RookAction::Send { text, .. } = &action {
				ensure!(!s.archived, "Unarchive the session before sending");
				match source {
					Source::Headless(coder, _) => {
						coder.send_to_as_user(id, text.clone(), Vec::new()).await?;
					}
					Source::Desktop(socket) => {
						desktop(socket, "coder_send", json!({"session_id":id,"text":text})).await?;
					}
				}
				return Ok(vec![]);
			}
			let mut info = summary(s, &project, live);
			info.preview = events.into_iter().rev().find_map(|event| match event {
				CoderEvent::AssistantMessageEnd { text, .. } if !text.trim().is_empty() => {
					Some(text.chars().take(2000).collect())
				}
				_ => None,
			});
			return Ok(vec![info]);
		}
	}
	ensure!(matches!(action, RookAction::List), "Session is no longer available");
	Ok(rows)
}

type Reply = Result<Vec<RookSession>, String>;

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

async fn call(path: &Utf8Path, action: &RookAction) -> Result<Vec<RookSession>> {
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

pub async fn dispatch(dir: &Utf8Path, catalog: Vec<WorkspaceMeta>, action: RookAction) -> Result<Vec<RookWorkspace>> {
	let mut results = Vec::new();
	let mut jobs = tokio::task::JoinSet::new();
	for meta in catalog.into_iter().filter(|m| m.remote.is_none()) {
		if !matches!(action, RookAction::List) && check(&action, &meta.id).is_err() {
			continue;
		}
		let path = socket(dir, &meta.id)?;
		let action = action.clone();
		jobs.spawn(async move {
			let result = timeout(WAIT, call(&path, &action))
				.await
				.context("Workspace timed out")
				.and_then(|r| r);
			(meta, result)
		});
	}
	while let Some(job) = jobs.join_next().await {
		let (meta, result) = job?;
		if !matches!(action, RookAction::List) {
			let sessions = result?;
			if matches!(action, RookAction::Inspect { .. }) {
				return Ok(vec![RookWorkspace {
					id: meta.id,
					name: meta.name,
					sessions,
					error: None,
				}]);
			}
			return Ok(Vec::new());
		}
		let (sessions, error) = match result {
			Ok(rows) => (rows, None),
			Err(err) => {
				let rows = saved(dir, &meta.id).await.unwrap_or_default();
				(rows, Some(err.to_string()))
			}
		};
		results.push(RookWorkspace {
			id: meta.id,
			name: meta.name,
			sessions,
			error,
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
				stream.write_all(br#"{"Ok":[]}"#).await.unwrap();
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
}
