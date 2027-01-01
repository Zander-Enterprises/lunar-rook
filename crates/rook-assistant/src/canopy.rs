// Canopy permissions stay on a same-user socket outside the container's
// run directory. No SSH, companion RPC or saved-session fallback.
use super::{listen_on, validate_workspace_id, LIMIT};
use anyhow::{bail, ensure, Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use moon_coder::CoderHandle;
use moon_protocol::assistant::{CanopyCard, CanopyCards, CanopyRequest};
use moon_protocol::workspace::WorkspaceMeta;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::timeout;

type Reply = Result<Vec<CanopyCard>, String>;
const WAIT: Duration = Duration::from_secs(3);

pub(super) fn socket(dir: &Utf8Path, workspace: &str) -> Result<Utf8PathBuf> {
	validate_workspace_id(workspace)?;
	Ok(dir.join(workspace).join("canopy.sock"))
}

/// Whether a workspace runs, also when it hangs. A closed one has no listener.
/// Desktop windows and headless workspaces both listen on this socket.
pub(super) async fn is_running(socket: &Utf8Path) -> bool {
	UnixStream::connect(socket).await.is_ok()
}

pub async fn listen_canopy(dir: Utf8PathBuf, coder: CoderHandle) -> Result<()> {
	let path = socket(&dir, &coder.workspace_id().await)?;
	listen_on(path, |stream| serve(stream, coder.clone())).await
}

async fn serve(mut stream: UnixStream, coder: CoderHandle) -> Result<()> {
	let mut data = Vec::new();
	timeout(WAIT, (&mut stream).take(LIMIT + 1).read_to_end(&mut data)).await??;
	ensure!(data.len() as u64 <= LIMIT, "Request too large");
	let reply: Reply = match serde_json::from_slice(&data)? {
		CanopyRequest::List => Ok(coder.canopy_cards().await),
		CanopyRequest::Decide {
			workspace,
			session,
			call_id,
			answers,
		} => coder
			.canopy_decide(&workspace, &session, &call_id, &answers)
			.await
			.map(|()| Vec::new())
			.map_err(|refusal| refusal.to_string()),
	};
	stream.write_all(&serde_json::to_vec(&reply)?).await?;
	Ok(())
}

async fn call(path: &Utf8Path, request: &CanopyRequest) -> Result<Vec<CanopyCard>> {
	let mut stream = UnixStream::connect(path).await?;
	stream.write_all(&serde_json::to_vec(request)?).await?;
	stream.shutdown().await?;
	let mut bytes = Vec::new();
	stream.take(16_000_000).read_to_end(&mut bytes).await?;
	serde_json::from_slice::<Reply>(&bytes)?.map_err(anyhow::Error::msg)
}

pub async fn canopy(dir: &Utf8Path, catalog: Vec<WorkspaceMeta>, request: CanopyRequest) -> Result<CanopyCards> {
	let mut jobs = tokio::task::JoinSet::new();
	for meta in catalog.into_iter().filter(|meta| meta.remote.is_none()) {
		let path = socket(dir, &meta.id)?;
		if let CanopyRequest::Decide { workspace, .. } = &request {
			if workspace != &meta.id {
				continue;
			}
			// A timeout can follow a successful answer. Never retry a decision.
			timeout(WAIT, call(&path, &request))
				.await
				.context("Check the request in the IDE before retrying.")??;
			return Ok(CanopyCards::default());
		}
		jobs.spawn(async move {
			let rows = timeout(WAIT, call(&path, &CanopyRequest::List)).await;
			let rows = rows.ok().and_then(Result::ok);
			let unanswered = rows.is_none() && is_running(&path).await;
			(meta, rows, unanswered)
		});
	}
	if !matches!(request, CanopyRequest::List) {
		bail!("The local workspace is no longer available.");
	}
	let mut cards = Vec::new();
	let mut unanswered = Vec::new();
	while let Some(job) = jobs.join_next().await {
		let (meta, rows, is_silent) = job?;
		if is_silent {
			unanswered.push(meta.name.clone());
		}
		// Closed workspaces have no listener. A missing or stalled workspace
		// must never leave an old card actionable or hide another PC-local chat.
		for mut card in rows.unwrap_or_default() {
			if card.workspace == meta.id {
				card.workspace_name.clone_from(&meta.name);
				cards.push(card);
			}
		}
	}
	unanswered.sort();
	cards.sort_by(|a, b| {
		a.started_at_ms
			.cmp(&b.started_at_ms)
			.then_with(|| a.call_id.cmp(&b.call_id))
	});
	Ok(CanopyCards { cards, unanswered })
}

#[cfg(test)]
mod tests {
	use super::*;
	use moon_protocol::assistant::CanopyAnswer;
	use serde_json::json;

	#[tokio::test]
	async fn canopy_routes_only_the_selected_live_request() {
		let root = tempfile::tempdir().unwrap();
		let dir = Utf8Path::from_path(root.path()).unwrap();
		let catalog: Vec<WorkspaceMeta> = serde_json::from_value(json!([
				{"id":"closed","name":"Closed","last_active_at":0},
				{"id":"live","name":"Desktop","last_active_at":0}
		]))
		.unwrap();
		std::fs::create_dir(dir.join("live")).unwrap();
		let listener = tokio::net::UnixListener::bind(socket(dir, "live").unwrap()).unwrap();
		let server = tokio::spawn(async move {
			for (expected, reply) in [
				(
					json!({"kind":"list"}),
					json!({"Ok":[{
							"workspace":"live","workspace_name":"live","session":"one","title":"Compile",
							"call_id":"host-command:1","kind":"command","started_at_ms":1,
							"questions":[{"id":"run","question":"Run tests?","allow_multiple":false,
								"options":[{"id":"yes","label":"Run it"},{"id":"no","label":"Don't run it"}]}]
					}]}),
				),
				(
					json!({"kind":"decide","workspace":"live","session":"one","call_id":"host-command:1",
						"answers":[{"question_id":"run","selected":["no"],"free_text":""}]}),
					json!({"Ok":[]}),
				),
			] {
				let (mut stream, _) = listener.accept().await.unwrap();
				let mut data = Vec::new();
				stream.read_to_end(&mut data).await.unwrap();
				assert_eq!(serde_json::from_slice::<serde_json::Value>(&data).unwrap(), expected);
				stream.write_all(reply.to_string().as_bytes()).await.unwrap();
			}
		});
		let mut pending = canopy(dir, catalog.clone(), CanopyRequest::List).await.unwrap();
		assert!(
			pending.unanswered.is_empty(),
			"a closed workspace has nothing to answer"
		);
		assert_eq!(pending.cards.len(), 1);
		let card = pending.cards.pop().unwrap();
		assert_eq!(card.workspace_name, "Desktop");
		assert_eq!(card.questions[0].question, "Run tests?");
		let deny = CanopyRequest::Decide {
			workspace: card.workspace,
			session: card.session,
			call_id: card.call_id,
			answers: vec![CanopyAnswer {
				question_id: "run".into(),
				selected: vec!["no".into()],
				free_text: String::new(),
			}],
		};
		assert!(canopy(dir, catalog, deny).await.unwrap().cards.is_empty());
		server.await.unwrap();
	}

	async fn drops(listener: tokio::net::UnixListener) {
		loop {
			drop(listener.accept().await);
		}
	}

	#[tokio::test]
	async fn a_running_workspace_that_gives_no_answer_is_named() {
		let root = tempfile::tempdir().unwrap();
		let dir = Utf8Path::from_path(root.path()).unwrap();
		let catalog: Vec<WorkspaceMeta> = serde_json::from_value(json!([
			{"id":"closed","name":"Closed","last_active_at":0},
			{"id":"broken","name":"Broken","last_active_at":0}
		]))
		.unwrap();
		// A desktop window: its sessions are asked for over `instance.sock`.
		std::fs::create_dir_all(dir.join("broken/run")).unwrap();
		let bind = |path: Utf8PathBuf| tokio::net::UnixListener::bind(path).unwrap();
		let cards = tokio::spawn(drops(bind(socket(dir, "broken").unwrap())));
		let sessions = tokio::spawn(drops(bind(dir.join("broken/run/instance.sock"))));

		let pending = canopy(dir, catalog.clone(), CanopyRequest::List).await.unwrap();
		assert!(pending.cards.is_empty());
		assert_eq!(pending.unanswered, ["Broken"]);
		let action = moon_protocol::assistant::RookAction::List;
		let listed = crate::dispatch(dir, catalog, action).await.unwrap();
		let silent: Vec<_> = listed.iter().map(|w| (w.name.as_str(), w.unanswered)).collect();
		assert_eq!(silent, [("Broken", true), ("Closed", false)]);
		cards.abort();
		sessions.abort();
	}

	#[tokio::test]
	async fn an_answer_reaches_only_the_workspace_of_its_card() {
		let root = tempfile::tempdir().unwrap();
		let dir = Utf8Path::from_path(root.path()).unwrap();
		let catalog: Vec<WorkspaceMeta> = serde_json::from_value(json!([
			{"id":"one","name":"One","last_active_at":0},
			{"id":"two","name":"Two","last_active_at":0}
		]))
		.unwrap();
		let listen = |id: &str| {
			std::fs::create_dir(dir.join(id)).unwrap();
			tokio::net::UnixListener::bind(socket(dir, id).unwrap()).unwrap()
		};
		let (one, two) = (listen("one"), listen("two"));
		let server = tokio::spawn(async move {
			let (mut stream, _) = two.accept().await.unwrap();
			let mut data = Vec::new();
			stream.read_to_end(&mut data).await.unwrap();
			stream.write_all(br#"{"Ok":[]}"#).await.unwrap();
		});
		let request = CanopyRequest::Decide {
			workspace: "two".into(),
			session: "s".into(),
			call_id: "host-command:1".into(),
			answers: Vec::new(),
		};
		canopy(dir, catalog, request).await.unwrap();
		server.await.unwrap();
		let untouched = timeout(Duration::from_millis(100), one.accept()).await;
		assert!(untouched.is_err());
	}

	#[tokio::test]
	async fn canopy_excludes_remote_and_closed_workspaces() {
		let root = tempfile::tempdir().unwrap();
		let dir = Utf8Path::from_path(root.path()).unwrap();
		let catalog: Vec<WorkspaceMeta> = serde_json::from_value(json!([
			{"id":"local","name":"Local","last_active_at":0},
			{"id":"away","name":"Remote","last_active_at":0,"remote":{"host":"server","workspace":"other"}}
		]))
		.unwrap();
		let listed = canopy(dir, catalog.clone(), CanopyRequest::List).await.unwrap();
		assert!(listed.cards.is_empty() && listed.unanswered.is_empty());
		let request = CanopyRequest::Decide {
			workspace: "away".into(),
			session: "one".into(),
			call_id: "host-command:1".into(),
			answers: Vec::new(),
		};
		let err = canopy(dir, catalog, request.clone()).await.unwrap_err();
		assert!(err.to_string().contains("local workspace"));
		assert!(
			serde_json::from_value::<moon_protocol::assistant::RookAction>(serde_json::to_value(request).unwrap()).is_err()
		);
	}
}
