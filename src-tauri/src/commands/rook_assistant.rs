use crate::state::AppState;
#[cfg(unix)]
use moon_protocol::assistant::{CanopyCards, CanopyRequest, RookAction, RookWorkspace};
use moon_protocol::MoonError;
#[cfg(unix)]
use std::time::Duration;
use tauri::State;
#[cfg(unix)]
use tokio::io::AsyncWriteExt;

pub const WIDTH: u32 = 486;
pub const MIN_HEIGHT: u32 = 84;

#[tauri::command]
pub fn canopy_drag(window: tauri::WebviewWindow) -> Result<(), String> {
	if !rook_assistant_requested() {
		return Err("Only Canopy can move the popup".into());
	}
	window.start_dragging().map_err(|err| err.to_string())
}

// Canopy's popup and a workspace window's Sessions page, both the owner's own.
#[cfg(unix)]
fn require_owners_window(window: &tauri::WebviewWindow) -> Result<(), MoonError> {
	if window.label() != "main" {
		return Err(MoonError::invalid("Only Rook's own window controls sessions"));
	}
	Ok(())
}

#[cfg(unix)]
#[tauri::command]
pub async fn canopy_permissions(
	window: tauri::WebviewWindow,
	state: State<'_, AppState>,
	request: CanopyRequest,
) -> Result<CanopyCards, MoonError> {
	require_owners_window(&window)?;
	let dir = crate::resolve_workspaces_dir().map_err(MoonError::internal)?;
	let catalog = moon_core::app_state::load(&state.config_dir).await?.workspaces;
	rook_assistant::canopy(&dir, catalog, request)
		.await
		.map_err(|err| MoonError::internal(err.to_string()))
}

/// Fit the native surface to its contents so a collapsed bubble never blocks
/// mouse clicks in the area previously occupied by the conversation.
#[tauri::command]
pub fn rook_popup_resize(window: tauri::WebviewWindow, height: u32) -> Result<(), String> {
	if !rook_assistant_requested() {
		return Err("This is not a popup".into());
	}
	let height = height.clamp(MIN_HEIGHT, 560);
	// GTK normally chooses a 200px natural height for a fixed web view.
	// Keep both size hints in step with the content on Wayland.
	#[cfg(target_os = "linux")]
	{
		use gtk::{gdk, prelude::*};
		let native = window.gtk_window().map_err(|err| err.to_string())?;
		let (w, h) = (WIDTH as i32, height as i32);
		native.set_geometry_hints(
			None::<&gtk::Window>,
			Some(&gdk::Geometry::new(
				w,
				h,
				w,
				h,
				0,
				0,
				0,
				0,
				0.,
				0.,
				gdk::Gravity::Center,
			)),
			gdk::WindowHints::MIN_SIZE | gdk::WindowHints::MAX_SIZE,
		);
		native.set_size_request(w, h);
	}
	window
		.set_size(tauri::LogicalSize::new(WIDTH, height))
		.map_err(|err| err.to_string())
}

#[tauri::command]
pub fn rook_assistant_requested() -> bool {
	cfg!(unix) && std::env::args().any(|arg| arg == "--assistant")
}

#[tauri::command]
pub fn rook_popup_visible(app: tauri::AppHandle, visible: bool) -> Result<(), String> {
	use tauri::Manager;
	if !rook_assistant_requested() {
		return Err("This is not a popup".into());
	}
	if visible {
		crate::focus_socket::focus_main_window(&app);
	} else if let Some(window) = app.get_webview_window("main") {
		window.hide().map_err(|e| e.to_string())?;
	}
	Ok(())
}

#[cfg(unix)]
#[tauri::command]
pub async fn rook_assistant(
	window: tauri::WebviewWindow,
	state: State<'_, AppState>,
	host: Option<String>,
	action: RookAction,
) -> Result<Vec<RookWorkspace>, MoonError> {
	require_owners_window(&window)?;
	let catalog = moon_core::app_state::load(&state.config_dir).await?.workspaces;
	let Some(host) = host else {
		let dir = crate::resolve_workspaces_dir().map_err(MoonError::internal)?;
		return rook_assistant::dispatch(&dir, catalog, action)
			.await
			.map_err(|err| MoonError::internal(err.to_string()));
	};
	let target = catalog
		.iter()
		.filter_map(|m| m.remote.as_ref())
		.find(|r| r.host == host)
		.ok_or_else(|| MoonError::invalid("Add this host as a remote workspace first"))?;
	let ssh = crate::remote_workspace::Ssh::for_target(target)?;
	tokio::time::timeout(Duration::from_secs(20), remote(ssh, action))
		.await
		.map_err(|_| MoonError::internal("Remote Rook timed out. Check the session before retrying."))?
		.map_err(|e| MoonError::internal(e.to_string()))
}

