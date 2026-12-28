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
	let beside = std::env::current_exe()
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

mod view {
	use std::cell::RefCell;
	use std::path::{Path, PathBuf};

	use gtk::prelude::*;
	use webkit2gtk::{
		CookieManagerExt, CookiePersistentStorage, DownloadExt, NavigationPolicyDecision, NavigationPolicyDecisionExt,
		PolicyDecisionExt, PolicyDecisionType, SettingsExt, URIRequestExt, WebContext, WebContextExt, WebView, WebViewExt,
		WebsiteDataManager,
	};

	/// The notes' view and where it goes. GTK objects stay on their thread.
	struct Shown {
		view: WebView,
		/// Space left free above and below, in px.
		insets: (i32, i32),
	}

	thread_local! {
		static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
	}

	pub fn show(main: &WebView, origin: &str, entry: &str, storage: &Path, top: i32, bottom: i32) {
		let existing = SHOWN.with_borrow_mut(|shown| {
			shown.as_mut().map(|shown| {
				shown.insets = (top, bottom);
				shown.view.clone()
			})
		});
		if let Some(view) = existing {
			view.queue_resize();
			view.show();
			view.grab_focus();
			return;
		}
		let Some(overlay) = overlay_on(main) else {
			tracing::error!("notes: the window has an unexpected layout");
			return;
		};
		let view = build(origin, storage);
		SHOWN.set(Some(Shown {
			view: view.clone(),
			insets: (top, bottom),
		}));
		overlay.add_overlay(&view);
		view.load_uri(entry);
		view.show();
		view.grab_focus();
	}

	pub fn hide(main: &WebView) {
		let view = SHOWN.with_borrow(|shown| shown.as_ref().map(|shown| shown.view.clone()));
		if let Some(view) = view {
			view.hide();
			main.grab_focus();
		}
	}

	/// Puts a layer around the main view that others can lie on. It takes the
	/// place of the box Tauri made, not a place inside it: for a window
	/// without a title bar, Tauri takes the main view's grandparent for the
	/// window, and aborts when it isn't.
	fn overlay_on(main: &WebView) -> Option<gtk::Overlay> {
		let parent = main.parent()?.downcast::<gtk::Box>().ok()?;
		let window = parent.parent()?.downcast::<gtk::Window>().ok()?;
		let overlay = gtk::Overlay::new();
		parent.remove(main);
		window.remove(&parent);
		overlay.add(main);
		window.add(&overlay);
		overlay.connect_get_child_position(|overlay, _| {
			let (top, bottom) = SHOWN.with_borrow(|shown| shown.as_ref().map(|shown| shown.insets))?;
			let height = (overlay.allocated_height() - top - bottom).max(1);
			Some(gtk::gdk::Rectangle::new(0, top, overlay.allocated_width(), height))
		});
		overlay.show();
		Some(overlay)
	}

	fn build(origin: &str, storage: &Path) -> WebView {
		let folder = |name: &str| storage.join(name).to_string_lossy().into_owned();
		let manager = WebsiteDataManager::builder()
			.base_data_directory(folder("data"))
			.base_cache_directory(folder("cache"))
			.build();
		let context = WebContext::with_website_data_manager(&manager);
		if let Some(cookies) = context.cookie_manager() {
			let _ = std::fs::create_dir_all(storage);
			cookies.set_persistent_storage(&folder("cookies"), CookiePersistentStorage::Sqlite);
		}
		context.connect_download_started(|_, download| {
			download.connect_decide_destination(|download, name| {
				let Some(target) = download_target(name) else {
					return false;
				};
				let Ok(uri) = gio::glib::filename_to_uri(&target, None) else {
					return false;
				};
				download.set_destination(&uri);
				true
			});
		});
		let view = WebView::with_context(&context);
		if let Some(settings) = WebViewExt::settings(&view) {
			// Its copy buttons.
			settings.set_javascript_can_access_clipboard(true);
		}
		let origin = origin.to_owned();
		view.connect_decide_policy(move |view, decision, kind| {
			let Some(decision) = decision.downcast_ref::<NavigationPolicyDecision>() else {
				return false;
			};
			let Some(action) = decision.navigation_action() else {
				return false;
			};
			let Some(uri) = action.request().and_then(|request| request.uri()) else {
				return false;
			};
			let in_notes = belongs_to(&uri, &origin);
			if in_notes {
				if kind != PolicyDecisionType::NewWindowAction {
					return false;
				}
				// "Open in a new window": there is one view, so in it.
				view.load_uri(&uri);
			} else {
				// Embedded pages inside a note navigate too; only what a
				// click opens belongs in the browser.
				if !action.is_user_gesture() {
					return false;
				}
				open_outside(&uri);
			}
			decision.ignore();
			true
		});
		view
	}

	fn open_outside(uri: &str) {
		if !["https://", "http://", "mailto:"]
			.iter()
			.any(|scheme| uri.starts_with(scheme))
		{
			return;
		}
		if let Err(err) = tauri_plugin_opener::open_url(uri, None::<&str>) {
			tracing::warn!(%err, "notes: could not open a link");
		}
	}

	fn belongs_to(uri: &str, origin: &str) -> bool {
		uri
			.strip_prefix(origin)
			.is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']))
			|| uri.starts_with("about:")
			|| uri.starts_with("blob:")
	}

	/// A free name in the downloads folder. The suggested one comes from a
	/// page, so only its last part counts.
	fn download_target(name: &str) -> Option<PathBuf> {
		let folder = dirs::download_dir()?;
		let name = Path::new(name).file_name()?;
		let first = folder.join(name);
		if !first.exists() {
			return Some(first);
		}
		let stem = Path::new(name).file_stem()?.to_string_lossy();
		let extension = Path::new(name)
			.extension()
			.map(|ext| format!(".{}", ext.to_string_lossy()))
			.unwrap_or_default();
		(1..1000)
			.map(|n| folder.join(format!("{stem} ({n}){extension}")))
			.find(|path| !path.exists())
	}
}
