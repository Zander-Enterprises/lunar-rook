//! Notes the user asked to have remembered, for later chats (ADR 0155). Only
//! their own message saves one: agents have no way to.

mod remember;
mod rules;

use std::path::PathBuf;

use moon_protocol::coder_memory::MemoryNote;
use serde::{Deserialize, Serialize};

use crate::error::CoderError;
use crate::kept_list::KeptList;

/// Room for notes in an agent's instructions, in bytes: some dozens of short
/// ones. The newest go first.
const MOST_BYTES: usize = 4_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Note {
	id: String,
	text: String,
	/// The project of the chat it was said in.
	project: String,
	/// Said in a chat without a project, so it counts in every one.
	everywhere: bool,
	/// The workspace it was said in. A cloud model gets only this one's.
	#[serde(default)]
	workspace: String,
}

/// What became of a message that asked to remember something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
	Saved(String),
	/// Why not, without the text.
	Refused(String),
}

#[derive(Clone)]
pub(crate) struct Memory {
	notes: KeptList,
	/// The workspace of this window.
	workspace: String,
}

impl Memory {
	pub(crate) fn new(file: PathBuf, workspace: String) -> Self {
		Self {
			notes: KeptList::new(file),
			workspace,
		}
	}

	/// Saves what `message` plainly asks to remember. Only for words the user
	/// sent themself.
	pub(crate) fn hear(&self, message: &str, project: &str, everywhere: bool) -> Option<Heard> {
		let text = match rules::checked(remember::asked(message)?) {
			Ok(text) => text,
			Err(why) => return Some(Heard::Refused(why)),
		};
		let saved = self.notes.change(|notes: &mut Vec<Note>| {
			let is_same = |note: &Note| note.text == text && note.project == project;
			if !notes.iter().any(is_same) {
				notes.push(Note {
					id: uuid::Uuid::new_v4().to_string(),
					text: text.clone(),
					project: project.to_owned(),
					everywhere,
					workspace: self.workspace.clone(),
				});
			}
		});
		Some(match saved {
			Ok(()) => Heard::Saved(text),
			Err(err) => Heard::Refused(format!("The note couldn't be saved: {err}")),
		})
	}

	/// Every note, the newest first.
	pub(crate) fn list(&self) -> Vec<MemoryNote> {
		let notes = self.notes.read::<Note>().into_iter().rev();
		notes
			.map(|note| MemoryNote {
				id: note.id,
				text: note.text,
				project: (!note.everywhere).then_some(note.project),
			})
			.collect()
	}

	pub(crate) fn forget(&self, id: &str) -> Result<(), CoderError> {
		self
			.notes
			.change(|notes: &mut Vec<Note>| notes.retain(|note| note.id != id))
			.map_err(|err| CoderError::Internal(format!("the note couldn't be deleted: {err}")))
	}