#[cfg(unix)]
async fn remote(ssh: crate::remote_workspace::Ssh, action: RookAction) -> anyhow::Result<Vec<RookWorkspace>> {
	use std::process::Stdio;
	// Only the fixed subcommand crosses the shell. Text and identifiers travel over stdin.
	let mut child = ssh
		.command()
		.arg("sh -lc 'exec moon-remote assistant'")
		.kill_on_drop(true)
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.spawn()?;
	let data = serde_json::to_vec(&action)?;
	child
		.stdin
		.take()
		.ok_or_else(|| anyhow::anyhow!("Missing SSH input"))?
		.write_all(&data)
		.await?;
	let output = child.wait_with_output().await?;
	anyhow::ensure!(
		output.status.success(),
		"Remote Rook unavailable: {}",
		String::from_utf8_lossy(&output.stderr).trim()
	);
	Ok(serde_json::from_slice(&output.stdout)?)
}

/// The one change subscription of a window's session list: the Sessions page,
/// Canopy's queue or its session view.
#[cfg(unix)]
#[derive(Default)]
pub struct RookWatch(std::sync::Mutex<WatchSlot>);

#[cfg(unix)]
#[derive(Default)]
struct WatchSlot {
	view: u32,
	task: Option<tauri::async_runtime::JoinHandle<()>>,
}

#[cfg(unix)]
impl WatchSlot {
	fn stop(&mut self) {
		if let Some(task) = self.task.take() {
			task.abort();
		}
	}
}

// The popup keeps its scratch workspace beside the real ones.
#[cfg(unix)]
fn popup_dir() -> Result<camino::Utf8PathBuf, MoonError> {
	let mut dir = crate::resolve_workspaces_dir().map_err(MoonError::internal)?;
	dir.set_file_name("rook-popup");
	Ok(dir)
}

/// Canopy's chat, shown beside the session list.
#[cfg(unix)]
#[tauri::command]
pub async fn canopy_chat(
	window: tauri::WebviewWindow,
	request: rook_assistant::chat::ChatRequest,
) -> Result<rook_assistant::chat::Chat, MoonError> {
	require_owners_window(&window)?;
	rook_assistant::chat::chat(&popup_dir()?, request)
		.await
		.map_err(|err| MoonError::internal(format!("{err:#}")))
}

/// What Super+R runs: starts the popup, or shows and hides a running one.
#[cfg(unix)]
#[tauri::command]
pub fn canopy_open(window: tauri::WebviewWindow) -> Result<(), MoonError> {
	require_owners_window(&window)?;
	let exe = std::env::current_exe().map_err(|err| MoonError::internal(err.to_string()))?;
	let mut child = std::process::Command::new(exe)
		.arg("--assistant")
		.spawn()
		.map_err(|err| MoonError::internal(err.to_string()))?;
	// Reap it, whenever it ends.
	std::thread::spawn(move || child.wait());
	Ok(())
}

/// Subscribes a session list to change notices (ADR 0179), replacing any earlier
/// subscription. Returns the number that ends it. With `local_only` no other
/// machine is reached over SSH (ADR 0207).
#[cfg(unix)]
#[tauri::command]
pub async fn rook_watch(
	window: tauri::WebviewWindow,
	app: tauri::AppHandle,
	state: State<'_, AppState>,
	watch: State<'_, RookWatch>,
	local_only: bool,
) -> Result<u32, MoonError> {
	require_owners_window(&window)?;
	let dir = crate::resolve_workspaces_dir().map_err(MoonError::internal)?;
	// The page lists this PC only, and follows the popup's chat instead.
	let popup = rook_assistant_requested();
	let chat_dir = (!popup).then(popup_dir).transpose()?;
	let config_dir = state.config_dir.clone();
	let hosts = moon_core::app_state::load(&config_dir)
		.await?
		.workspaces
		.into_iter()
		.filter_map(|meta| meta.remote)
		.filter(|_| popup && !local_only)
		.map(|target| (target.host.clone(), target))
		.collect::<std::collections::BTreeMap<_, _>>();
	let mut slot = watch.0.lock().map_err(|_| MoonError::internal("Watch lock poisoned"))?;
	slot.stop();
	slot.view += 1;
	slot.task = Some(tauri::async_runtime::spawn(forward_changes(
		app,
		dir,
		chat_dir,
		config_dir,
		hosts.into_values().collect(),
	)));
	Ok(slot.view)
}

/// Ends the subscription of a closed view. A newer one is left alone.
#[cfg(unix)]
#[tauri::command]
pub fn rook_unwatch(watch: State<'_, RookWatch>, view: u32) -> Result<(), MoonError> {
	let mut slot = watch.0.lock().map_err(|_| MoonError::internal("Watch lock poisoned"))?;
	if slot.view == view {
		slot.stop();
	}
	Ok(())
}

