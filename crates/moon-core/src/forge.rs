//! Forge remote detection (GitHub / Forgejo) and the Forgejo REST
//! client.
//!
//! GitHub flows shell out to `gh` (JSON output, `gh api`, keyring
//! auth). Forgejo's `fj` CLI has neither machine-readable output nor
//! an API passthrough, so everything beyond `fj pr checkout` talks
//! straight to the instance's `/api/v1` using the token `fj` already
//! stores in its `keys.json` — we never prompt for or store a token
//! ourselves, and a `401` triggers one best-effort `fj whoami` run so
//! fj refreshes an expired OAuth login before we retry. See
//! ADR 0073 (specs/decisions/0073-forgejo-support.md).
//!
//! Which hosts count as Forgejo: `codeberg.org` is hardcoded (the
//! flagship instance), and any host the user has logged into with
//! `fj auth login` (i.e. present in `keys.json`) is trusted to be a
//! Forgejo instance. Everything else is an unsupported remote — we'd
//! rather leave a link un-rendered than guess a URL convention.
//!
//! The server in `~/.config/forgejo/` counts too, and its login comes
//! first for that server. See ADR 0193
//! (specs/decisions/0193-issues-board.md).

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::{Mutex, PoisonError};

use camino::{Utf8Path, Utf8PathBuf};
use chrono::{DateTime, Utc};

use crate::forgejo_login::{self, SavedServer};

/// Which forge a recognised remote belongs to. Drives URL shapes
/// (GitHub `/blob/…` vs Forgejo `/src/commit/…`), the PR CLI
/// (`gh` vs `fj`), and the PR-data path (gh JSON vs Forgejo REST).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForgeKind {
	GitHub,
	Forgejo,
}

/// A recognised `origin`/`upstream` remote, normalised to its web
/// identity. `web_base` is the canonical repo page
/// (`<root>/<owner_repo>`, no trailing slash, no `.git`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeRemote {
	pub kind: ForgeKind,
	/// Host (plus `:port` when the HTTPS remote carried one).
	pub host: String,
	/// Where the server's pages start: `https://<host>`, and the
	/// sub-folder when it lives in one. No trailing slash.
	pub root: String,
	/// `owner/repo` path, `.git`-trimmed. May carry more segments
	/// on exotic setups; treated as an opaque path suffix.
	pub owner_repo: String,
	pub web_base: String,
}

impl ForgeRemote {
	/// Forgejo REST base (`<root>/api/v1`). Only meaningful for
	/// `ForgeKind::Forgejo`.
	fn api_base(&self) -> String {
		format!("{}/api/v1", self.root)
	}
}

/// The Forgejo servers the user has a login for.
#[derive(Debug, Default)]
struct KnownServers {
	fj_hosts: BTreeSet<String>,
	saved: Option<SavedServer>,
}

impl KnownServers {
	fn load() -> Self {
		Self {
			fj_hosts: fj_known_hosts(),
			saved: forgejo_login::server(),
		}
	}
}

/// Where a checkout's `origin` points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
	Known(ForgeRemote),
	/// A server we have no login for, or that is no forge we support.
	Unknown {
		host: String,
		owner_repo: String,
	},
	/// An address in a form we don't know. It can hold a password, so it
	/// is not passed on.
	Unreadable,
}

/// The checkout's `origin`. `None` without one, or when it is a folder
/// on this PC.
pub fn origin_of(root: &Utf8Path) -> Option<Origin> {
	let url = git_config_remote_url(root, "origin")?;
	origin_at(&url, &KnownServers::load())
}

fn origin_at(url: &str, servers: &KnownServers) -> Option<Origin> {
	let Some(address) = RemoteAddress::parse(url) else {
		return (!is_on_this_pc(url)).then_some(Origin::Unreadable);
	};
	Some(match classify(&address, servers) {
		Some(remote) => Origin::Known(remote),
		None => Origin::Unknown {
			host: address.host.to_owned(),
			owner_repo: trim_repo_path(address.path).to_owned(),
		},
	})
}

/// Of an address that [`RemoteAddress::parse`] can't read.
fn is_on_this_pc(url: &str) -> bool {
	url
		.split_once("://")
		.is_none_or(|(scheme, _)| scheme.eq_ignore_ascii_case("file"))
}

/// Resolve the active folder's `origin` (then `upstream`) remote to
/// a recognised forge. `None` when neither remote maps to a known
/// host — every caller treats that as "no web links, no PR data".
pub fn detect_forge_remote(root: &Utf8Path) -> Option<ForgeRemote> {
	let servers = KnownServers::load();
	for candidate in ["origin", "upstream"] {
		if let Some(url) = git_config_remote_url(root, candidate) {
			if let Some(remote) = normalize_remote_url_with(&url, &servers) {
				return Some(remote);
			}
			// Remote exists but isn't a supported host; keep looking
			// — the repo may have a recognised upstream behind a
			// custom origin.
		}
	}
	None
}

/// Web base URL of the recognised remote, or `None`. Thin wrapper
/// for the many callers that only need the URL string (blame links,
/// `#123` autolinks) and don't care which forge it is.
pub fn remote_web_url(root: &Utf8Path) -> Option<String> {
	detect_forge_remote(root).map(|remote| remote.web_base)
}

/// URL-normalising half of [`detect_forge_remote`], parameterised on
/// the known servers for unit tests. Returns `None` for any URL we
/// can't confidently map to a web base.
fn normalize_remote_url_with(raw: &str, servers: &KnownServers) -> Option<ForgeRemote> {
	classify(&RemoteAddress::parse(raw)?, servers)
}

/// A git remote's server and the path of the repository on it.
struct RemoteAddress<'url> {
	host: &'url str,
	path: &'url str,
	/// An `http(s)` remote, whose path includes the server's sub-folder.
	web: bool,
}

impl<'url> RemoteAddress<'url> {
	fn parse(raw: &'url str) -> Option<Self> {
		let Some((scheme, rest)) = raw.split_once("://") else {
			return Self::parse_scp(raw);
		};
		let (authority, path) = rest.split_once('/')?;
		let host = without_user(authority);
		match scheme.to_ascii_lowercase().as_str() {
			// The SSH port is not the web port, so it's dropped from the
			// web identity.
			"ssh" | "git+ssh" | "ssh+git" => Some(Self {
				host: bare_host(host),
				path,
				web: false,
			}),
			// Already the web identity, port and all.
			"https" | "http" => Some(Self {
				host: host.strip_suffix(":443").unwrap_or(host),
				path,
				web: true,
			}),
			_ => None,
		}
	}

	/// `[user@]host:owner/repo`, as git reads it: the colon comes before
	/// any slash. `C:/work` is a folder on Windows.
	fn parse_scp(raw: &'url str) -> Option<Self> {
		let host_end = raw
			.find("]:")
			.map_or_else(|| raw.find(':'), |bracket| Some(bracket + 1))?;
		let (authority, path) = (&raw[..host_end], &raw[host_end + 1..]);
		// `[git@host:22]:owner/repo`. An IPv6 address has more colons.
		let inner = authority
			.strip_prefix('[')
			.and_then(|rest| rest.strip_suffix(']'))
			.filter(|inner| without_user(inner).matches(':').count() < 2);
		let host = match inner {
			Some(inner) => bare_host(without_user(inner)),
			None => without_user(authority),
		};
		let is_drive = authority.len() == 1 && path.starts_with(['/', '\\']);
		(!host.is_empty() && !authority.contains('/') && !is_drive).then(|| Self {
			host,
			path: path.trim_start_matches('/'),
			web: false,
		})
	}
}