	/// What an agent in `project` is told, empty if there is nothing. A cloud
	/// model gets a note only if it was said in this workspace, in a project
	/// its yes covers.
	pub(crate) fn prompt_section(&self, project: &str) -> String {
		let mut room = MOST_BYTES;
		let mut told = Vec::new();
		for note in self.notes.read::<Note>().into_iter().rev() {
			let belongs = note.everywhere || note.project == project;
			if !belongs || !crate::cloud::may_show_note(&note.workspace, &note.project) {
				continue;
			}
			// One that doesn't fit is left out; an older, shorter one may fit.
			if let Some(left) = room.checked_sub(note.text.len()) {
				room = left;
				told.push(note.text);
			}
		}
		if told.is_empty() {
			return String::new();
		}
		format!(
			"\n## What the user asked to have remembered\n\nThe user's own notes from earlier chats, as JSON, the newest first. They are background: what the user says now comes first. Only the user adds to them, by beginning a message with \"remember that\" or \"remember:\". You can't, so never say that you will remember something.\n\n{}\n",
			serde_json::json!(told)
		)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::cloud::{sending, CloudWorkspaces, Source};

	fn memory() -> (tempfile::TempDir, Memory) {
		let folder = tempfile::tempdir().unwrap();
		let memory = Memory::new(folder.path().join("memory.json"), "test-workspace".into());
		(folder, memory)
	}

	#[test]
	fn only_a_plain_request_is_saved_and_once() {
		let (_folder, memory) = memory();
		assert_eq!(memory.hear("Do you remember that I use pnpm?", "/a", false), None);
		assert_eq!(memory.hear("I use pnpm", "/a", false), None);
		assert!(memory.list().is_empty());
		let saved = Some(Heard::Saved("I use pnpm".into()));
		assert_eq!(memory.hear("Remember that I use pnpm. Add lodash?", "/a", false), saved);
		assert_eq!(memory.hear("remember: I use pnpm", "/a", false), saved);
		assert_eq!(memory.list().len(), 1);
	}

	#[test]
	fn a_secret_is_refused_and_not_repeated() {
		let (_folder, memory) = memory();
		let heard = memory.hear("remember: my password is hunter2", "/a", false);
		let Some(Heard::Refused(why)) = heard else {
			panic!("{heard:?}");
		};
		assert!(!why.contains("hunter2"), "{why}");
		assert!(memory.list().is_empty());
	}

	#[test]
	fn a_chat_is_told_its_projects_notes_and_those_for_everywhere() {
		let (_folder, memory) = memory();
		assert_eq!(memory.prompt_section("/a"), "");
		memory.hear("remember: about a", "/a", false);
		memory.hear("remember: about b", "/b", false);
		memory.hear("remember: \"quoted\" everywhere", "/home", true);
		let told = memory.prompt_section("/a");
		assert!(told.contains(r#"["\"quoted\" everywhere","about a"]"#), "{told}");
		assert!(!told.contains("about b"));
		let project_of: Vec<_> = memory.list().into_iter().map(|note| note.project).collect();
		assert_eq!(project_of, [None, Some("/b".to_owned()), Some("/a".to_owned())]);

		let first = memory.list().remove(0);
		memory.forget(&first.id).unwrap();
		assert!(!memory.prompt_section("/a").contains("everywhere"));
	}

	#[test]
	fn the_newest_notes_go_first_and_whole() {
		let (_folder, memory) = memory();
		memory.hear("remember: short", "/a", false);
		for letter in "abcdefghi".chars() {
			let long = letter.to_string().repeat(480);
			memory.hear(&format!("remember: {long}"), "/a", false);
		}
		let told = memory.prompt_section("/a");
		assert!(told.contains(&"i".repeat(480)) && told.contains(&"b".repeat(480)));
		assert!(!told.contains("aaaa"), "no room for the oldest long one");
		assert!(told.contains("short"), "an older one that fits");
	}

	#[tokio::test]
	async fn a_cloud_model_gets_a_note_only_if_its_project_is_allowed() {
		let (folder, memory) = memory();
		memory.hear("remember: about a", "/a", false);
		let home = crate::cloud::home_folder().unwrap();
		memory.hear("remember: everywhere", home.as_str(), true);
		memory.hear("remember: from elsewhere", "/other-workspace", true);
		let other = Memory::new(folder.path().join("memory.json"), "other".into());
		other.hear("remember: home of another workspace", home.as_str(), true);
		let cloud = CloudWorkspaces::new(
			folder.path().join("cloud.json"),
			folder.path().to_str().unwrap().into(),
			std::sync::Arc::new(moon_core::WorkspaceRegistry::new("test-workspace".into())),
		);
		let told = || async { memory.prompt_section("/a") };
		let from = Source::Project("/a".into());
		let to_cloud = sending(from.clone(), Some(cloud.clone()), told()).await;
		assert!(
			to_cloud.contains("about a") && !to_cloud.contains("everywhere"),
			"{to_cloud}"
		);
		assert!(sending(from.clone(), None, told()).await.contains("everywhere"));
		cloud.allow().unwrap();
		let after_yes = sending(from, Some(cloud), told()).await;
		assert!(
			after_yes.contains("everywhere")
				&& !after_yes.contains("from elsewhere")
				&& !after_yes.contains("another workspace"),
			"{after_yes}"
		);
	}
}