// Aborting this task drops the followers, their sockets and their SSH processes.
#[cfg(unix)]
async fn forward_changes(
	app: tauri::AppHandle,
	dir: camino::Utf8PathBuf,
	chat_dir: Option<camino::Utf8PathBuf>,
	config_dir: camino::Utf8PathBuf,
	remotes: Vec<moon_protocol::workspace::RemoteTarget>,
) {
	use rook_assistant::changes;
	use tauri::Emitter;
	let (changed, mut notices) = tokio::sync::mpsc::channel(64);
	let mut jobs = tokio::task::JoinSet::new();
	let catalog = move || {
		let config_dir = config_dir.clone();
		async move { Ok::<_, anyhow::Error>(moon_core::app_state::load(&config_dir).await?.workspaces) }
	};
	jobs.spawn(changes::watch_local(dir, catalog, changed.clone()));
	if let Some(chat_dir) = chat_dir {
		let host = Some(CHAT.to_owned());
		jobs.spawn(changes::follow_one(chat_dir, "rook-assistant", host, changed.clone()));
	}
	for target in remotes {
		let Ok(ssh) = crate::remote_workspace::Ssh::for_target(&target) else {
			continue;
		};
		let host = Some(target.host);
		let connect = move || remote_notices(ssh.clone());
		jobs.spawn(changes::follow(connect, REMOTE_RETRY, host, changed.clone()));
	}
	while let Some(hosts) = changes::next_changes(&mut notices).await {
		for host in hosts {
			let told = match host.as_deref() {
				Some(CHAT) => app.emit("canopy-chat-changed", ()),
				_ => app.emit("rook-sessions-changed", host),
			};
			if let Err(err) = told {
				tracing::warn!(%err, "Could not tell Canopy about a change");
			}
		}
	}
}

// Stands for the popup's chat among the hosts that changed. No SSH host is named so.
#[cfg(unix)]
const CHAT: &str = "canopy chat";

#[cfg(unix)]
const REMOTE_RETRY: Duration = Duration::from_secs(30);

// The child is returned with its output: dropping it ends the SSH session.
#[cfg(unix)]
async fn remote_notices(
	ssh: crate::remote_workspace::Ssh,
) -> anyhow::Result<(tokio::process::ChildStdout, tokio::process::Child)> {
	use std::process::Stdio;
	let mut child = ssh
		.command()
		.arg("sh -lc 'exec moon-remote assistant --watch'")
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::null())
		.spawn()?;
	let output = child
		.stdout
		.take()
		.ok_or_else(|| anyhow::anyhow!("Missing SSH output"))?;
	Ok((output, child))
}

/// The popup outlives the IDE settings window. Re-read the global route before
/// the next turn, without saving any popup state back into the IDE.
#[tauri::command]
pub async fn rook_popup_model(
	state: State<'_, AppState>,
) -> Result<moon_protocol::coder_models::CoderModelSettings, MoonError> {
	if !rook_assistant_requested() {
		return Err(MoonError::invalid("Only the popup follows the IDE default"));
	}
	let core = state
		.local_core()
		.ok_or_else(|| MoonError::internal("Missing local popup"))?;
	let saved = moon_core::app_state::load(&state.config_dir).await?;
	let next = moon_app::boot::coder_models(&saved, None);
	let current = core.coder.current_models().await;
	if next.standard != current.standard || next.cheap != current.cheap || next.bill_to != current.bill_to {
		core.coder.set_user_picks(next.standard, next.cheap, next.bill_to).await;
	}
	if next.active_provider != current.active_provider {
		core.coder.set_providers(next.providers, next.active_provider).await;
	}
	// The normal settings reader also refreshes accounts and their per-provider models.
	moon_app::coder::coder_get_model_settings(core).await
}

/// Lets Canopy's own chat reach the workspaces on this PC through the same
/// restricted actions as its session list (ADR 0170).
#[cfg(unix)]
pub struct LocalOverseer {
	pub config_dir: camino::Utf8PathBuf,
	pub workspaces_dir: camino::Utf8PathBuf,
}

#[cfg(unix)]
#[async_trait::async_trait]
impl moon_coder::overseer::Overseer for LocalOverseer {
	async fn act(&self, action: RookAction) -> Result<Vec<RookWorkspace>, String> {
		let catalog = moon_core::app_state::load(&self.config_dir)
			.await
			.map_err(|err| err.to_string())?
			.workspaces;
		rook_assistant::dispatch(&self.workspaces_dir, catalog, action)
			.await
			.map_err(|err| err.to_string())
	}
}
