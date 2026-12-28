//! Which file writes need the owner's yes. The owner's rule: a write inside
//! the project folder goes ahead, a write anywhere else on the PC asks first,
//! and what the other rules refuse is refused in both.
//! See specs/decisions/0143-writes-ask-outside-the-project.md.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::{Action, Approval, Call, Field, Mode, Pass, Policy, Refusal, Session, Tool, Verdict};

/// The one tool the rules are asked about: a write of the file at `path`.
const WRITE: Tool = Tool {
	name: "write",
	action: Action::Write,
	fields: &[("path", Field::Path)],
};

/// What the gate says about a write inside the project folder.
#[derive(Debug)]
pub enum ProjectWrite {
	/// It may be written now.
	Write(Pass),
	/// The owner must say yes first.
	Ask(Box<AskedWrite>),
}

/// Why a write asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhyAsked {
	/// It is outside every project folder.
	OutsideProject,
	/// Agents take their instructions or settings from the file. This comes
	/// first: it is the more telling reason when both hold.
	AgentFile,
}

/// A write that waits for the owner's yes. Only `yes` turns it into a pass,
/// so a caller can't write without having asked.
#[derive(Debug)]
pub struct AskedWrite {
	path: PathBuf,
	why: WhyAsked,
	approval: Approval,
}

impl AskedWrite {
	/// The file as the owner must see it: its whole path.
	pub fn path(&self) -> &Path {
		&self.path
	}

	pub fn why(&self) -> WhyAsked {
		self.why
	}

	/// The owner said yes to writing exactly this file. It is judged again,
	/// since the path may have been swapped while the question was open.
	pub fn yes(self, policy: &Policy) -> Result<Pass, Refusal> {
		policy.judge_again(&self.approval)?;
		Ok(Pass(()))
	}
}

impl Policy {
	/// Judges a write of `below`, a path inside the project folder `folder`.
	/// It gets its pass without a question unless a rule refuses it, or it
	/// is a file agents take their instructions or settings from and this
	/// policy asks about those.
	pub fn judge_write_in_project(&self, folder: &Path, below: &str) -> Result<ProjectWrite, Refusal> {
		let approval = self.judge_write(folder, below)?;
		if !approval.agent_file() {
			return Ok(ProjectWrite::Write(Pass(())));
		}
		Ok(ProjectWrite::Ask(Box::new(AskedWrite {
			path: approval.folder().join(below),
			why: WhyAsked::AgentFile,
			approval,
		})))
	}

	/// Judges a write of `path`, an absolute path outside every project
	/// folder, on the PC itself. It is refused, or it waits for a yes.
	pub fn judge_write_outside(&self, path: &Path) -> Result<AskedWrite, Refusal> {
		if !path.is_absolute() {
			return Err(Refusal::new(format!("{path:?} is not an absolute path")));
		}
		// The rules judge a path from a folder that is there. A file to be
		// made in a new folder is judged from the nearest one above it.
		let folder = nearest_folder(path)?;
		let below = path
			.strip_prefix(&folder)
			.ok()
			.and_then(Path::to_str)
			.ok_or_else(|| unclear(path))?;
		let approval = self.judge_write(&folder, below)?;
		let why = match approval.agent_file() {
			true => WhyAsked::AgentFile,
			false => WhyAsked::OutsideProject,
		};
		Ok(AskedWrite {
			path: path.to_path_buf(),
			why,
			approval,
		})
	}

	/// What the rules say to a write of `below` in `folder`: the open card, or
	/// the refusal no yes changes.
	fn judge_write(&self, folder: &Path, below: &str) -> Result<Approval, Refusal> {
		let session = Session {
			folder: self.session_folder(folder)?,
			mode: Mode::AskAlways,
		};
		let call = Call::read(&[WRITE], WRITE.name, json!({ "path": below }))?;
		match self.judge(&session, call) {
			Verdict::Ask(approval) => Ok(*approval),
			Verdict::Refuse(refusal) => Err(refusal),
		}
	}
}

/// The nearest folder above `path` that is there, by its name alone: a link
/// is not followed here, the rules do that.
fn nearest_folder(path: &Path) -> Result<PathBuf, Refusal> {
	let mut above = path.parent();
	while let Some(folder) = above {
		if folder.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
			return Ok(folder.to_path_buf());
		}
		above = folder.parent();
	}
	Err(unclear(path))
}

fn unclear(path: &Path) -> Refusal {
	Refusal::new(format!("Rook can't tell where {path:?} would be written"))
}

/// The answer to a yes that goes through `approve`, which allows no change.
pub(super) fn no_change() -> Refusal {
	Refusal::new("Rook can't make a change yet, so nothing was changed".into())
}

/// The pass for a write inside the workspace container. The container is the
/// sandbox, so a write there goes ahead as a command there does.
pub fn write_in_container() -> Pass {
	Pass(())
}
