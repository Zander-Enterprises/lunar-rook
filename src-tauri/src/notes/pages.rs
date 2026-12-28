//! Web view notes: a real web view for each, laid over the place the notes
//! keep for it (ADR 0138). `pages.js` says where that is.
//!
//! They hold other people's sites, so they get cookies of their own and
//! no way to the notes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use gtk::prelude::*;
use serde::Deserialize;
use webkit2gtk::{
	NavigationPolicyDecision, NavigationPolicyDecisionExt, PolicyDecisionExt, PolicyDecisionType, URIRequestExt,
	UserContentInjectedFrames, UserContentManager, UserContentManagerExt, UserScript, UserScriptInjectionTime,
	WebContext, WebView, WebViewExt,
};

use super::view;

const CHANNEL: &str = "webPages";
/// More than anyone has open side by side; a runaway script stops here.
const MAX_PAGES: usize = 20;

/// Where the notes want a page, in px from their own corner.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Place {
	id: u32,
	url: String,
	shown: bool,
	x: i32,
	y: i32,
	width: i32,
	height: i32,
}

struct Page {
	view: WebView,
	place: Place,
}

thread_local! {
	static PAGES: RefCell<HashMap<u32, Page>> = RefCell::new(HashMap::new());
	/// Shared by all pages, so a sign-in on a site counts in each.
	static CONTEXT: RefCell<Option<WebContext>> = const { RefCell::new(None) };
}

/// Listens for the pages `notes` wants shown.
pub fn connect(notes: &WebView, content: &UserContentManager, storage: &Path) {
	content.add_script(&UserScript::new(
		include_str!("pages.js"),
		UserContentInjectedFrames::TopFrame,
		UserScriptInjectionTime::End,
		// Everywhere: this view opens nothing but the notes, and WebKit's
		// patterns can't name a port.
		&[],
		&[],
	));
	let storage = storage.to_owned();
	let weak = notes.downgrade();
	content.connect_script_message_received(Some(CHANNEL), move |_, message| {
		let (Some(notes), Some(value)) = (weak.upgrade(), message.js_value()) else {
			return;
		};
		match parse(&value.to_string()) {
			Ok(places) => update(&notes, places, &storage),
			Err(err) => tracing::warn!(%err, "notes: unreadable web page positions"),
		}
	});
	content.register_script_message_handler(CHANNEL);
}

/// Where `child` goes, when it is one of the pages. `top` is where the
/// notes start.
pub fn place(child: &gtk::Widget, top: i32) -> Option<gtk::gdk::Rectangle> {
	PAGES.with_borrow(|pages| {
		let page = pages
			.values()
			.find(|page| page.view.upcast_ref::<gtk::Widget>() == child)?;
		let place = &page.place;
		Some(gtk::gdk::Rectangle::new(
			place.x,
			top + place.y,
			place.width.max(1),
			place.height.max(1),
		))
	})
}

pub fn hide_all() {
	for view in views(|_| true) {
		view.hide();
	}
}

pub fn show_all() {
	for view in views(|page| page.place.shown) {
		view.show();
	}
}

/// Taken out first: GTK may ask for a place while showing one.
fn views(wanted: impl Fn(&Page) -> bool) -> Vec<WebView> {
	PAGES.with_borrow(|pages| {
		pages
			.values()
			.filter(|page| wanted(page))
			.map(|page| page.view.clone())
			.collect()
	})
}

/// Only web addresses: the notes are the user's, but what is pasted into
/// them may not be.
fn parse(message: &str) -> Result<Vec<Place>, serde_json::Error> {
	let mut places: Vec<Place> = serde_json::from_str(message)?;
	places.retain(|place| place.url.starts_with("https://") || place.url.starts_with("http://"));
	places.truncate(MAX_PAGES);
	Ok(places)
}

fn update(notes: &WebView, places: Vec<Place>, storage: &Path) {
	for view in take_gone(&places) {
		// SAFETY: it is out of the map, and nothing else keeps one.
		unsafe { view.destroy() };
	}
	for place in places {
		show_at(notes, place, storage);
	}
}

/// Removes the pages the notes no longer have. The ids start over when
/// the notes reload, so the address has to match too.
fn take_gone(places: &[Place]) -> Vec<WebView> {
	PAGES.with_borrow_mut(|pages| {
		let gone: Vec<u32> = pages
			.iter()
			.filter(|(id, page)| !places.iter().any(|p| p.id == **id && p.url == page.place.url))
			.map(|(id, _)| *id)
			.collect();
		gone
			.iter()
			.filter_map(|id| pages.remove(id))
			.map(|page| page.view)
			.collect()
	})
}

fn show_at(notes: &WebView, place: Place, storage: &Path) {
	let shown = place.shown && notes.is_visible();
	let known = PAGES.with_borrow_mut(|pages| {
		let page = pages.get_mut(&place.id)?;
		page.place = place.clone();
		Some(page.view.clone())
	});
	if let Some(view) = known {
		view.set_visible(shown);
		view.queue_resize();
		return;
	}
	// Loaded once it is first seen, not for a note in a hidden tab.
	if !shown {
		return;
	}
	let Some(overlay) = notes.parent().and_then(|parent| parent.downcast::<gtk::Overlay>().ok()) else {
		return;
	};
	let view = build(notes, place.id, storage);
	let (id, url) = (place.id, place.url.clone());
	PAGES.with_borrow_mut(|pages| {
		pages.insert(
			id,
			Page {
				view: view.clone(),
				place,
			},
		)
	});
	overlay.add_overlay(&view);
	view.load_uri(&url);
	view.show();
}

fn build(notes: &WebView, id: u32, storage: &Path) -> WebView {
	let context = CONTEXT.with_borrow_mut(|shared| shared.get_or_insert_with(|| view::context(storage)).clone());
	let page = WebView::with_context(&context);
	page.connect_decide_policy(|_, decision, kind| {
		if kind != PolicyDecisionType::NewWindowAction {
			return false;
		}
		let uri = decision
			.downcast_ref::<NavigationPolicyDecision>()
			.and_then(|decision| decision.navigation_action())
			.filter(|action| action.is_user_gesture())
			.and_then(|action| action.request())
			.and_then(|request| request.uri());
		if let Some(uri) = uri {
			view::open_outside(&uri);
		}
		decision.ignore();
		true
	});
	let weak = notes.downgrade();
	page.connect_focus_in_event(move |_, _| {
		if let Some(notes) = weak.upgrade() {
			let script = format!("document.dispatchEvent(new CustomEvent('lunar-page-focus', {{ detail: {id} }}))");
			notes.evaluate_javascript(&script, None, None, gio::Cancellable::NONE, |_| {});
		}
		gtk::glib::Propagation::Proceed
	});
	page
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_web_addresses_get_a_page() {
		let entry = |url: &str| format!(r#"{{"id":1,"url":"{url}","shown":true,"x":0,"y":0,"width":9,"height":9}}"#);
		let message = format!(
			"[{},{},{}]",
			entry("https://a.example/"),
			entry("file:///etc/passwd"),
			entry("javascript:alert(1)")
		);
		let urls: Vec<String> = parse(&message).unwrap().into_iter().map(|p| p.url).collect();
		assert_eq!(urls, ["https://a.example/"]);
		assert!(parse("nonsense").is_err());
	}
}
