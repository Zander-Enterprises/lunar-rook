use crate::state::AppState;
#[cfg(unix)]
use moon_protocol::assistant::{CanopyCard, CanopyRequest, RookAction, RookWorkspace};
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

#[cfg(unix)]
#[tauri::command]
pub async fn canopy_permissions(
	state: State<'_, AppState>,
	request: CanopyRequest,
) -> Result<Vec<CanopyCard>, MoonError> {
	if !rook_assistant_requested() {
		return Err(MoonError::invalid("Only Canopy can answer local requests"));
	}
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
	state: State<'_, AppState>,
	host: Option<String>,
	action: RookAction,
) -> Result<Vec<RookWorkspace>, MoonError> {
	if !rook_assistant_requested() {
		return Err(MoonError::invalid("Session controls require the assistant popup"));
	}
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
