//! Copies for the notes, from any of their frames. `clipboard.js` says what.

use webkit2gtk::{
	UserContentInjectedFrames, UserContentManager, UserContentManagerExt, UserScript, UserScriptInjectionTime,
};

const CHANNEL: &str = "notesClipboard";

pub fn connect(content: &UserContentManager) {
	content.add_script(&UserScript::new(
		include_str!("clipboard.js"),
		UserContentInjectedFrames::AllFrames,
		UserScriptInjectionTime::Start,
		&[],
		&[],
	));
	content.connect_script_message_received(Some(CHANNEL), |_, message| {
		let Some(text) = message.js_value().map(|value| value.to_string()) else {
			return;
		};
		gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(&text);
	});
	content.register_script_message_handler(CHANNEL);
}
