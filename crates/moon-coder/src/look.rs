//! Canopy's eyes (ADR 0172): one screenshot of this PC, described by a model
//! on this PC, kept nowhere. The owner asks for each look; nothing watches.

use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::process::Command;
use url::{Host, Url};

use crate::models::CoderModels;

pub const TOOL: &str = "look_at_screen";

const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
const MODEL_TIMEOUT: Duration = Duration::from_secs(120);

/// Window classes and titles that belong to a password or unlock prompt. A
/// screenshot is never taken while one of them is on screen.
const SECRET_CLASSES: &[&str] = &[
	"polkit",
	"pinentry",
	"keyring",
	"gcr-prompter",
	"seahorse",
	"kwallet",
	"1password",
	"bitwarden",
	"keepassxc",
];
const SECRET_TITLES: &[&str] = &["password", "passphrase", "authentication required"];

pub const DEFAULT_QUESTION: &str = "Describe what is on this screenshot in a few sentences: the app, what the person seems to be doing, and any error or message that is visible.";

/// Why a look did not happen. The text is what the owner and the model read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LookError {
	#[error("Canopy can only look under Hyprland, and this session is not running in it.")]
	NotHyprland,
	#[error("`grim` is not installed, so there is no way to take a screenshot. Install it and ask again.")]
	GrimMissing,
	#[error("Not looking: {0} is on screen. Canopy never captures passwords, fullscreen windows or games.")]
	Refused(String),
	#[error(
		"Not looking: Canopy's model is not on this PC. A screenshot is only ever shown to a local model, so pick one under Settings > Models > Canopy model."
	)]
	CloudModel,
	#[error("Canopy has no local vision model to look with: {0}")]
	NoLocalModel(String),
	#[error("Could not take the screenshot: {0}")]
	Capture(String),
	#[error("The local model could not describe the screenshot: {0}")]
	Describe(String),
}

/// What to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
	/// The window you were using before Canopy.
	Window,
	/// The whole monitor with the focus.
	Screen,
}

impl Target {
	pub fn parse(word: Option<&str>) -> Option<Self> {
		match word {
			None | Some("window") => Some(Self::Window),
			Some("screen") => Some(Self::Screen),
			Some(_) => None,
		}
	}
}

/// A region of the desktop, as `grim` names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Area {
	Window { x: i32, y: i32, width: i32, height: i32 },
	Output(String),
}

/// The desktop Canopy looks at: what is on it, and a picture of it.
#[async_trait]
pub trait Screen: Send + Sync {
	/// `hyprctl clients -j`.
	async fn clients(&self) -> Result<String, LookError>;
	/// `hyprctl monitors -j`.
	async fn monitors(&self) -> Result<String, LookError>;
	/// Writes a PNG of `area` to `out`.
	async fn grab(&self, area: &Area, out: &Path) -> Result<(), LookError>;
}

/// What describes a picture: a model that runs on this PC.
#[async_trait]
pub trait Eyes: Send + Sync {
	async fn describe(&self, png: Vec<u8>, question: &str) -> Result<String, LookError>;
}

/// Hyprland for the windows and `grim` for the picture.
pub struct Hyprland {
	/// Set only inside a Hyprland session.
	signature: Option<std::ffi::OsString>,
	grim: std::ffi::OsString,
}

impl Hyprland {
	pub fn from_env() -> Self {
		Self {
			signature: std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE"),
			grim: "grim".into(),
		}
	}

	async fn hyprctl(&self, what: &str) -> Result<String, LookError> {
		if self.signature.is_none() {
			return Err(LookError::NotHyprland);
		}
		let mut command = Command::new("hyprctl");
		command.args([what, "-j"]).kill_on_drop(true);
		let output = run(command).await.map_err(|err| match err {
			RunError::Missing => LookError::NotHyprland,
			RunError::Failed(why) => LookError::Capture(why),
		})?;
		String::from_utf8(output).map_err(|err| LookError::Capture(err.to_string()))
	}
}

#[async_trait]
impl Screen for Hyprland {
	async fn clients(&self) -> Result<String, LookError> {
		self.hyprctl("clients").await
	}