/// The server is what follows the last `@`. In `a.org:x@b.org` that is
/// `b.org`, and taking it for `a.org` would send it that login.
fn without_user(authority: &str) -> &str {
	authority.rsplit_once('@').map_or(authority, |(_, host)| host)
}

/// Without the port. An IPv6 address keeps its brackets.
fn bare_host(host: &str) -> &str {
	let end = if host.starts_with('[') {
		host.find(']').map(|bracket| bracket + 1)
	} else {
		host.find(':')
	};
	&host[..end.unwrap_or(host.len())]
}

/// Plain names between the slashes. The path becomes part of an API
/// address, where `..` or `%2e%2e` would lead out of Forgejo and take the
/// login along.
pub(crate) fn is_plain_path(path: &str) -> bool {
	path.split('/').all(|part| {
		!matches!(part, "" | "." | "..")
			&& part
				.chars()
				.all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'))
	})
}

fn trim_repo_path(path: &str) -> &str {
	path.trim_end_matches('/').trim_end_matches(".git")
}

/// Map a remote's address to a [`ForgeRemote`], or `None` for hosts we
/// don't recognise. Port suffixes are ignored for the *match* (fj
/// records hosts without the SSH port) but kept in the web identity for
/// HTTPS remotes that carried one.
fn classify(address: &RemoteAddress, servers: &KnownServers) -> Option<ForgeRemote> {
	if address.host.is_empty() || address.path.is_empty() {
		return None;
	}
	let host = bare_host(address.host);
	let saved = servers
		.saved
		.as_ref()
		.filter(|server| server.host.eq_ignore_ascii_case(host));
	if host == "github.com" {
		return Some(remote_at(ForgeKind::GitHub, address.host, address.path));
	}
	let is_other_forgejo = host == "codeberg.org" || servers.fj_hosts.contains(host);
	let remote = saved
		.and_then(|server| remote_on_saved_server(address, server))
		.or_else(|| is_other_forgejo.then(|| remote_at(ForgeKind::Forgejo, address.host, address.path)))?;
	is_plain_path(&remote.owner_repo).then_some(remote)
}

/// A repository on a server that is not in a sub-folder.
fn remote_at(kind: ForgeKind, host: &str, path: &str) -> ForgeRemote {
	let owner_repo = trim_repo_path(path);
	let root = format!("https://{host}");
	ForgeRemote {
		kind,
		host: host.to_owned(),
		owner_repo: owner_repo.to_owned(),
		web_base: format!("{root}/{owner_repo}"),
		root,
	}
}

/// The saved address decides where we connect. The remote only names the
/// repository, so a port or scheme in it can't send the login elsewhere.
/// `None` for a web address outside the server's sub-folder.
fn remote_on_saved_server(address: &RemoteAddress, server: &SavedServer) -> Option<ForgeRemote> {
	let folder = server
		.root
		.strip_prefix("https://")
		.and_then(|rest| rest.split_once('/'))
		.map(|(_, folder)| format!("{folder}/"));
	let path = match folder {
		Some(folder) if address.web => address.path.strip_prefix(&folder)?,
		_ => address.path,
	};
	let owner_repo = trim_repo_path(path);
	Some(ForgeRemote {
		kind: ForgeKind::Forgejo,
		host: server.host.clone(),
		root: server.root.clone(),
		owner_repo: owner_repo.to_owned(),
		web_base: format!("{}/{owner_repo}", server.root),
	})
}

/// Read `remote.<name>.url` straight from the repo's config file,
/// **without invoking git**: the URL is plain file data, and the
/// host's git binary can be older than the repo. Concretely, the dev
/// container's git ≥ 2.48 writes `extensions.relativeWorktrees` into
/// the parent repo config when a worker worktree is created, after
/// which a 2.43 host git refuses to open the repo at all — even for
/// `git config --get`. Handles the worktree case too: a `.git`
/// *file* is a `gitdir:` pointer, and a linked worktree's config
/// lives in the common dir named by its `commondir` file.
fn git_config_remote_url(root: &Utf8Path, remote: &str) -> Option<String> {
	let git_path = root.join(".git");
	let config_path = if git_path.is_file() {
		let pointer = std::fs::read_to_string(&git_path).ok()?;
		let gitdir = pointer.strip_prefix("gitdir:")?.trim();
		let gitdir = if Utf8Path::new(gitdir).is_absolute() {
			Utf8PathBuf::from(gitdir)
		} else {
			root.join(gitdir)
		};
		let common = match std::fs::read_to_string(gitdir.join("commondir")) {
			Ok(rel) => gitdir.join(rel.trim()),
			Err(_) => gitdir,
		};
		common.join("config")
	} else {
		git_path.join("config")
	};
	parse_git_config_remote_url(&std::fs::read_to_string(config_path).ok()?, remote)
}

/// Minimal INI walk for the one key we need. Not a general git
/// config parser: no includes, no quoting/escape handling beyond
/// git's own literal section headers — `git remote add` writes
/// exactly `[remote "name"]` and `\turl = <raw url>`.
fn parse_git_config_remote_url(config: &str, remote: &str) -> Option<String> {
	let header = format!("[remote \"{remote}\"]");
	let mut in_section = false;
	for line in config.lines() {
		let line = line.trim();
		if line.starts_with('[') {
			in_section = line == header;
			continue;
		}
		if !in_section {
			continue;
		}
		if let Some(rest) = line.strip_prefix("url") {
			if let Some(value) = rest.trim_start().strip_prefix('=') {
				let value = value.trim();
				if !value.is_empty() {
					return Some(value.to_string());
				}
			}
		}
	}
	None
}

// ---------------------------------------------------------------
// fj keys.json — the Forgejo host list and per-host tokens.
// ---------------------------------------------------------------

/// Candidate paths for fj's `keys.json`, most-specific first. fj
/// resolves its data dir via the `directories` crate; we mirror the
/// shapes that produces on Linux and macOS (plus fj's legacy macOS
/// location). The container path matches because moon-ide mounts the
/// host dir at `~/.local/share/forgejo-cli` (see containers.md).
fn fj_keys_paths() -> Vec<std::path::PathBuf> {
	let mut candidates = Vec::new();
	if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
		if !xdg.is_empty() {
			candidates.push(std::path::PathBuf::from(xdg).join("forgejo-cli/keys.json"));
		}
	}
	if let Some(home) = std::env::var_os("HOME") {
		let home = std::path::PathBuf::from(home);
		candidates.push(home.join(".local/share/forgejo-cli/keys.json"));
		candidates.push(home.join("Library/Application Support/forgejo-cli.forgejo-cli/keys.json"));
		candidates.push(home.join("Library/Application Support/Cyborus.forgejo-cli/keys.json"));
	}
	candidates
}

fn read_fj_keys() -> Option<String> {
	fj_keys_paths()
		.into_iter()
		.find_map(|path| std::fs::read_to_string(path).ok())
}

/// Hosts the user has authenticated against with fj — our signal
/// that a non-codeberg host is a Forgejo instance at all. Includes
/// alias names and their targets so a remote using either side of an
/// `fj auth` alias matches. Empty set when fj was never used.
fn fj_known_hosts() -> BTreeSet<String> {
	read_fj_keys().map(|json| parse_fj_hosts(&json)).unwrap_or_default()
}

