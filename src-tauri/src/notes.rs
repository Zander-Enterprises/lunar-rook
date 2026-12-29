//! The Notes screen's view (ADR 0138): a web view of its own, laid over the
//! window's main one between the nav bar and the status bar.
//!
//! Not an iframe or a browser tab: those drop Trilium's cookies, and the
//! coder can read and drive browser tabs. This view shares nothing with the
//! main page, which can only show and hide it.

use std::path::PathBuf;
use std::sync::Arc;

use moon_notes::{Engine, Gate};
use moon_protocol::MoonError;
use tauri::{Manager, WebviewWindow};
use tokio::sync::OnceCell;

mod clipboard;
mod pages;
mod view;

/// Folder next to the program, or among its resources, with the server.
const APP_DIR: &str = "notes";

#[derive(Default)]
pub struct Notes {
	/// Opened by the first visit; nothing runs before that.
	gate: OnceCell<Gate>,
}

/// Show the notes, `top` and `bottom` px in from the window's edges.
#[tauri::command]
pub async fn notes_show(window: WebviewWindow, top: i32, bottom: i32) -> Result<(), MoonError> {
	let notes = window.state::<Notes>();
	let gate = notes.gate.get_or_try_init(|| open_gate(&window)).await?;
	let (origin, entry) = (gate.origin(), gate.entry_url());
	let storage = data_dir()?.join("view");
	window
		.with_webview(move |main| view::show(&main.inner(), &origin, &entry, &storage, top, bottom))
		.map_err(|err| MoonError::internal(format!("window unavailable: {err}")))
}

#[tauri::command]
pub fn notes_hide(window: WebviewWindow) -> Result<(), MoonError> {
	window
		.with_webview(|main| view::hide(&main.inner()))
		.map_err(|err| MoonError::internal(format!("window unavailable: {err}")))
}

async fn open_gate(window: &WebviewWindow) -> Result<Gate, MoonError> {
	let app = find_app(window)
		.ok_or_else(|| MoonError::internal("Notes are not part of this build. Run `bun run stage:notes` and restart."))?;
	let runtime = dirs::runtime_dir()
		.unwrap_or_else(std::env::temp_dir)
		.join("lunar-rook");
	let engine = Arc::new(Engine::new(app, data_dir()?, &runtime));
	// Started here rather than by the first page load, so a failure
	// reaches the screen as words.
	engine
		.connect()
		.await
		.map_err(|err| MoonError::internal(format!("Notes could not start: {err}")))?;
	Gate::open(engine)
		.await
		.map_err(|err| MoonError::internal(format!("Notes could not be shown: {err}")))
}

fn find_app(window: &WebviewWindow) -> Option<PathBuf> {
	let beside = crate::own_exe::own_exe()
		.ok()
		.and_then(|exe| exe.parent().map(|dir| dir.join(APP_DIR)));
	let resource = window.path().resource_dir().ok().map(|dir| dir.join(APP_DIR));
	[beside, resource]
		.into_iter()
		.flatten()
		.find(|dir| dir.join("main.mjs").is_file())
}

fn data_dir() -> Result<PathBuf, MoonError> {
	dirs::data_local_dir()
		.map(|dir| dir.join("lunar-rook").join("notes"))
		.ok_or_else(|| MoonError::internal("no folder for the notes' data"))
}