	async fn monitors(&self) -> Result<String, LookError> {
		self.hyprctl("monitors").await
	}

	async fn grab(&self, area: &Area, out: &Path) -> Result<(), LookError> {
		let mut command = Command::new(&self.grim);
		command.args(["-t", "png"]).kill_on_drop(true);
		match area {
			Area::Window { x, y, width, height } => {
				command.arg("-g").arg(format!("{x},{y} {width}x{height}"));
			}
			Area::Output(name) => {
				command.arg("-o").arg(name);
			}
		}
		command.arg(out);
		run(command).await.map_err(|err| match err {
			RunError::Missing => LookError::GrimMissing,
			RunError::Failed(why) => LookError::Capture(why),
		})?;
		Ok(())
	}
}

enum RunError {
	Missing,
	Failed(String),
}

/// Runs a command to its end, with a time limit. Only a short reason is kept
/// on failure; a command's output may show the screen.
async fn run(mut command: Command) -> Result<Vec<u8>, RunError> {
	let waiting = tokio::time::timeout(COMMAND_TIMEOUT, command.output());
	let output = match waiting.await {
		Err(_) => return Err(RunError::Failed("it took too long".into())),
		Ok(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => return Err(RunError::Missing),
		Ok(Err(err)) => return Err(RunError::Failed(err.to_string())),
		Ok(Ok(output)) => output,
	};
	if !output.status.success() {
		return Err(RunError::Failed(format!("it exited with {}", output.status)));
	}
	Ok(output.stdout)
}

#[derive(Debug, Deserialize)]
struct Workspace {
	id: i64,
}

#[derive(Debug, Deserialize)]
struct Monitor {
	name: String,
	#[serde(default)]
	focused: bool,
	#[serde(rename = "activeWorkspace")]
	active_workspace: Workspace,
	#[serde(rename = "specialWorkspace")]
	special_workspace: Option<Workspace>,
}

#[derive(Debug, Deserialize)]
struct Client {
	#[serde(default)]
	class: String,
	#[serde(default, rename = "initialClass")]
	initial_class: String,
	#[serde(default)]
	title: String,
	#[serde(default, rename = "initialTitle")]
	initial_title: String,
	#[serde(default)]
	fullscreen: Value,
	#[serde(default)]
	mapped: bool,
	#[serde(default)]
	hidden: bool,
	#[serde(default)]
	at: [i32; 2],
	#[serde(default)]
	size: [i32; 2],
	#[serde(default)]
	pid: u32,
	#[serde(default, rename = "focusHistoryID")]
	focus_history: i64,
	workspace: Workspace,
}

impl Client {
	fn is_fullscreen(&self) -> bool {
		match &self.fullscreen {
			Value::Bool(on) => *on,
			Value::Number(level) => level.as_i64().is_some_and(|level| level > 0),
			_ => false,
		}
	}

	fn is_secret(&self) -> bool {
		let classes = [&self.class, &self.initial_class].map(|name| name.to_lowercase());
		let titles = [&self.title, &self.initial_title].map(|name| name.to_lowercase());
		let by_class = classes
			.iter()
			.any(|class| SECRET_CLASSES.iter().any(|secret| class.contains(secret)));
		let by_title = titles
			.iter()
			.any(|title| SECRET_TITLES.iter().any(|secret| title.contains(secret)));
		by_class || by_title
	}

	fn name(&self) -> &str {
		if self.class.is_empty() {
			return "a window";
		}
		&self.class
	}
}

/// The windows a screenshot could show: mapped, not hidden, on a workspace a
/// monitor displays. Canopy's own window is left out.
fn visible_clients(clients: &str, monitors: &[Monitor], own_pid: u32) -> Result<Vec<Client>, LookError> {
	let clients: Vec<Client> =
		serde_json::from_str(clients).map_err(|_| LookError::Capture("Hyprland's window list is unreadable".into()))?;
	let shown = |client: &Client| {
		monitors.iter().any(|monitor| {
			let special = monitor.special_workspace.as_ref().map(|workspace| workspace.id);
			client.workspace.id == monitor.active_workspace.id || special == Some(client.workspace.id)
		})
	};
	Ok(
		clients
			.into_iter()
			.filter(|client| client.mapped && !client.hidden && client.pid != own_pid && shown(client))
			.collect(),
	)
}

/// Refuses while a password prompt or a fullscreen window is on screen. The
/// picture shows everything in its area, so every visible window counts.
fn judge(visible: &[Client]) -> Result<(), LookError> {
	if let Some(client) = visible.iter().find(|client| client.is_secret()) {
		return Err(LookError::Refused(format!(
			"a password or unlock prompt ({})",
			client.name()
		)));
	}
	if let Some(client) = visible.iter().find(|client| client.is_fullscreen()) {
		return Err(LookError::Refused(format!("a fullscreen window ({})", client.name())));
	}
	Ok(())
}

/// Checks the desktop and names the area to capture.
async fn choose_area(screen: &dyn Screen, own_pid: u32, target: Target) -> Result<Area, LookError> {
	let monitors: Vec<Monitor> = serde_json::from_str(&screen.monitors().await?)
		.map_err(|_| LookError::Capture("Hyprland's monitor list is unreadable".into()))?;
	let visible = visible_clients(&screen.clients().await?, &monitors, own_pid)?;
	judge(&visible)?;
	if target == Target::Screen {
		let monitor = monitors
			.iter()
			.find(|monitor| monitor.focused)
			.or(monitors.first())
			.ok_or_else(|| LookError::Capture("there is no monitor".into()))?;
		return Ok(Area::Output(monitor.name.clone()));
	}
	let window = visible
		.iter()
		.min_by_key(|client| client.focus_history)
		.ok_or_else(|| LookError::Capture("there is no other window to look at".into()))?;
	Ok(Area::Window {
		x: window.at[0],
		y: window.at[1],
		width: window.size[0],
		height: window.size[1],
	})
}

/// A directory of our own for one screenshot, removed when this goes away.
struct Shot {
	dir: PathBuf,
}

impl Shot {
	fn new(scratch: &Path) -> Result<Self, LookError> {
		let dir = scratch.join(uuid::Uuid::new_v4().to_string());
		let made = std::fs::create_dir_all(&dir).and_then(|()| restrict(&dir));
		let shot = Self { dir };
		made.map_err(|err| LookError::Capture(err.to_string()))?;
		Ok(shot)
	}

	fn file(&self) -> PathBuf {
		self.dir.join("screen.png")
	}
}

impl Drop for Shot {
	fn drop(&mut self) {
		let _ = std::fs::remove_dir_all(&self.dir);
	}
}

#[cfg(unix)]
fn restrict(dir: &Path) -> std::io::Result<()> {
	use std::os::unix::fs::PermissionsExt;
	std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn restrict(_dir: &Path) -> std::io::Result<()> {
	Ok(())
}

/// Whether a look could happen now, without taking it. Asked before the
/// owner is, so a card never offers a look that would be refused.
pub async fn preflight(screen: &dyn Screen, own_pid: u32, target: Target) -> Result<(), LookError> {
	choose_area(screen, own_pid, target).await.map(|_| ())
}

/// Takes one screenshot into `scratch`, reads it, deletes it, and has `eyes`
/// describe it. The file is gone before the model is asked.
pub async fn look(
	screen: &dyn Screen,
	eyes: &dyn Eyes,
	scratch: &Path,
	own_pid: u32,
	target: Target,
	question: &str,
) -> Result<String, LookError> {
	let area = choose_area(screen, own_pid, target).await?;
	let shot = Shot::new(scratch)?;
	let grabbed = screen.grab(&area, &shot.file()).await;
	let png = match grabbed {
		Ok(()) => tokio::fs::read(shot.file())
			.await
			.map_err(|err| LookError::Capture(err.to_string())),
		Err(err) => Err(err),
	};
	drop(shot);
	eyes.describe(png?, question).await
}

/// A model served on this PC, over the OpenAI-compatible chat route that
/// Ollama, llama.cpp and vLLM all offer.
pub struct LocalModel {
	chat_url: Url,
	model: String,
}

impl LocalModel {
	/// The model Canopy's chat uses, if it runs on this PC and can see.
	pub fn of_chat(models: &CoderModels) -> Result<Self, LookError> {
		if models.active_claude_code().is_some() || models.active_open_code().is_some() {
			return Err(LookError::CloudModel);
		}
		let crate::models::ResolvedProvider::Custom { base_url, .. } = models.resolve_route() else {
			return Err(LookError::CloudModel);
		};
		let model = models.standard();
		Self::on_this_pc(&base_url, &model, models.supports_images(&model))
	}

	fn on_this_pc(base_url: &str, model: &str, sees: Option<bool>) -> Result<Self, LookError> {
		let mut base = Url::parse(base_url.trim()).map_err(|_| LookError::CloudModel)?;
		let local = match base.host() {
			Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
			Some(Host::Ipv4(address)) => address.is_loopback(),
			Some(Host::Ipv6(address)) => address.is_loopback(),
			None => false,
		};
		let lowered = model.to_lowercase();
		let hosted_by_ollama = lowered.ends_with("-cloud") || lowered.ends_with(":cloud");
		if !matches!(base.scheme(), "http" | "https") || !local || hosted_by_ollama {
			return Err(LookError::CloudModel);
		}
		if model.trim().is_empty() {
			return Err(LookError::NoLocalModel("no model is chosen".into()));
		}
		if sees == Some(false) {
			return Err(LookError::NoLocalModel(format!(
				"{model} cannot read images. Choose a vision model under Settings > Models > Canopy model."
			)));
		}
		let path = format!("{}/chat/completions", base.path().trim_end_matches('/'));
		base.set_path(&path);
		Ok(Self {
			chat_url: base,
			model: model.to_owned(),
		})
	}
}

#[async_trait]
impl Eyes for LocalModel {
	async fn describe(&self, png: Vec<u8>, question: &str) -> Result<String, LookError> {
		let fitted = tokio::task::spawn_blocking(move || {
			let data_url = format!(
				"data:image/png;base64,{}",
				base64::engine::general_purpose::STANDARD.encode(png)
			);
			crate::images::fit_attachment(crate::inference::ImageAttachment {
				data_url,
				mime: "image/png".into(),
			})
		})
		.await
		.map_err(|err| LookError::Describe(err.to_string()))?;
		let body = json!({
			"model": self.model,
			"stream": false,
			"messages": [{
				"role": "user",
				"content": [
					{ "type": "text", "text": question },
					{ "type": "image_url", "image_url": { "url": fitted.data_url } },
				],
			}],
		});
		// No proxy and no redirect: the screenshot goes to this address and nowhere else.
		let client = reqwest::Client::builder()
			.no_proxy()
			.redirect(reqwest::redirect::Policy::none())
			.timeout(MODEL_TIMEOUT)
			.build()
			.map_err(|err| LookError::Describe(err.to_string()))?;
		let response = client
			.post(self.chat_url.clone())
			.json(&body)
			.send()
			.await
			.map_err(|_| LookError::Describe("the local model server did not answer. Is it running?".into()))?;
		if !response.status().is_success() {
			return Err(LookError::Describe(format!(
				"the server answered {}",
				response.status()
			)));
		}
		let answer: Value = response
			.json()
			.await
			.map_err(|_| LookError::Describe("the answer was not understood".into()))?;
		let text = answer["choices"][0]["message"]["content"].as_str().unwrap_or("").trim();
		if text.is_empty() {
			return Err(LookError::Describe("the model said nothing".into()));
		}
		Ok(text.to_owned())
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::sync::Mutex;
	use tokio::io::{AsyncReadExt, AsyncWriteExt};
	use tokio::net::TcpListener;

	const OWN_PID: u32 = 100;

	fn client(class: &str, title: &str, workspace: i64, focus: i64) -> Value {
		json!({
			"class": class, "initialClass": class, "title": title, "initialTitle": title,
			"fullscreen": 0, "mapped": true, "hidden": false, "at": [10, 20], "size": [300, 200],
			"pid": 7, "focusHistoryID": focus, "workspace": { "id": workspace },
		})
	}

	fn monitors() -> String {
		json!([
			{ "name": "eDP-1", "focused": false, "activeWorkspace": { "id": 1 }, "specialWorkspace": { "id": 0 } },
			{ "name": "DP-2", "focused": true, "activeWorkspace": { "id": 2 }, "specialWorkspace": { "id": 0 } },
		])
		.to_string()
	}

	struct FakeScreen {
		clients: Vec<Value>,
		grabs: Mutex<Vec<Area>>,
		grab_fails: bool,
	}

	impl FakeScreen {
		fn showing(clients: Vec<Value>) -> Self {
			Self {
				clients,
				grabs: Mutex::default(),
				grab_fails: false,
			}
		}

		fn grabbed(&self) -> Vec<Area> {
			self.grabs.lock().unwrap().clone()
		}
	}

	#[async_trait]
	impl Screen for FakeScreen {
		async fn clients(&self) -> Result<String, LookError> {
			Ok(Value::Array(self.clients.clone()).to_string())
		}

		async fn monitors(&self) -> Result<String, LookError> {
			Ok(monitors())
		}

		async fn grab(&self, area: &Area, out: &Path) -> Result<(), LookError> {
			self.grabs.lock().unwrap().push(area.clone());
			std::fs::write(out, b"pretend png").unwrap();
			if self.grab_fails {
				return Err(LookError::Capture("grim failed".into()));
			}
			Ok(())
		}
	}

	/// Describes by first checking that the screenshot is already off the disk.
	struct FakeEyes {
		scratch: PathBuf,
		fails: bool,
		seen: Mutex<Vec<Vec<u8>>>,
	}

	impl FakeEyes {
		fn new(scratch: &Path, fails: bool) -> Self {
			Self {
				scratch: scratch.to_owned(),
				fails,
				seen: Mutex::default(),
			}
		}
	}

	#[async_trait]
	impl Eyes for FakeEyes {
		async fn describe(&self, png: Vec<u8>, _question: &str) -> Result<String, LookError> {
			assert!(files_under(&self.scratch).is_empty(), "the file was still on disk");
			self.seen.lock().unwrap().push(png);
			if self.fails {
				return Err(LookError::Describe("model down".into()));
			}
			Ok("A terminal with a failing build.".into())
		}
	}

	fn files_under(dir: &Path) -> Vec<PathBuf> {
		let mut found = Vec::new();
		for entry in std::fs::read_dir(dir).unwrap().flatten() {
			let path = entry.path();
			if path.is_dir() {
				found.extend(files_under(&path));
			}
			found.push(path);
		}
		found
	}

	async fn looked(screen: &FakeScreen, eyes: &FakeEyes, scratch: &Path, target: Target) -> Result<String, LookError> {
		look(screen, eyes, scratch, OWN_PID, target, "what?").await
	}

	#[tokio::test]
	async fn a_look_describes_the_window_and_leaves_no_file() {
		let scratch = tempfile::tempdir().unwrap();
		let screen = FakeScreen::showing(vec![client("kitty", "build", 2, 1), client("firefox", "docs", 2, 3)]);
		let eyes = FakeEyes::new(scratch.path(), false);
		let said = looked(&screen, &eyes, scratch.path(), Target::Window).await.unwrap();
		assert_eq!(said, "A terminal with a failing build.");
		assert_eq!(
			screen.grabbed(),
			[Area::Window {
				x: 10,
				y: 20,
				width: 300,
				height: 200
			}]
		);
		assert_eq!(eyes.seen.lock().unwrap().as_slice(), [b"pretend png".to_vec()]);
		assert!(files_under(scratch.path()).is_empty());
	}

	#[tokio::test]
	async fn the_file_is_gone_when_the_model_or_the_capture_fails() {
		let scratch = tempfile::tempdir().unwrap();
		let mut screen = FakeScreen::showing(vec![client("kitty", "build", 2, 1)]);
		let eyes = FakeEyes::new(scratch.path(), true);
		let err = looked(&screen, &eyes, scratch.path(), Target::Window)
			.await
			.unwrap_err();
		assert_eq!(err, LookError::Describe("model down".into()));
		assert!(files_under(scratch.path()).is_empty());

		screen.grab_fails = true;
		let eyes = FakeEyes::new(scratch.path(), false);
		let err = looked(&screen, &eyes, scratch.path(), Target::Window)
			.await
			.unwrap_err();
		assert_eq!(err, LookError::Capture("grim failed".into()));
		assert!(
			eyes.seen.lock().unwrap().is_empty(),
			"nothing is described after a failed capture"
		);
		assert!(files_under(scratch.path()).is_empty());
	}

	#[tokio::test]
	async fn canopy_looks_past_itself_and_at_the_focused_monitor_on_request() {
		let scratch = tempfile::tempdir().unwrap();
		let mut canopy = client("moon-ide", "Canopy", 2, 0);
		canopy["pid"] = json!(OWN_PID);
		canopy["fullscreen"] = json!(2);
		let mut earlier = client("kitty", "build", 2, 1);
		earlier["at"] = json!([5, 6]);
		let screen = FakeScreen::showing(vec![canopy, earlier, client("firefox", "docs", 2, 4)]);
		let eyes = FakeEyes::new(scratch.path(), false);
		looked(&screen, &eyes, scratch.path(), Target::Window).await.unwrap();
		looked(&screen, &eyes, scratch.path(), Target::Screen).await.unwrap();
		assert_eq!(
			screen.grabbed(),
			[
				Area::Window {
					x: 5,
					y: 6,
					width: 300,
					height: 200
				},
				Area::Output("DP-2".into()),
			]
		);
	}

	#[tokio::test]
	async fn a_fullscreen_window_stops_the_look() {
		let scratch = tempfile::tempdir().unwrap();
		for fullscreen in [json!(1), json!(2), json!(true)] {
			let mut game = client("steam_app_1", "Game", 2, 0);
			game["fullscreen"] = fullscreen;
			let screen = FakeScreen::showing(vec![game, client("kitty", "build", 2, 1)]);
			let eyes = FakeEyes::new(scratch.path(), false);
			for target in [Target::Window, Target::Screen] {
				let err = looked(&screen, &eyes, scratch.path(), target).await.unwrap_err();
				assert!(matches!(err, LookError::Refused(why) if why.contains("fullscreen")));
			}
			assert!(screen.grabbed().is_empty(), "no picture is taken");
			assert!(eyes.seen.lock().unwrap().is_empty());
		}
	}

	#[tokio::test]
	async fn every_password_prompt_stops_the_look() {
		let scratch = tempfile::tempdir().unwrap();
		let prompts = [
			("org.kde.polkit-kde-authentication-agent-1", "Authentication"),
			("pinentry-gtk", "Pinentry"),
			("gnome-keyring-prompt", "Unlock"),
			("1Password", "1Password"),
			("Bitwarden", "Bitwarden"),
			("org.keepassxc.KeePassXC", "KeePassXC"),
			("some-dialog", "Enter password"),
			("some-dialog", "Enter passphrase for key"),
			("some-dialog", "Authentication Required"),
		];
		for (class, title) in prompts {
			let screen = FakeScreen::showing(vec![client("kitty", "build", 2, 0), client(class, title, 2, 1)]);
			let eyes = FakeEyes::new(scratch.path(), false);
			for target in [Target::Window, Target::Screen] {
				let err = looked(&screen, &eyes, scratch.path(), target).await.unwrap_err();
				assert!(
					matches!(&err, LookError::Refused(why) if why.contains("password")),
					"{class} / {title}: {err:?}"
				);
			}
			assert!(screen.grabbed().is_empty());
		}
	}

	#[tokio::test]
	async fn windows_that_are_not_on_screen_do_not_stop_the_look() {
		let scratch = tempfile::tempdir().unwrap();
		let mut covered = client("pinentry", "Pinentry", 9, 2);
		let mut hidden = client("1password", "1Password", 2, 3);
		hidden["hidden"] = json!(true);
		let mut unmapped = client("bitwarden", "Bitwarden", 2, 4);
		unmapped["mapped"] = json!(false);
		covered["fullscreen"] = json!(1);
		let screen = FakeScreen::showing(vec![client("kitty", "build", 2, 1), covered, hidden, unmapped]);
		let eyes = FakeEyes::new(scratch.path(), false);
		looked(&screen, &eyes, scratch.path(), Target::Screen).await.unwrap();
		assert_eq!(screen.grabbed(), [Area::Output("DP-2".into())]);
	}

	#[tokio::test]
	async fn outside_hyprland_or_without_grim_the_look_says_so() {
		let outside = Hyprland {
			signature: None,
			grim: "grim".into(),
		};
		assert_eq!(outside.clients().await.unwrap_err(), LookError::NotHyprland);
		assert_eq!(outside.monitors().await.unwrap_err(), LookError::NotHyprland);

		let no_grim = Hyprland {
			signature: Some("x".into()),
			grim: "grim-that-is-not-installed".into(),
		};
		let scratch = tempfile::tempdir().unwrap();
		let area = Area::Output("DP-2".into());
		let err = no_grim.grab(&area, &scratch.path().join("a.png")).await.unwrap_err();
		assert_eq!(err, LookError::GrimMissing);
	}

	#[test]
	fn only_a_model_on_this_pc_that_can_see_is_used() {
		let ok = |url: &str, model: &str, sees: Option<bool>| LocalModel::on_this_pc(url, model, sees);
		for url in [
			"http://127.0.0.1:11434/v1",
			"http://localhost:11434/v1/",
			"http://[::1]:8080/v1",
		] {
			assert!(ok(url, "qwen2.5vl:7b", None).is_ok(), "{url}");
			assert!(ok(url, "qwen2.5vl:7b", Some(true)).is_ok(), "{url}");
		}
		for url in [
			"https://api.openai.com/v1",
			"http://192.168.1.20:11434/v1",
			"http://127.0.0.1.evil.example/v1",
			"http://127.0.0.1@evil.example/v1",
			"http://localhost.evil.example/v1",
			"ftp://127.0.0.1/v1",
			"not a url",
		] {
			assert_eq!(
				ok(url, "qwen2.5vl:7b", None).err(),
				Some(LookError::CloudModel),
				"{url}"
			);
		}
		for model in ["gpt-oss:120b-cloud", "kimi-k2:cloud", "Qwen3-VL:235B-CLOUD"] {
			assert_eq!(
				ok("http://127.0.0.1:11434/v1", model, None).err(),
				Some(LookError::CloudModel),
				"{model}"
			);
		}
		assert!(matches!(
			ok("http://127.0.0.1:11434/v1", "llama3.2", Some(false)).err(),
			Some(LookError::NoLocalModel(_))
		));
		assert!(matches!(
			ok("http://127.0.0.1:11434/v1", " ", None).err(),
			Some(LookError::NoLocalModel(_))
		));
	}

	#[test]
	fn canopys_chat_model_decides_where_the_screenshot_may_go() {
		use moon_protocol::coder_models::{CoderProviderConfig, ProviderKind};
		let provider = |kind, base_url: &str| CoderProviderConfig {
			id: "mine".into(),
			label: "Mine".into(),
			kind,
			base_url: base_url.into(),
			standard_model: "qwen2.5vl:7b".into(),
			cheap_model: String::new(),
			payload_cap_mb: None,
			subagent_model: None,
			has_api_key: false,
		};
		let with = |entry: Option<CoderProviderConfig>| CoderModels {
			active_provider: entry.as_ref().map(|entry| entry.id.clone()),
			providers: entry.into_iter().collect(),
			..CoderModels::default()
		};
		let refused = |models: &CoderModels| LocalModel::of_chat(models).err();
		assert_eq!(
			refused(&with(None)),
			Some(LookError::CloudModel),
			"the Hugging Face route"
		);
		let hosted = provider(ProviderKind::Custom, "https://models.example.com/v1");
		assert_eq!(refused(&with(Some(hosted))), Some(LookError::CloudModel));
		for kind in [
			ProviderKind::Anthropic,
			ProviderKind::OpenRouter,
			ProviderKind::Gemini,
			ProviderKind::ChatGpt,
			ProviderKind::ClaudeCode,
			ProviderKind::OpenCode,
		] {
			let account = provider(kind, "http://127.0.0.1:11434/v1");
			assert_eq!(refused(&with(Some(account))), Some(LookError::CloudModel), "{kind:?}");
		}
		let local = provider(ProviderKind::Custom, "http://127.0.0.1:11434/v1");
		assert!(LocalModel::of_chat(&with(Some(local))).is_ok());
	}

	/// A server on this PC that answers one request with `status` and `body`
	/// and hands back what it was sent.
	async fn serve_once(status: &str, body: String) -> (String, tokio::task::JoinHandle<String>) {
		let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
		let url = format!("http://{}/v1", listener.local_addr().unwrap());
		let status = status.to_owned();
		let task = tokio::spawn(async move {
			let (mut stream, _) = listener.accept().await.unwrap();
			let mut request = Vec::new();
			let mut chunk = [0u8; 8192];
			loop {
				let read = stream.read(&mut chunk).await.unwrap();
				request.extend_from_slice(&chunk[..read]);
				let text = String::from_utf8_lossy(&request).to_string();
				let Some((head, rest)) = text.split_once("\r\n\r\n") else {
					continue;
				};
				let wanted = head
					.lines()
					.find_map(|line| {
						let lowered = line.to_lowercase();
						lowered
							.strip_prefix("content-length: ")
							.map(|n| n.trim().parse::<usize>().unwrap())
					})
					.unwrap_or(0);
				if rest.len() >= wanted {
					break;
				}
			}
			let reply = format!(
				"HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nlocation: http://example.invalid/\r\nconnection: close\r\n\r\n{body}",
				body.len()
			);
			stream.write_all(reply.as_bytes()).await.unwrap();
			String::from_utf8_lossy(&request).to_string()
		});
		(url, task)
	}

	fn tiny_png() -> Vec<u8> {
		let mut bytes = Vec::new();
		let image = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
		image
			.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
			.unwrap();
		bytes
	}

	#[tokio::test]
	async fn a_local_model_describes_the_picture_over_the_chat_route() {
		let answer = json!({ "choices": [{ "message": { "content": "  A code editor.  " } }] }).to_string();
		let (url, request) = serve_once("200 OK", answer).await;
		let model = LocalModel::on_this_pc(&url, "qwen2.5vl:7b", None).unwrap();
		let said = model.describe(tiny_png(), "what is this?").await.unwrap();
		assert_eq!(said, "A code editor.");
		let sent = request.await.unwrap();
		assert!(sent.starts_with("POST /v1/chat/completions "), "{sent}");
		assert!(sent.contains("\"model\":\"qwen2.5vl:7b\"") && sent.contains("what is this?"));
		assert!(sent.contains("data:image/png;base64,"));
	}

	#[tokio::test]
	async fn a_model_that_fails_or_redirects_gives_no_description() {
		for (status, body) in [
			("500 Internal Server Error", "{}".to_owned()),
			("307 Temporary Redirect", "{}".to_owned()),
			("200 OK", "not json".to_owned()),
			(
				"200 OK",
				json!({ "choices": [{ "message": { "content": " " } }] }).to_string(),
			),
		] {
			let (url, request) = serve_once(status, body).await;
			let model = LocalModel::on_this_pc(&url, "qwen2.5vl:7b", None).unwrap();
			let err = model.describe(tiny_png(), "what?").await.unwrap_err();
			assert!(matches!(err, LookError::Describe(_)), "{status}: {err:?}");
			request.await.unwrap();
		}
		let model = LocalModel::on_this_pc("http://127.0.0.1:9/v1", "qwen2.5vl:7b", None).unwrap();
		assert!(matches!(
			model.describe(tiny_png(), "what?").await.unwrap_err(),
			LookError::Describe(why) if why.contains("Is it running")
		));
	}
}