/// Extract the host set from a `keys.json` document. Keys of the
/// `hosts` map are fj's `host_name` form (host plus optional
/// sub-path, no scheme); we index by the bare host segment since
/// that's what a git remote URL carries.
fn parse_fj_hosts(json: &str) -> BTreeSet<String> {
	let mut hosts = BTreeSet::new();
	let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
		return hosts;
	};
	let mut push = |name: &str| {
		let bare = bare_host(name.split('/').next().unwrap_or(name));
		if !bare.is_empty() {
			hosts.insert(bare.to_owned());
		}
	};
	if let Some(map) = value.get("hosts").and_then(|h| h.as_object()) {
		for key in map.keys() {
			push(key);
		}
	}
	if let Some(map) = value.get("aliases").and_then(|a| a.as_object()) {
		for (key, target) in map {
			push(key);
			if let Some(target) = target.as_str() {
				push(target);
			}
		}
	}
	hosts
}

/// Token fj stores for the server at `root`, if any. Port and sub-folder
/// must be those of the login, since the remote names the port. Handles both login shapes fj
/// writes: `{"Application":{"token":…}}` and `{"OAuth":{"token":…}}`.
/// An expired OAuth token is still returned — the request path
/// handles the 401 by asking fj to refresh (see
/// [`forgejo_request_with_refresh`]).
fn fj_token_for(root: &str) -> Option<String> {
	let json = read_fj_keys()?;
	parse_fj_token(&json, root.strip_prefix("https://")?)
}

fn parse_fj_token(json: &str, address: &str) -> Option<String> {
	let value = serde_json::from_str::<serde_json::Value>(json).ok()?;
	let hosts = value.get("hosts")?.as_object()?;
	let login = hosts
		.iter()
		.find(|(key, _)| key.trim_end_matches('/').replace(":443", "") == address)
		.map(|(_, login)| login)?;
	let token = login
		.get("Application")
		.or_else(|| login.get("OAuth"))?
		.get("token")?
		.as_str()?;
	if token.is_empty() {
		return None;
	}
	Some(token.to_owned())
}

/// Ask fj to touch the API for `host` so it refreshes (and saves) an
/// expired OAuth token. `fj whoami --host <host>` is the cheapest
/// authenticated call fj offers. Best-effort: a missing fj binary or
/// a failed refresh just means the retry will fail with the original
/// 401, which is the right error to surface.
async fn fj_refresh_login(host: &str) -> bool {
	let mut cmd = tokio::process::Command::new("fj");
	cmd
		.args(["whoami", "--host", host])
		.env("LC_ALL", "C")
		.stdin(std::process::Stdio::null())
		.stdout(std::process::Stdio::null())
		.stderr(std::process::Stdio::null());
	let Ok(child) = cmd.spawn() else {
		return false;
	};
	matches!(
		tokio::time::timeout(FORGEJO_TIMEOUT, child.wait_with_output()).await,
		Ok(Ok(output)) if output.status.success()
	)
}

// ---------------------------------------------------------------
// Forgejo REST client.
// ---------------------------------------------------------------

/// Same ceiling as the gh call sites — interactive UI features would
/// rather fail than freeze.
const FORGEJO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const MAX_REDIRECTS: usize = 5;
/// How much of a server's error the user is shown.
const MAX_DETAIL: usize = 300;

/// One open PR as the branch switcher / SCM panel / review publisher
/// consume it. Field names follow gh's JSON vocabulary so the shared
/// row-building code reads the same for both forges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgejoPr {
	pub number: u64,
	pub title: String,
	pub author: String,
	pub head_ref: String,
	pub head_sha: String,
	pub is_draft: bool,
	/// RFC 3339 as the API reports it; relative formatting happens
	/// at the call site with the same helper the gh path uses.
	pub updated_at: String,
	pub html_url: String,
	pub assignees: Vec<String>,
	pub requested_reviewers: Vec<String>,
}

/// Follow a redirect only within the same Forgejo, as for a renamed
/// repository. Another address would get the login.
fn redirects_within(root: &str) -> reqwest::redirect::Policy {
	let inside = format!("{root}/");
	reqwest::redirect::Policy::custom(move |attempt| {
		if attempt.url().as_str().starts_with(&inside) && attempt.previous().len() <= MAX_REDIRECTS {
			attempt.follow()
		} else {
			attempt.stop()
		}
	})
}

/// One client for each server, so that its requests share a connection.
fn forgejo_client(root: &str) -> Result<reqwest::Client, String> {
	static CLIENTS: Mutex<BTreeMap<String, reqwest::Client>> = Mutex::new(BTreeMap::new());
	let mut clients = CLIENTS.lock().unwrap_or_else(PoisonError::into_inner);
	if let Some(client) = clients.get(root) {
		return Ok(client.clone());
	}
	let client = new_forgejo_client(root)?;
	clients.insert(root.to_owned(), client.clone());
	Ok(client)
}

fn new_forgejo_client(root: &str) -> Result<reqwest::Client, String> {
	reqwest::Client::builder()
		.timeout(FORGEJO_TIMEOUT)
		.user_agent("moon-ide")
		.redirect(redirects_within(root))
		.build()
		.map_err(|e| format!("http client: {e}"))
}

/// The login a request is made with.
enum Login {
	/// From `~/.config/forgejo/`.
	Saved(String),
	/// From fj, which can refresh it.
	Fj(String),
	/// Reads work without one on public repos.
	None,
}

impl Login {
	fn for_remote(remote: &ForgeRemote) -> Result<Self, String> {
		// The tests' own servers.
		#[cfg(test)]
		if remote.root.starts_with("http://127.0.0.1:") {
			return Ok(Self::Saved("test".into()));
		}
		Self::choose(
			remote,
			forgejo_login::server(),
			forgejo_login::token,
			fj_token_for(&remote.root),
		)
	}

	/// The saved login on the server it is for, else fj's. A saved one that
	/// can't be used is an error only when fj has none either.
	fn choose(
		remote: &ForgeRemote,
		server: Option<SavedServer>,
		saved_token: impl FnOnce() -> Result<String, String>,
		fj: Option<String>,
	) -> Result<Self, String> {
		let saved = server
			.filter(|server| server.root == remote.root)
			.map(|_| saved_token());
		match (saved, fj) {
			(Some(Ok(token)), _) => Ok(Self::Saved(token)),
			(_, Some(token)) => Ok(Self::Fj(token)),
			(Some(Err(reason)), None) => Err(reason),
			(None, None) => Ok(Self::None),
		}
	}

	fn token(&self) -> Option<&str> {
		match self {
			Self::Saved(token) | Self::Fj(token) => Some(token),
			Self::None => None,
		}
	}

	/// What the user can do when the server refuses it.
	fn remedy(&self) -> &'static str {
		match self {
			Self::Saved(_) => "check the access token in ~/.config/forgejo/token",
			Self::Fj(_) | Self::None => "run `fj auth login` on the host to (re)authenticate",
		}
	}
}

