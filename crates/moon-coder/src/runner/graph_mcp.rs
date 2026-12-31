//! `code_graph` (ADR 0169) and `report_goal` (ADR 0178) for an OpenCode chat.
//! OpenCode can't be handed a tool of the app's, only a server to call, so this
//! is one on a loopback port for the length of the turn.

use std::io;
use std::sync::Arc;

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use moon_core::WorkspaceFolderEntry;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use super::claude_tools::{common_result, listed, not_supported, tool_result};
use super::{goals, CoderState, FolderEventSink, SessionRuntime};
use crate::error::CoderError;
use crate::graph::Chat;

/// The name OpenCode shows its tools under.
const SERVER: &str = "rook";

/// What the tools are run for.
pub(super) struct Served {
	pub state: Arc<CoderState>,
	pub rt: Arc<SessionRuntime>,
	pub sink: FolderEventSink,
	pub folder: Arc<WorkspaceFolderEntry>,
	pub chat: Chat,
	pub has_project: bool,
}

/// Answers for one project until it is dropped. Only a caller with the key,
/// which OpenCode alone is given, gets an answer.
pub(super) struct GraphServer {
	url: String,
	key: String,
	task: JoinHandle<()>,
}

impl GraphServer {
	pub(super) async fn start(served: Served) -> io::Result<GraphServer> {
		let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
		let url = format!("http://{}/mcp", listener.local_addr()?);
		let key = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
		let task = tokio::spawn(serve(listener, Arc::new(served), Arc::from(key.as_str())));
		Ok(GraphServer { url, key, task })
	}

	/// What `session/new` is given to start it from OpenCode's side.
	pub(super) fn listed(&self) -> Value {
		json!([{
			"type": "http",
			"name": SERVER,
			"url": self.url,
			"headers": [{ "name": "authorization", "value": format!("Bearer {}", self.key) }],
		}])
	}
}

impl Drop for GraphServer {
	fn drop(&mut self) {
		self.task.abort();
	}
}

async fn serve(listener: TcpListener, served: Arc<Served>, key: Arc<str>) {
	loop {
		let stream = match listener.accept().await {
			Ok((stream, _)) => stream,
			Err(err) => {
				tracing::warn!(%err, "graph server: accept failed");
				tokio::time::sleep(std::time::Duration::from_millis(100)).await;
				continue;
			}
		};
		let (served, key) = (served.clone(), key.clone());
		tokio::spawn(async move {
			let service = hyper::service::service_fn(move |request| {
				let (served, key) = (served.clone(), key.clone());
				async move { Ok::<_, hyper::Error>(answer(request, &served, &key).await) }
			});
			let served = hyper::server::conn::http1::Builder::new()
				.serve_connection(TokioIo::new(stream), service)
				.await;
			if let Err(err) = served {
				tracing::debug!(%err, "graph server: connection ended with an error");
			}
		});
	}
}

fn reply(status: StatusCode, body: &str) -> Response<Full<Bytes>> {
	let mut response = Response::new(Full::new(Bytes::from(body.to_owned())));
	*response.status_mut() = status;
	if !body.is_empty() {
		response.headers_mut().insert(
			header::CONTENT_TYPE,
			header::HeaderValue::from_static("application/json"),
		);
	}
	response
}

async fn answer(request: Request<Incoming>, served: &Served, key: &str) -> Response<Full<Bytes>> {
	let given = request
		.headers()
		.get(header::AUTHORIZATION)
		.and_then(|value| value.to_str().ok());
	if given != Some(format!("Bearer {key}").as_str()) {
		return reply(StatusCode::FORBIDDEN, "");
	}
	if request.method() != Method::POST {
		return reply(StatusCode::METHOD_NOT_ALLOWED, "");
	}
	let Ok(body) = request.into_body().collect().await else {
		return reply(StatusCode::BAD_REQUEST, "");
	};
	let Ok(message) = serde_json::from_slice::<Value>(&body.to_bytes()) else {
		return reply(StatusCode::BAD_REQUEST, "");
	};
	// A notification has no id and wants no answer.
	let Some(id) = message.get("id") else {
		return reply(StatusCode::ACCEPTED, "");
	};
	reply(StatusCode::OK, &respond(served, id, &message).await.to_string())
}

async fn respond(served: &Served, id: &Value, message: &Value) -> Value {
	let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
	let result = match method {
		"tools/list" => {
			let mut tools = Vec::new();
			if served.has_project {
				tools.push(listed(&crate::tools::code_graph_definition()));
			}
			if goals::is_active(&served.rt) {
				tools.push(listed(&crate::goal::tool_definition()));
			}
			json!({ "tools": tools })
		}
		"tools/call" => call(served, message.get("params").unwrap_or(&Value::Null)).await,
		method => match common_result(method, message) {
			Some(result) => result,
			None => return not_supported(id, method),
		},
	};
	json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

async fn call(served: &Served, params: &Value) -> Value {
	let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
	let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
	let answer: Option<Result<Value, CoderError>> = match name {
		"code_graph" => Some(
			served
				.state
				.tools
				.code_graph(&args, &served.folder, Some(&served.chat))
				.await,
		),
		crate::goal::TOOL => Some(goals::report(&served.state, &served.rt, &served.sink, &args).await),
		_ => None,
	};
	tool_result(answer, name)
}
