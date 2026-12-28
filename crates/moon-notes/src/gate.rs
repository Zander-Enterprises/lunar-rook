//! The way from the Notes view to the server. A web view can't open a
//! socket file, so this listens on a loopback port, which every program and
//! web page on the machine can also reach. It lets through only requests
//! carrying a key made for this run, which the Notes view alone is given.

use std::io;
use std::sync::Arc;

use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{self, HeaderMap, HeaderValue};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;

use crate::Engine;

const COOKIE: &str = "lunar-notes";
/// Tried first, so the view keeps its origin, and what it stored under it,
/// from one run to the next.
const USUAL_PORT: u16 = 37_845;

type Body = BoxBody<Bytes, hyper::Error>;

pub struct Gate {
	port: u16,
	key: String,
}

impl Gate {
	pub async fn open(engine: Arc<Engine>) -> io::Result<Self> {
		let listener = match TcpListener::bind(("127.0.0.1", USUAL_PORT)).await {
			Ok(listener) => listener,
			// Another window has it.
			Err(_) => TcpListener::bind(("127.0.0.1", 0)).await?,
		};
		let port = listener.local_addr()?.port();
		let key = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
		tokio::spawn(serve(listener, engine, Arc::from(key.as_str())));
		Ok(Self { port, key })
	}

	pub fn origin(&self) -> String {
		format!("http://127.0.0.1:{}", self.port)
	}

	/// Where the view starts: swaps the key for a cookie, then goes to the
	/// notes.
	pub fn entry_url(&self) -> String {
		format!("{}{}", self.origin(), entry_path(&self.key))
	}
}

fn entry_path(key: &str) -> String {
	format!("/lunar-enter/{key}")
}

async fn serve(listener: TcpListener, engine: Arc<Engine>, key: Arc<str>) {
	loop {
		let stream = match listener.accept().await {
			Ok((stream, _)) => stream,
			Err(err) => {
				tracing::warn!(%err, "notes gate: accept failed");
				tokio::time::sleep(std::time::Duration::from_millis(100)).await;
				continue;
			}
		};
		let (engine, key) = (engine.clone(), key.clone());
		tokio::spawn(async move {
			let service = hyper::service::service_fn(move |request| {
				let (engine, key) = (engine.clone(), key.clone());
				async move { Ok::<_, hyper::Error>(answer(request, &engine, &key).await) }
			});
			let served = hyper::server::conn::http1::Builder::new()
				.serve_connection(TokioIo::new(stream), service)
				.with_upgrades()
				.await;
			if let Err(err) = served {
				tracing::debug!(%err, "notes gate: connection ended with an error");
			}
		});
	}
}

async fn answer(request: Request<Incoming>, engine: &Engine, key: &str) -> Response<Body> {
	if same(request.uri().path(), &entry_path(key)) {
		return enter(key);
	}
	if !has_key(request.headers(), key) {
		return text(StatusCode::FORBIDDEN, "Notes open only inside Lunar Rook.");
	}
	forward(request, engine).await.unwrap_or_else(|err| {
		tracing::warn!(%err, "notes gate: no answer from the notes program");
		text(StatusCode::BAD_GATEWAY, &format!("Notes could not be reached: {err}"))
	})
}

fn enter(key: &str) -> Response<Body> {
	let mut response = text(StatusCode::SEE_OTHER, "");
	let cookie = format!("{COOKIE}={key}; Path=/; HttpOnly; SameSite=Strict");
	let headers = response.headers_mut();
	headers.insert(header::LOCATION, HeaderValue::from_static("/"));
	headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
	if let Ok(cookie) = HeaderValue::from_str(&cookie) {
		headers.insert(header::SET_COOKIE, cookie);
	}
	response
}

fn cookies(headers: &HeaderMap) -> impl Iterator<Item = &str> {
	headers
		.get_all(header::COOKIE)
		.into_iter()
		.filter_map(|value| value.to_str().ok())
		.flat_map(|value| value.split(';'))
		.map(str::trim)
}

fn is_ours(cookie: &str) -> Option<&str> {
	cookie.strip_prefix(COOKIE)?.strip_prefix('=')
}

fn has_key(headers: &HeaderMap, key: &str) -> bool {
	cookies(headers).filter_map(is_ours).any(|given| same(given, key))
}

/// Compares without stopping at the first difference, whose timing would
/// tell a guesser how much was right.
fn same(given: &str, expected: &str) -> bool {
	given.len() == expected.len()
		&& given
			.bytes()
			.zip(expected.bytes())
			.fold(0, |differs, (a, b)| differs | (a ^ b))
			== 0
}

/// The request as the server should see it: without the key, and with the
/// caller's address, which a socket doesn't carry.
fn prepare(headers: &mut HeaderMap) {
	let rest: Vec<&str> = cookies(headers).filter(|cookie| is_ours(cookie).is_none()).collect();
	let rest = (!rest.is_empty())
		.then(|| HeaderValue::from_str(&rest.join("; ")).ok())
		.flatten();
	headers.remove(header::COOKIE);
	if let Some(rest) = rest {
		headers.insert(header::COOKIE, rest);
	}
	headers.insert("x-forwarded-for", HeaderValue::from_static("127.0.0.1"));
}