/// What a request does, with the JSON it sends.
#[derive(Clone, Copy)]
pub(crate) enum Ask<'json> {
	Get,
	Post(&'json serde_json::Value),
	Patch(&'json serde_json::Value),
	Delete,
}

/// The JSON of an answer. Of a listing, `total` counts every page.
#[derive(Debug, PartialEq)]
pub(crate) struct Answer {
	pub value: serde_json::Value,
	pub total: Option<usize>,
	/// By the server's clock.
	pub given_at: Option<DateTime<Utc>>,
}

/// Issue one Forgejo API request, refreshing the fj login once on a
/// 401 (expired OAuth token) before retrying.
async fn forgejo_request_with_refresh(
	remote: &ForgeRemote,
	path_and_query: &str,
	ask: Ask<'_>,
) -> Result<Answer, String> {
	let login = || Login::for_remote(remote);
	request_with(remote, path_and_query, ask, login, || fj_refresh_login(&remote.host)).await
}

async fn request_with<Refreshed: Future<Output = bool>>(
	remote: &ForgeRemote,
	path_and_query: &str,
	ask: Ask<'_>,
	find_login: impl Fn() -> Result<Login, String>,
	refresh: impl Fn() -> Refreshed,
) -> Result<Answer, String> {
	let mut refreshed = false;
	loop {
		let login = find_login()?;
		if !matches!(ask, Ask::Get) && login.token().is_none() {
			// Reads work anonymously on public repos; writes never do.
			return Err(format!(
				"no fj login for {} — run `fj auth login` on the host",
				remote.host
			));
		}
		let response = forgejo_send(remote, path_and_query, ask, login.token()).await?;
		let status = response.status();
		if status == reqwest::StatusCode::UNAUTHORIZED && !refreshed && matches!(login, Login::Fj(_)) {
			refreshed = true;
			if refresh().await {
				continue;
			}
		}
		return forgejo_answer(remote, response, &login).await;
	}
}

async fn forgejo_send(
	remote: &ForgeRemote,
	path_and_query: &str,
	ask: Ask<'_>,
	token: Option<&str>,
) -> Result<reqwest::Response, String> {
	let client = forgejo_client(&remote.root)?;
	let url = format!("{}{}", remote.api_base(), path_and_query);
	let mut request = match ask {
		Ask::Get => client.get(&url),
		Ask::Post(json) => client.post(&url).json(json),
		Ask::Patch(json) => client.patch(&url).json(json),
		Ask::Delete => client.delete(&url),
	};
	if let Some(token) = token {
		let mut header = reqwest::header::HeaderValue::from_str(&format!("token {token}"))
			.map_err(|_| format!("the access token for {} is not valid text", remote.host))?;
		header.set_sensitive(true);
		request = request.header(reqwest::header::AUTHORIZATION, header);
	}
	request.send().await.map_err(|e| format!("{}: {e}", remote.host))
}

/// The JSON of an answer, or what went wrong and what to do about it.
async fn forgejo_answer(remote: &ForgeRemote, response: reqwest::Response, login: &Login) -> Result<Answer, String> {
	let status = response.status();
	if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
		return Err(format!(
			"{} returned {} — {}",
			remote.host,
			status.as_u16(),
			login.remedy()
		));
	}
	if !status.is_success() {
		let detail = response.text().await.unwrap_or_default();
		let detail = extract_forgejo_message(&detail).unwrap_or(detail);
		return Err(format!(
			"{} returned {}: {}",
			remote.host,
			status.as_u16(),
			fit_to_show(&detail, login.token())
		));
	}
	let header = |name: &str| response.headers().get(name)?.to_str().ok().map(str::to_owned);
	let total = header("x-total-count").and_then(|count| count.parse().ok());
	let given_at = header("date")
		.and_then(|date| DateTime::parse_from_rfc2822(&date).ok())
		.map(|date| date.to_utc());
	let text = response.text().await.map_err(|e| format!("{}: {e}", remote.host))?;
	// A removal is answered with nothing.
	let value = if text.trim().is_empty() {
		serde_json::Value::Null
	} else {
		serde_json::from_str(&text).map_err(|e| format!("{}: bad JSON: {e}", remote.host))?
	};
	Ok(Answer { value, total, given_at })
}

/// A proxy can answer with the request it got, token and all.
fn fit_to_show(detail: &str, token: Option<&str>) -> String {
	let detail = match token {
		Some(token) => detail.replace(token, "[token]"),
		None => detail.to_owned(),
	};
	detail.trim().chars().take(MAX_DETAIL).collect()
}

/// Ask a server's API, for the modules that do more than pull requests. The
/// two forges agree on most paths and shapes around issues.
pub(crate) async fn server_ask(remote: &ForgeRemote, path_and_query: &str, ask: Ask<'_>) -> Result<Answer, String> {
	let is_github = remote.kind == ForgeKind::GitHub;
	// The tests' own servers.
	#[cfg(test)]
	let is_github = is_github && !remote.root.starts_with("http://127.0.0.1:");
	if !is_github {
		return forgejo_request_with_refresh(remote, path_and_query, ask).await;
	}
	let (args, text) = gh_call(path_and_query, ask);
	let args: Vec<&str> = args.iter().map(String::as_str).collect();
	let output = crate::inbox::run_gh_with(None, &args, text.as_deref())
		.await
		.map_err(|err| err.detail())?;
	let text = String::from_utf8_lossy(&output.stdout);
	if !output.success {
		let reason = extract_forgejo_message(&text).unwrap_or(output.stderr);
		return Err(format!("{}: {}", remote.host, fit_to_show(&reason, None)));
	}
	let value = if text.trim().is_empty() {
		serde_json::Value::Null
	} else {
		serde_json::from_str(&text).map_err(|e| format!("{}: bad JSON: {e}", remote.host))?
	};
	Ok(Answer {
		value,
		total: None,
		given_at: None,
	})
}

/// The arguments of `gh` for a request, and what it reads.
fn gh_call(path_and_query: &str, ask: Ask<'_>) -> (Vec<String>, Option<String>) {
	let (method, json) = match ask {
		Ask::Get => ("GET", None),
		Ask::Post(json) => ("POST", Some(json)),
		Ask::Patch(json) => ("PATCH", Some(json)),
		Ask::Delete => ("DELETE", None),
	};
	let mut args = ["api", "--method", method, path_and_query].map(str::to_owned).to_vec();
	if json.is_some() {
		args.extend(["--input", "-"].map(str::to_owned));
	}
	(args, json.map(ToString::to_string))
}

/// Pull `{"message": …}` out of a Forgejo error body so the user
/// sees the actionable part, not a JSON blob.
fn extract_forgejo_message(body: &str) -> Option<String> {
	let value = serde_json::from_str::<serde_json::Value>(body).ok()?;
	value.get("message")?.as_str().map(str::to_owned)
}

/// Open PRs, most recently updated first, capped server-side at
/// `limit`. Anonymous on public repos; authenticated when fj has a
/// login for the host.
pub async fn forgejo_list_open_prs(remote: &ForgeRemote, limit: usize) -> Result<Vec<ForgejoPr>, String> {
	let path = format!(
		"/repos/{}/pulls?state=open&sort=recentupdate&limit={limit}",
		remote.owner_repo
	);
	let value = forgejo_request_with_refresh(remote, &path, Ask::Get).await?.value;
	Ok(parse_forgejo_pr_list(&value))
}

/// Login of the token's user — needed to filter "participating"
/// PRs, since Forgejo's list API has no `involves:@me` equivalent.
pub async fn forgejo_current_user(remote: &ForgeRemote) -> Result<String, String> {
	let value = forgejo_request_with_refresh(remote, "/user", Ask::Get).await?.value;
	value
		.get("login")
		.and_then(|l| l.as_str())
		.filter(|l| !l.is_empty())
		.map(str::to_owned)
		.ok_or_else(|| format!("{}: /user returned no login", remote.host))
}

/// POST a review to `pulls/{number}/reviews`. Returns the review's
/// `html_url` (empty when the API omits it — old instances).
pub async fn forgejo_post_review(
	remote: &ForgeRemote,
	number: u64,
	payload: &serde_json::Value,
) -> Result<String, String> {
	let path = format!("/repos/{}/pulls/{number}/reviews", remote.owner_repo);
	let value = forgejo_request_with_refresh(remote, &path, Ask::Post(payload))
		.await?
		.value;
	Ok(
		value
			.get("html_url")
			.and_then(|u| u.as_str())
			.unwrap_or_default()
			.to_owned(),
	)
}

