//! The instructions every chat starts from (ADR 0162). They come with the app,
//! and the user can change them.

use std::io;
use std::path::PathBuf;

use moon_protocol::coder_instructions::BaseInstructions;

const SHIPPED: &str = include_str!("base_instructions.md");

/// The shipped rule on asking the code graph first, for agents that don't get
/// the whole text.
pub(crate) fn graph_rule() -> &'static str {
	let mut lines = SHIPPED.lines();
	lines
		.find(|line| line.contains("call `code_graph` first"))
		.unwrap_or_default()
}

/// The user's own text is in a file. Without one, the app's counts, so that
/// it is the newest after an update.
#[derive(Clone, Debug)]
pub struct Instructions {
	file: PathBuf,
}

impl Instructions {
	pub fn new(file: PathBuf) -> Instructions {
		Instructions { file }
	}

	pub fn read(&self) -> BaseInstructions {
		match std::fs::read_to_string(&self.file) {
			Ok(text) => BaseInstructions {
				text,
				is_shipped: false,
			},
			Err(err) => {
				if err.kind() != io::ErrorKind::NotFound {
					tracing::warn!(error = %err, "the user's base instructions can't be read; using the app's");
				}
				BaseInstructions {
					text: SHIPPED.trim().to_owned(),
					is_shipped: true,
				}
			}
		}
	}

	/// Keeps the user's text, which may be empty, or with none goes back to the
	/// app's.
	pub fn set(&self, text: Option<&str>) -> io::Result<BaseInstructions> {
		match text.map(str::trim).filter(|text| *text != SHIPPED.trim()) {
			Some(text) => {
				if let Some(folder) = self.file.parent() {
					std::fs::create_dir_all(folder)?;
				}
				// Replaced whole, so that no chat reads half of it.
				let new = self.file.with_extension("new");
				std::fs::write(&new, text)?;
				std::fs::rename(new, &self.file)?;
			}
			None => match std::fs::remove_file(&self.file) {
				Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
				_ => {}
			},
		}
		Ok(self.read())
	}

	/// What a chat is told, before the project's own rules. Nothing where those
	/// carry the same text already.
	pub fn prompt_section(&self, project_rules: Option<&str>) -> String {
		let base = self.read();
		let title = SHIPPED.lines().next().unwrap_or_default();
		let is_there = project_rules.is_some_and(|rules| rules.lines().any(|line| line == title));
		if base.text.trim().is_empty() || base.is_shipped && is_there {
			return String::new();
		}
		format!(
			"\n## Base instructions\n\nHow the user wants work done in every project. The rules of a project and what the user says come before them when they disagree.\n\n{}\n",
			match crate::graph::is_hidden() {
				true => crate::graph::without_mentions(base.text.trim()),
				false => base.text.trim().to_owned(),
			}
		)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_apps_text_counts_until_the_user_writes_their_own() {
		let place = tempfile::tempdir().unwrap();
		let base = Instructions::new(place.path().join("app/instructions.md"));
		assert!(base.read().is_shipped);
		assert!(base.prompt_section(None).contains("# The Agent Bible"));

		let own = base.set(Some(" Be brief.\n")).unwrap();
		assert_eq!((own.text.as_str(), own.is_shipped), ("Be brief.", false));
		assert!(base.prompt_section(None).ends_with("disagree.\n\nBe brief.\n"));
		// None at all is a choice too.
		assert!(!base.set(Some("")).unwrap().is_shipped);
		assert_eq!(base.prompt_section(None), "");

		assert!(base.set(None).unwrap().is_shipped);
		assert!(base.set(None).unwrap().is_shipped);
		// The app's own text, saved unchanged, still follows the app.
		assert!(base.set(Some(SHIPPED)).unwrap().is_shipped);
	}

	#[test]
	fn a_project_that_carries_the_same_text_gets_it_once() {
		let place = tempfile::tempdir().unwrap();
		let base = Instructions::new(place.path().join("instructions.md"));
		let rules = format!("{SHIPPED}\n# This project\n");
		assert_eq!(base.prompt_section(Some(&rules)), "");
		assert_ne!(base.prompt_section(Some("See The Agent Bible.\n")), "");
		base.set(Some("Be brief.")).unwrap();
		assert_ne!(base.prompt_section(Some(&rules)), "");
	}

	/// Claude Code and OpenCode chats are told what `prompt_section` returns.
	#[test]
	fn the_shipped_text_sends_agents_to_the_code_graph_before_files() {
		let place = tempfile::tempdir().unwrap();
		let base = Instructions::new(place.path().join("instructions.md"));
		let told = base.prompt_section(None);
		assert!(told.contains("call `code_graph` first, then read only the lines it points to"));
		assert!(told.contains(graph_rule()) && graph_rule().ends_with("unavailable."));
		assert!(told.contains("Fall back to grep when it reports that the index is unavailable"));
	}

	#[test]
	fn the_shipped_text_names_nobody() {
		let text = SHIPPED.to_lowercase();
		for word in ["zan ", "zan'", "forgejo", "qwen", "server pc"] {
			assert!(!text.contains(word), "{word}");
		}
	}
}
