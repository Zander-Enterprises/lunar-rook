//! The web view the notes are shown in, on the window's own thread.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use gtk::prelude::*;
use webkit2gtk::{
	CookieManagerExt, CookiePersistentStorage, DownloadExt, NavigationPolicyDecision, NavigationPolicyDecisionExt,
	NavigationType, PolicyDecisionExt, PolicyDecisionType, SettingsExt, URIRequestExt, UserContentManager, WebContext,
	WebContextExt, WebView, WebViewExt, WebsiteDataManager,
};

use super::{clipboard, pages};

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
		pages::show_all();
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
		pages::hide_all();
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
	overlay.connect_get_child_position(|overlay, child| {
		let (top, bottom) = SHOWN.with_borrow(|shown| shown.as_ref().map(|shown| shown.insets))?;
		if let Some(place) = pages::place(child, top) {
			return Some(place);
		}
		let height = (overlay.allocated_height() - top - bottom).max(1);
		Some(gtk::gdk::Rectangle::new(0, top, overlay.allocated_width(), height))
	});
	overlay.show();
	Some(overlay)
}

fn build(origin: &str, storage: &Path) -> WebView {
	let content = UserContentManager::new();
	let view = WebView::builder()
		.web_context(&context(storage))
		.user_content_manager(&content)
		.build();
	// What shows until the notes have painted; the default is white.
	view.set_background_color(&gtk::gdk::RGBA::BLACK);
	pages::connect(&view, &content, &storage.join("pages"));
	clipboard::connect(&content);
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
		let is_new_window = kind == PolicyDecisionType::NewWindowAction;
		if belongs_to(&uri, &origin) {
			if !is_new_window {
				return false;
			}
			// "Open in a new window": there is one view, so in it.
			view.load_uri(&uri);
		} else {
			// A page embedded in a note navigates too, also right after a
			// click. Only links and new windows belong in the browser.
			let is_link = is_new_window || action.navigation_type() == NavigationType::LinkClicked;
			if !is_link || !action.is_user_gesture() {
				return false;
			}
			open_outside(&uri);
		}
		decision.ignore();
		true
	});
	view
}

/// Cookies and other site data go under `storage`, downloads to the
/// downloads folder.
pub fn context(storage: &Path) -> WebContext {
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
	context
}

pub fn open_outside(uri: &str) {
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