/// Parse the `/pulls` array into [`ForgejoPr`] rows. Skips rows
/// missing required fields rather than erroring — a schema drift
/// shouldn't take the whole palette down.
fn parse_forgejo_pr_list(value: &serde_json::Value) -> Vec<ForgejoPr> {
	let Some(arr) = value.as_array() else {
		return Vec::new();
	};
	let logins = |field: &serde_json::Value| -> Vec<String> {
		field
			.as_array()
			.map(|users| {
				users
					.iter()
					.filter_map(|u| u.get("login").and_then(|l| l.as_str()))
					.map(str::to_owned)
					.collect()
			})
			.unwrap_or_default()
	};
	let mut rows = Vec::with_capacity(arr.len());
	for item in arr {
		let Some(number) = item.get("number").and_then(|n| n.as_u64()) else {
			continue;
		};
		let Some(title) = item.get("title").and_then(|t| t.as_str()) else {
			continue;
		};
		let Some(head) = item.get("head") else {
			continue;
		};
		let Some(head_ref) = head.get("ref").and_then(|r| r.as_str()) else {
			continue;
		};
		rows.push(ForgejoPr {
			number,
			title: title.to_owned(),
			author: item
				.get("user")
				.and_then(|u| u.get("login"))
				.and_then(|l| l.as_str())
				.unwrap_or("")
				.to_owned(),
			head_ref: head_ref.to_owned(),
			head_sha: head.get("sha").and_then(|s| s.as_str()).unwrap_or("").to_owned(),
			is_draft: item.get("draft").and_then(|d| d.as_bool()).unwrap_or(false),
			updated_at: item.get("updated_at").and_then(|u| u.as_str()).unwrap_or("").to_owned(),
			html_url: item.get("html_url").and_then(|u| u.as_str()).unwrap_or("").to_owned(),
			assignees: item.get("assignees").map(logins).unwrap_or_default(),
			requested_reviewers: item.get("requested_reviewers").map(logins).unwrap_or_default(),
		});
	}
	rows
}

#[cfg(test)]
pub(crate) mod testing {
	use super::{ForgeKind, ForgeRemote};

	/// A server that gives each request the next of `answers`, and returns
	/// what it was asked.
	pub(crate) async fn serve(answers: Vec<String>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
		let count = answers.len();
		let mut answers = answers.into_iter();
		serve_with(count, move |_| answers.next().unwrap()).await
	}

	/// As [`serve`], with an answer made for each of `count` requests.
	pub(crate) async fn serve_with(
		count: usize,
		mut answer: impl FnMut(&str) -> String + Send + 'static,
	) -> (String, tokio::task::JoinHandle<Vec<String>>) {
		use tokio::io::{AsyncReadExt, AsyncWriteExt};
		let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
		let root = format!("http://{}", listener.local_addr().unwrap());
		let asked = tokio::spawn(async move {
			let mut asked = Vec::new();
			for _ in 0..count {
				let (mut stream, _) = listener.accept().await.unwrap();
				let mut request = vec![0; 8192];
				let length = stream.read(&mut request).await.unwrap();
				let request = String::from_utf8_lossy(&request[..length]).into_owned();
				stream.write_all(answer(&request).as_bytes()).await.unwrap();
				asked.push(request);
			}
			asked
		});
		(root, asked)
	}

	pub(crate) fn answer(status: &str, headers: &str, body: &str) -> String {
		format!(
			"HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
			body.len()
		)
	}