async fn forward(mut request: Request<Incoming>, engine: &Engine) -> io::Result<Response<Body>> {
	prepare(request.headers_mut());
	let upgrading = request.headers().contains_key(header::UPGRADE);
	let from_view = upgrading.then(|| hyper::upgrade::on(&mut request));
	let stream = engine.connect().await?;
	let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
		.await
		.map_err(io::Error::other)?;
	tokio::spawn(async move {
		if let Err(err) = connection.with_upgrades().await {
			tracing::debug!(%err, "notes gate: upstream ended with an error");
		}
	});
	let mut response = sender.send_request(request).await.map_err(io::Error::other)?;
	if let (Some(from_view), StatusCode::SWITCHING_PROTOCOLS) = (from_view, response.status()) {
		let from_server = hyper::upgrade::on(&mut response);
		tokio::spawn(async move {
			if let (Ok(view), Ok(server)) = tokio::join!(from_view, from_server) {
				let _ = tokio::io::copy_bidirectional(&mut TokioIo::new(view), &mut TokioIo::new(server)).await;
			}
		});
		let (parts, _) = response.into_parts();
		return Ok(Response::from_parts(
			parts,
			Empty::new().map_err(|never| match never {}).boxed(),
		));
	}
	Ok(response.map(BodyExt::boxed))
}

fn text(status: StatusCode, message: &str) -> Response<Body> {
	let body = Full::new(Bytes::from(message.to_owned()))
		.map_err(|never| match never {})
		.boxed();
	let mut response = Response::new(body);
	*response.status_mut() = status;
	response
}

#[cfg(test)]
mod tests {
	use super::*;
	use tokio::io::{AsyncReadExt, AsyncWriteExt};
	use tokio::net::{TcpStream, UnixListener};

	/// A gate in front of a server that echoes the request head it got.
	async fn gate() -> (Gate, tempfile::TempDir) {
		let dir = tempfile::TempDir::new().unwrap();
		let listener = UnixListener::bind(dir.path().join("notes.sock")).unwrap();
		tokio::spawn(async move {
			while let Ok((mut stream, _)) = listener.accept().await {
				tokio::spawn(async move {
					let mut head = vec![0; 4096];
					let n = stream.read(&mut head).await.unwrap_or(0);
					let head = &head[..n];
					let reply = format!("HTTP/1.1 200 OK\r\ncontent-length: {n}\r\nconnection: close\r\n\r\n");
					let _ = stream.write_all(reply.as_bytes()).await;
					let _ = stream.write_all(head).await;
				});
			}
		});
		let engine = Engine::new(dir.path().join("app"), dir.path().join("data"), dir.path());
		(Gate::open(Arc::new(engine)).await.unwrap(), dir)
	}

	async fn get(gate: &Gate, path: &str, cookie: &str) -> String {
		let mut stream = TcpStream::connect(("127.0.0.1", gate.port)).await.unwrap();
		let request = format!("GET {path} HTTP/1.1\r\nhost: x\r\ncookie: {cookie}\r\nconnection: close\r\n\r\n");
		stream.write_all(request.as_bytes()).await.unwrap();
		let mut reply = String::new();
		stream.read_to_string(&mut reply).await.unwrap();
		reply
	}

	#[tokio::test]
	async fn nothing_passes_without_the_key() {
		let (gate, _dir) = gate().await;
		let wrong = "0".repeat(gate.key.len());
		for cookie in ["", "a=b", &format!("{COOKIE}="), &format!("{COOKIE}={wrong}")] {
			assert!(get(&gate, "/", cookie).await.starts_with("HTTP/1.1 403"), "{cookie}");
		}
		let guess = format!("/lunar-enter/{wrong}");
		assert!(get(&gate, &guess, "").await.starts_with("HTTP/1.1 403"));
	}

	#[tokio::test]
	async fn the_entry_gives_the_cookie_that_opens_the_gate() {
		let (gate, _dir) = gate().await;
		let entry = get(&gate, &entry_path(&gate.key), "").await;
		assert!(entry.starts_with("HTTP/1.1 303"), "{entry}");
		assert!(entry.contains("HttpOnly; SameSite=Strict"), "{entry}");
		let cookie = format!("{COOKIE}={}", gate.key);
		assert!(entry.contains(&cookie));
		assert!(get(&gate, "/", &cookie).await.starts_with("HTTP/1.1 200"));
	}

	#[tokio::test]
	async fn the_server_never_sees_the_key() {
		let (gate, _dir) = gate().await;
		let reply = get(&gate, "/", &format!("a=1; {COOKIE}={}; b=2", gate.key)).await;
		assert!(!reply.contains(&gate.key), "{reply}");
		assert!(reply.contains("cookie: a=1; b=2"), "{reply}");
		assert!(reply.contains("x-forwarded-for: 127.0.0.1"), "{reply}");
	}
}