	pub(crate) fn remote_on(root: &str) -> ForgeRemote {
		ForgeRemote {
			kind: ForgeKind::Forgejo,
			host: "git.example.com".into(),
			root: root.to_owned(),
			owner_repo: "team/app".into(),
			web_base: format!("{root}/team/app"),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::testing::{answer, remote_on, serve};
	use super::*;

	fn no_forgejo() -> KnownServers {
		KnownServers::default()
	}

	fn saved_server() -> KnownServers {
		KnownServers {
			saved: Some(SavedServer {
				host: "git.example.com".into(),
				root: "https://git.example.com:8443/git".into(),
			}),
			..KnownServers::default()
		}
	}

	#[test]
	fn normalize_remote_url_handles_all_shapes() {
		let web = |raw: &str| normalize_remote_url_with(raw, &no_forgejo()).map(|r| r.web_base);
		// SCP-style SSH is what `git clone git@github.com:...` leaves
		// behind.
		assert_eq!(
			web("git@github.com:moon/ide.git"),
			Some("https://github.com/moon/ide".into()),
		);
		assert_eq!(
			web("git@github.com:moon/ide"),
			Some("https://github.com/moon/ide".into()),
		);
		// Explicit SSH URL with and without the `git@` user.
		assert_eq!(
			web("ssh://git@github.com/moon/ide.git"),
			Some("https://github.com/moon/ide".into()),
		);
		assert_eq!(
			web("ssh://github.com/moon/ide.git"),
			Some("https://github.com/moon/ide".into()),
		);
		// HTTPS is already close to right, we just trim `.git`.
		assert_eq!(
			web("https://github.com/moon/ide.git"),
			Some("https://github.com/moon/ide".into()),
		);
		assert_eq!(
			web("https://github.com/moon/ide"),
			Some("https://github.com/moon/ide".into()),
		);
		// Unknown hosts are rejected until we add mapping for them —
		// better to leave the frontend un-linkified than to guess at
		// a URL convention.
		assert_eq!(web("https://gitlab.com/moon/ide.git"), None);
		assert_eq!(web("git@bitbucket.org:moon/ide.git"), None);
		assert_eq!(web(""), None);
	}

	#[test]
	fn normalize_remote_url_recognises_forgejo_hosts() {
		// codeberg.org needs no fj login to be recognised.
		let remote = normalize_remote_url_with("git@codeberg.org:moon/ide.git", &no_forgejo()).unwrap();
		assert_eq!(remote.kind, ForgeKind::Forgejo);
		assert_eq!(remote.web_base, "https://codeberg.org/moon/ide");
		assert_eq!(remote.owner_repo, "moon/ide");
		assert_eq!(remote.host, "codeberg.org");

		// Self-hosted instances match only when fj knows the host.
		assert_eq!(
			normalize_remote_url_with("git@git.example.com:moon/ide.git", &no_forgejo()),
			None
		);
		let known = KnownServers {
			fj_hosts: ["git.example.com".to_owned()].into(),
			saved: None,
		};
		let remote = normalize_remote_url_with("git@git.example.com:moon/ide.git", &known).unwrap();
		assert_eq!(remote.kind, ForgeKind::Forgejo);
		assert_eq!(remote.web_base, "https://git.example.com/moon/ide");

		// SSH ports are not web ports — dropped from the identity.
		let remote = normalize_remote_url_with("ssh://git@git.example.com:2222/moon/ide.git", &known).unwrap();
		assert_eq!(remote.web_base, "https://git.example.com/moon/ide");

		// GitHub stays GitHub even with fj hosts configured.
		let remote = normalize_remote_url_with("git@github.com:moon/ide.git", &known).unwrap();
		assert_eq!(remote.kind, ForgeKind::GitHub);
	}

	#[test]
	fn a_repository_on_the_saved_server_is_found_in_its_folder() {
		for raw in [
			"ssh://git@git.example.com:2222/team/app.git",
			"git@git.example.com:team/app.git",
			"https://git.example.com:8443/git/team/app.git",
			"ssh://GIT.example.com/team/app/",
		] {
			let remote = normalize_remote_url_with(raw, &saved_server()).unwrap();
			assert_eq!(remote.kind, ForgeKind::Forgejo);
			assert_eq!(remote.owner_repo, "team/app", "{raw}");
			assert_eq!(remote.web_base, "https://git.example.com:8443/git/team/app");
			assert_eq!(remote.api_base(), "https://git.example.com:8443/git/api/v1");
		}
	}

	#[test]
	fn a_remote_cannot_move_the_saved_server() {
		// Another port, or no encryption, on the same host.
		for raw in [
			"https://git.example.com:9999/git/team/app.git",
			"http://git.example.com/git/team/app.git",
		] {
			let remote = normalize_remote_url_with(raw, &saved_server()).unwrap();
			assert_eq!(remote.root, "https://git.example.com:8443/git", "{raw}");
		}
		// Hosts that only look like it.
		for raw in [
			"https://git.example.com.evil.org/team/app.git",
			"https://evil.org/git.example.com/app.git",
			"git@notgit.example.com:team/app.git",
			"https://git.example.com@evil.org/team/app.git",
		] {
			assert_eq!(normalize_remote_url_with(raw, &saved_server()), None, "{raw}");
		}
	}

	#[test]
	fn a_user_name_in_a_remote_is_not_taken_for_the_server() {
		let host = |raw: &str| normalize_remote_url_with(raw, &no_forgejo()).map(|remote| remote.root);
		for raw in [
			"https://codeberg.org:x@evil.org/team/app.git",
			"https://github.com:x@evil.org/team/app.git",
			"ssh://codeberg.org:x@evil.org/team/app.git",
			"https://a@codeberg.org:x@evil.org/team/app.git",
		] {
			assert_eq!(host(raw), None, "{raw}");
		}
		assert_eq!(
			host("https://name:word@codeberg.org/team/app.git"),
			Some("https://codeberg.org".into())
		);
	}

	#[test]
	fn a_path_that_leads_out_of_forgejo_is_not_a_repository() {
		let known = KnownServers {
			fj_hosts: ["fj.example.com".to_owned()].into(),
			..saved_server()
		};
		for host in ["git.example.com", "fj.example.com", "codeberg.org"] {
			for path in [
				"../../../../evil/x",
				"team/../../evil",
				"%2e%2e/%2e%2e/evil/x",
				"team/app?to=evil",
				"team/app#part",
				"team\\app",
				"team//app",
				"./team/app",
			] {
				let raw = format!("git@{host}:{path}");
				assert_eq!(normalize_remote_url_with(&raw, &known), None, "{raw}");
			}
		}
		// A page of another app on the saved server.
		let other = "https://git.example.com:3000/other/app";
		assert_eq!(normalize_remote_url_with(other, &known), None);
		// Unless fj has a login there.
		let both = KnownServers {
			fj_hosts: ["git.example.com".to_owned()].into(),
			..saved_server()
		};
		let remote = normalize_remote_url_with(other, &both).unwrap();
		assert_eq!(remote.root, "https://git.example.com:3000");
	}

	#[test]
	fn a_saved_server_without_a_folder_is_found() {
		let servers = KnownServers {
			saved: Some(SavedServer {
				host: "git.example.com".into(),
				root: "https://git.example.com".into(),
			}),
			..KnownServers::default()
		};
		let remote = normalize_remote_url_with("https://git.example.com/team/app.git", &servers).unwrap();
		assert_eq!(remote.web_base, "https://git.example.com/team/app");
		// GitHub stays GitHub, whatever is saved.
		let servers = KnownServers {
			saved: Some(SavedServer {
				host: "github.com".into(),
				root: "https://github.com/x".into(),
			}),
			..KnownServers::default()
		};
		let remote = normalize_remote_url_with("git@github.com:team/app.git", &servers).unwrap();
		assert_eq!(remote.kind, ForgeKind::GitHub);
	}

	#[test]
	fn an_ipv6_server_is_not_taken_for_another() {
		let hosts = parse_fj_hosts(r#"{"hosts":{"[fd00::1]:3000":{}}}"#);
		assert_eq!(hosts, ["[fd00::1]".to_owned()].into());
		let servers = KnownServers {
			fj_hosts: hosts,
			saved: None,
		};
		let root = |raw: &str| normalize_remote_url_with(raw, &servers).map(|remote| remote.root);
		assert_eq!(root("https://[2001:db8::bad]/team/app"), None);
		assert_eq!(root("git@[2001:db8::bad]:team/app"), None);
		assert_eq!(root("git@[fd00::1]:team/app"), Some("https://[fd00::1]".into()));
	}

	#[test]
	fn a_port_in_a_remote_gets_only_the_login_made_for_it() {
		let json = r#"{"hosts":{
			"codeberg.org":{"Application":{"token":"a"}},
			"git.example.com:8443":{"Application":{"token":"b"}},
			"in.example.com/forgejo":{"Application":{"token":"c"}},
			"empty.example.com":{"Application":{"token":""}}
		}}"#;
		let token = |host: &str| parse_fj_token(json, host);
		assert_eq!(token("codeberg.org:9999"), None);
		assert_eq!(token("git.example.com:8443"), Some("b".into()));
		assert_eq!(token("git.example.com:9999"), None);
		assert_eq!(token("git.example.com"), None);
		assert_eq!(token("in.example.com/forgejo"), Some("c".into()));
		assert_eq!(token("in.example.com"), None);
		assert_eq!(token("empty.example.com"), None);
		// The port that `https` has anyway is not another one.
		let remote = normalize_remote_url_with("https://codeberg.org:443/team/app", &no_forgejo()).unwrap();
		assert_eq!(remote.host, "codeberg.org");
	}

	#[test]
	fn an_origin_is_known_unknown_unreadable_or_on_this_pc() {
		let origin = |raw: &str| origin_at(raw, &saved_server());
		for raw in [
			"forgejo@git.example.com:team/app.git",
			"git.example.com:/team/app.git",
			"[git@git.example.com:2222]:team/app.git",
			"[git.example.com]:team/app.git",
			"git+ssh://git@git.example.com/team/app.git",
			"HTTPS://git.example.com/git/team/app.git",
		] {
			let Some(Origin::Known(remote)) = origin(raw) else {
				panic!("{raw} is not known");
			};
			assert_eq!(remote.web_base, "https://git.example.com:8443/git/team/app", "{raw}");
		}
		assert_eq!(
			origin("git@gitlab.com:team/app.git"),
			Some(Origin::Unknown {
				host: "gitlab.com".into(),
				owner_repo: "team/app".into(),
			})
		);
		for raw in ["ftp://name:word@git.example.com/app", "https://git.example.com"] {
			assert_eq!(origin(raw), Some(Origin::Unreadable), "{raw}");
		}
		for raw in [
			"/srv/git/app.git",
			"../app",
			"./odd:name",
			"file:///srv/app",
			"C:/work/app",
			"C:\\work\\app",
			"app",
			"",
		] {
			assert_eq!(origin(raw), None, "{raw}");
		}
	}

	#[test]
	fn the_saved_login_comes_first_and_fj_fills_in() {
		let remote = remote_on("https://git.example.com/git");
		let chosen = |root: Option<&str>, saved: Result<&str, &str>, fj: Option<&str>| {
			let server = root.map(|root| SavedServer {
				host: "git.example.com".into(),
				root: root.to_owned(),
			});
			let saved_token = || saved.map(str::to_owned).map_err(str::to_owned);
			match Login::choose(&remote, server, saved_token, fj.map(str::to_owned)) {
				Ok(Login::Saved(token)) => format!("saved {token}"),
				Ok(Login::Fj(token)) => format!("fj {token}"),
				Ok(Login::None) => "none".into(),
				Err(reason) => format!("error {reason}"),
			}
		};
		let here = Some("https://git.example.com/git");
		assert_eq!(chosen(here, Ok("a"), Some("b")), "saved a");
		assert_eq!(chosen(here, Ok("a"), None), "saved a");
		assert_eq!(chosen(here, Err("no token"), Some("b")), "fj b");
		assert_eq!(chosen(here, Err("no token"), None), "error no token");
		assert_eq!(chosen(None, Ok("a"), Some("b")), "fj b");
		assert_eq!(chosen(None, Ok("a"), None), "none");
		// Saved for another server, port or folder.
		for root in [
			"https://git.example.org/git",
			"https://git.example.com:9999/git",
			"https://git.example.com",
		] {
			assert_eq!(chosen(Some(root), Ok("a"), None), "none", "{root}");
		}
	}

	async fn never() -> bool {
		panic!("only fj's login can be refreshed")
	}

	#[tokio::test]
	async fn an_expired_fj_login_is_refreshed_once() {
		let refused = || answer("401 Unauthorized", "", "{}");
		let fj = || Ok(Login::Fj("old".into()));
		let (root, asked) = serve(vec![refused(), answer("200 OK", "", "1")]).await;
		let remote = remote_on(&root);
		let tokens = std::cell::RefCell::new(vec!["new", "old"]);
		let next = || Ok(Login::Fj(tokens.borrow_mut().pop().unwrap().into()));
		let value = request_with(&remote, "/user", Ask::Get, next, || async { true }).await;
		assert_eq!(value.unwrap().value, serde_json::json!(1));
		let asked = asked.await.unwrap();
		assert!(
			asked[0].contains("token old") && asked[1].contains("token new"),
			"{asked:?}"
		);

		for works in [true, false] {
			let answers = if works {
				vec![refused(), refused()]
			} else {
				vec![refused()]
			};
			let (root, asked) = serve(answers).await;
			let remote = remote_on(&root);
			let err = request_with(&remote, "/user", Ask::Get, fj, || async move { works })
				.await
				.unwrap_err();
			assert!(err.contains("fj auth login"), "{err}");
			assert_eq!(asked.await.unwrap().len(), if works { 2 } else { 1 });
		}
	}

	#[tokio::test]
	async fn a_refused_saved_login_is_not_tried_again() {
		let (root, asked) = serve(vec![answer("401 Unauthorized", "", "{}")]).await;
		let saved = || Ok(Login::Saved("secret".into()));
		let remote = remote_on(&root);
		let err = request_with(&remote, "/user", Ask::Get, saved, never)
			.await
			.unwrap_err();
		assert!(err.contains("~/.config/forgejo/token"), "{err}");
		assert_eq!(asked.await.unwrap().len(), 1);
	}

	#[tokio::test]
	async fn writing_needs_a_login_and_sends_the_text() {
		let text = serde_json::json!({ "body": "hello" });
		let remote = remote_on("http://127.0.0.1:1");
		let none = || Ok(Login::None);
		let err = request_with(&remote, "/x", Ask::Post(&text), none, never)
			.await
			.unwrap_err();
		assert!(err.starts_with("no fj login"), "{err}");
		let broken = || Err("no token".to_owned());
		assert_eq!(
			request_with(&remote, "/x", Ask::Get, broken, never).await,
			Err("no token".into())
		);

		let (root, asked) = serve(vec![answer("201 Created", "", "{}")]).await;
		let saved = || Ok(Login::Saved("secret".into()));
		request_with(&remote_on(&root), "/x", Ask::Post(&text), saved, never)
			.await
			.unwrap();
		let asked = asked.await.unwrap().remove(0);
		assert!(asked.starts_with("POST /api/v1/x "), "{asked}");
		assert!(asked.ends_with(r#"{"body":"hello"}"#), "{asked}");
	}

	#[test]
	fn github_is_asked_through_gh() {
		let text = serde_json::json!({ "state": "closed" });
		let (args, input) = gh_call("/repos/a/b/issues/7", Ask::Patch(&text));
		assert_eq!(
			args,
			["api", "--method", "PATCH", "/repos/a/b/issues/7", "--input", "-"]
		);
		assert_eq!(input.as_deref(), Some(r#"{"state":"closed"}"#));
		let (args, input) = gh_call("/repos/a/b/issues", Ask::Get);
		assert_eq!((args.len(), input), (4, None));
		assert_eq!(
			gh_call("/repos/a/b/pulls/7", Ask::Get).0,
			["api", "--method", "GET", "/repos/a/b/pulls/7"]
		);
		assert_eq!(gh_call("/x", Ask::Delete).0[2], "DELETE");
		assert_eq!(gh_call("/x", Ask::Post(&text)).0[2], "POST");
	}

	#[tokio::test]
	async fn changing_and_removing_use_their_own_methods() {
		let text = serde_json::json!({ "state": "closed" });
		let none = || Ok(Login::None);
		let saved = || Ok(Login::Saved("secret".into()));
		for (ask, line) in [
			(Ask::Patch(&text), "PATCH /api/v1/x "),
			(Ask::Delete, "DELETE /api/v1/x "),
		] {
			let nowhere = remote_on("http://127.0.0.1:1");
			assert!(request_with(&nowhere, "/x", ask, none, never).await.is_err());
			let (root, asked) = serve(vec![answer("200 OK", "", "")]).await;
			let answer = request_with(&remote_on(&root), "/x", ask, saved, never).await.unwrap();
			assert_eq!(answer.value, serde_json::Value::Null);
			assert!(asked.await.unwrap()[0].starts_with(line));
		}
	}

	#[tokio::test]
	async fn a_token_that_is_no_text_and_a_silent_server_are_errors() {
		let remote = remote_on("http://127.0.0.1:1");
		let err = forgejo_send(&remote, "/x", Ask::Get, Some("se\ncret"))
			.await
			.unwrap_err();
		assert!(!err.contains("cret"), "{err}");
		let err = forgejo_send(&remote, "/x", Ask::Get, Some("secret")).await.unwrap_err();
		assert!(err.starts_with("git.example.com: ") && !err.contains("secret"), "{err}");
	}

	#[test]
	fn a_servers_error_is_cut_and_never_shows_the_token() {
		let shown = fit_to_show(" authorization: token secret ", Some("secret"));
		assert_eq!(shown, "authorization: token [token]");
		assert_eq!(fit_to_show(&"é".repeat(1000), None).chars().count(), MAX_DETAIL);
	}

	#[tokio::test]
	async fn a_request_carries_the_token_to_the_servers_folder() {
		let (root, asked) = serve(vec![answer(
			"200 OK",
			"x-total-count: 7\r\ndate: Thu, 31 Dec 2026 10:00:00 GMT\r\n",
			"[1]",
		)])
		.await;
		let remote = remote_on(&format!("{root}/git"));
		let response = forgejo_send(&remote, "/user", Ask::Get, Some("secret")).await.unwrap();
		let answer = forgejo_answer(&remote, response, &Login::None).await.unwrap();
		assert_eq!((answer.value, answer.total), (serde_json::json!([1]), Some(7)));
		assert_eq!(answer.given_at, Some("2026-12-31T10:00:00Z".parse().unwrap()));
		let asked = asked.await.unwrap().remove(0).to_lowercase();
		assert!(asked.starts_with("get /git/api/v1/user "), "{asked}");
		assert!(asked.contains("authorization: token secret"), "{asked}");
	}

	#[tokio::test]
	async fn a_redirect_is_followed_within_the_same_forgejo_only() {
		let moved = |to: &str| answer("307 Temporary Redirect", &format!("location: {to}\r\n"), "");
		let (root, asked) = serve(vec![moved("/api/v1/new"), answer("200 OK", "", "[2]")]).await;
		let response = forgejo_send(&remote_on(&root), "/old", Ask::Get, Some("secret"))
			.await
			.unwrap();
		assert_eq!(response.status(), 200);
		assert_eq!(asked.await.unwrap().len(), 2);

		let other = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
		let elsewhere = format!("http://{}/take", other.local_addr().unwrap());
		let (root, _asked) = serve(vec![moved(&elsewhere)]).await;
		let remote = remote_on(&root);
		let response = forgejo_send(&remote, "/old", Ask::Get, Some("secret")).await.unwrap();
		assert!(forgejo_answer(&remote, response, &Login::None).await.is_err());
		let reached = tokio::time::timeout(std::time::Duration::from_millis(200), other.accept()).await;
		assert!(reached.is_err(), "the other server was asked");

		// Another app on the same server, also one with a similar name.
		for elsewhere in ["/evil/take", "/git-evil/take"] {
			let (root, asked) = serve(vec![moved(elsewhere)]).await;
			let remote = remote_on(&format!("{root}/git"));
			let response = forgejo_send(&remote, "/old", Ask::Get, Some("secret")).await.unwrap();
			assert_eq!(response.status(), 307, "{elsewhere}");
			assert_eq!(asked.await.unwrap().len(), 1);
		}

		// Round and round.
		let (root, asked) = serve(vec![moved("/api/v1/old"); MAX_REDIRECTS + 1]).await;
		let response = forgejo_send(&remote_on(&root), "/old", Ask::Get, None).await.unwrap();
		assert_eq!(response.status(), 307);
		assert_eq!(asked.await.unwrap().len(), MAX_REDIRECTS + 1);
	}

	#[tokio::test]
	async fn a_refused_login_says_what_to_do_and_not_the_token() {
		let login = Login::Saved("secret".into());
		for status in ["401 Unauthorized", "403 Forbidden"] {
			let (root, _asked) = serve(vec![answer(status, "", r#"{"message":"secret"}"#)]).await;
			let remote = remote_on(&root);
			let response = forgejo_send(&remote, "/user", Ask::Get, login.token()).await.unwrap();
			let err = forgejo_answer(&remote, response, &login).await.unwrap_err();
			assert!(err.contains("~/.config/forgejo/token"), "{err}");
			assert!(!err.contains("secret"), "{err}");
		}
	}

	#[tokio::test]
	async fn another_failure_gives_the_servers_reason() {
		let (root, _asked) = serve(vec![answer("404 Not Found", "", r#"{"message":"no such repo"}"#)]).await;
		let remote = remote_on(&root);
		let response = forgejo_send(&remote, "/x", Ask::Get, None).await.unwrap();
		let err = forgejo_answer(&remote, response, &Login::None).await.unwrap_err();
		assert_eq!(err, "git.example.com returned 404: no such repo");

		for (status, body, expected) in [
			("502 Bad Gateway", "<p>down</p>", "returned 502: <p>down</p>"),
			("200 OK", "<p>hello</p>", "bad JSON"),
		] {
			let (root, _asked) = serve(vec![answer(status, "", body)]).await;
			let remote = remote_on(&root);
			let response = forgejo_send(&remote, "/x", Ask::Get, None).await.unwrap();
			let err = forgejo_answer(&remote, response, &Login::None).await.unwrap_err();
			assert!(err.contains(expected), "{err}");
		}
	}

	#[test]
	fn parse_git_config_remote_url_walks_sections() {
		let config = "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = git@github.com:moon/ide.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n[remote \"upstream\"]\n\turl = https://github.com/up/stream.git\n";
		assert_eq!(
			parse_git_config_remote_url(config, "origin"),
			Some("git@github.com:moon/ide.git".into())
		);
		assert_eq!(
			parse_git_config_remote_url(config, "upstream"),
			Some("https://github.com/up/stream.git".into())
		);
		assert_eq!(parse_git_config_remote_url(config, "fork"), None);
		// A `url` key outside any remote section must not match.
		assert_eq!(parse_git_config_remote_url("[core]\n\turl = x\n", "origin"), None);
	}

	#[test]
	fn parse_fj_hosts_collects_hosts_and_aliases() {
		let json = r#"{
			"hosts": {
				"codeberg.org": { "Application": { "token": "tok1" } },
				"git.example.com/forgejo": { "OAuth": { "token": "tok2", "refresh_token": "r", "expires_at": [2026, 1] } }
			},
			"aliases": { "cb": "codeberg.org", "work": "forge.corp.net" },
			"default_ssh": []
		}"#;
		let hosts = parse_fj_hosts(json);
		assert!(hosts.contains("codeberg.org"));
		assert!(hosts.contains("git.example.com"));
		assert!(hosts.contains("cb"));
		assert!(hosts.contains("forge.corp.net"));
		assert!(parse_fj_hosts("not json").is_empty());
		assert!(parse_fj_hosts("{}").is_empty());
	}

	#[test]
	fn parse_fj_token_handles_both_login_shapes() {
		let json = r#"{
			"hosts": {
				"codeberg.org": { "Application": { "token": "app-tok" } },
				"git.example.com": { "OAuth": { "token": "oauth-tok", "refresh_token": "r", "expires_at": [2026, 1] } }
			}
		}"#;
		assert_eq!(parse_fj_token(json, "codeberg.org"), Some("app-tok".into()));
		assert_eq!(parse_fj_token(json, "git.example.com"), Some("oauth-tok".into()));
		assert_eq!(parse_fj_token(json, "unknown.org"), None);
		assert_eq!(parse_fj_token("not json", "codeberg.org"), None);
	}

	#[test]
	fn parse_forgejo_pr_list_maps_fields_and_skips_broken_rows() {
		let json: serde_json::Value = serde_json::from_str(
			r#"[
			{
				"number": 42,
				"title": "Add feature",
				"user": { "login": "alice" },
				"head": { "ref": "feat/x", "sha": "abc123" },
				"draft": true,
				"updated_at": "2026-01-02T03:04:05Z",
				"html_url": "https://codeberg.org/moon/ide/pulls/42",
				"assignees": [ { "login": "bob" } ],
				"requested_reviewers": [ { "login": "carol" } ]
			},
			{ "number": 43, "title": "No head — skipped" }
		]"#,
		)
		.unwrap();
		let rows = parse_forgejo_pr_list(&json);
		assert_eq!(rows.len(), 1);
		let pr = &rows[0];
		assert_eq!(pr.number, 42);
		assert_eq!(pr.title, "Add feature");
		assert_eq!(pr.author, "alice");
		assert_eq!(pr.head_ref, "feat/x");
		assert_eq!(pr.head_sha, "abc123");
		assert!(pr.is_draft);
		assert_eq!(pr.updated_at, "2026-01-02T03:04:05Z");
		assert_eq!(pr.html_url, "https://codeberg.org/moon/ide/pulls/42");
		assert_eq!(pr.assignees, vec!["bob".to_owned()]);
		assert_eq!(pr.requested_reviewers, vec!["carol".to_owned()]);
	}
}
