//! Which changes no card may allow (#59), besides those the deny list, Git and
//! the engines' settings already refuse. See docs/rook-engines.md.

use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::LazyLock;

use super::login::LoginFiles;
use super::secrets::{Places, Runs, ENGINE_SETTINGS};
use super::sign_ins::{needs_card_by_name, needs_card_by_name_besides_settings};
use super::Refusal;

/// The files agents take their instructions from, by name or by folder,
/// anywhere in a path and whatever the letters' case.
static INSTRUCTIONS: LazyLock<Runs> = LazyLock::new(|| Runs::new(INSTRUCTION_NAMES));

const INSTRUCTION_NAMES: [&str; 10] = [
	"AGENTS.md",
	"AGENTS.override.md",
	"CLAUDE.md",
	"CLAUDE.local.md",
	"GEMINI.md",
	"QWEN.md",
	".cursorrules",
	".windsurfrules",
	".cursor/rules",
	".github/copilot-instructions.md",
];

/// The names agents take their instructions and settings from, below a project
/// folder. For a sandbox to keep as they are: the owner is asked about those.
pub fn agent_files() -> impl Iterator<Item = &'static str> {
	INSTRUCTION_NAMES.into_iter().chain(ENGINE_SETTINGS)
}

/// Files that can start a program later, by name or by folder, anywhere in a
/// path and whatever the letters' case. The card warns of them. Never a
/// complete list.
static STARTERS: LazyLock<Runs> = LazyLock::new(|| {
	Runs::new([
		"package.json",
		"Makefile",
		"GNUmakefile",
		"justfile",
		"build.rs",
		".vscode/tasks.json",
		".envrc",
		".gitattributes",
		".github/workflows",
		".forgejo/workflows",
		".gitea/workflows",
		".gitlab-ci.yml",
		".circleci",
		".woodpecker",
		".woodpecker.yml",
		"Jenkinsfile",
		"azure-pipelines.yml",
	])
});

/// How the names of scripts end.
const SCRIPT_ENDINGS: [&str; 9] = ["bash", "fish", "lua", "pl", "ps1", "py", "rb", "sh", "zsh"];

/// How the names of Rook's own files and folders beside the owner's begin. It
/// clears some of them up itself, so no engine may make or change one.
const ROOKS_OWN: &[u8] = b".rook-";

/// The byte-order mark, which some files start with. No editor shows it.
pub const START_MARK: &[u8] = b"\xef\xbb\xbf";

/// Whether the file at `below`, a path in the chat's folder, can start a program
/// later, going by its name, its `mode` or the first line of one of its `texts`.
pub fn starts_programs(below: &Path, mode: u32, texts: [&[u8]; 2]) -> bool {
	let script = below
		.extension()
		.is_some_and(|ending| SCRIPT_ENDINGS.iter().any(|known| ending.eq_ignore_ascii_case(known)));
	let runnable = mode & 0o111 != 0;
	// Also behind a start mark, which Rook may have kept in front of a new text that is a script.
	let shebang = |text: &&[u8]| text.strip_prefix(START_MARK).unwrap_or(text).starts_with(b"#!");
	STARTERS.holds(below) || script || runnable || texts.iter().any(shebang)
}

/// What the changes of one call are held to.
pub struct Changes<'a> {
	/// The chat's folder, a real path.
	folder: &'a Path,
	/// That folder is the home folder, or holds it.
	home_chat: bool,
	login: LoginFiles,
}

impl<'a> Changes<'a> {
	pub fn in_folder(places: &Places, folder: &'a Path) -> Result<Changes<'a>, Refusal> {
		Ok(Changes {
			folder,
			home_chat: places.holds_home(folder),
			login: LoginFiles::now(places)?,
		})
	}

	/// Refuses a change to `written`, a path as the engine named it, which
	/// leads to `real`. A reason that holds in every chat comes before the one
	/// that another chat would lift. With `agent_files_ask`, a file agents
	/// take instructions from is not refused for being one: the answer then
	/// says whether it is one, so the owner can be asked.
	pub fn refuse(&self, written: &str, real: &Path, agent_files_ask: bool) -> Result<bool, Refusal> {
		let instructions = INSTRUCTIONS.holds(real);
		// Where agent files ask, the name of an engine's settings alone is no
		// reason to refuse: `lib.rs` has the owner asked about that file.
		let sign_in_by_name = match agent_files_ask {
			true => needs_card_by_name_besides_settings,
			false => needs_card_by_name,
		};
		let why = if goes_through_a_link(&self.folder.join(written)) {
			"is or goes through a link, so no engine may change it; name the file itself, \
             without the link"
		} else if is_named_as_rooks(real.strip_prefix(self.folder).unwrap_or(real)) {
			"is named like the files Rook keeps for itself, so no engine may change it; use \
             another name"
		} else if instructions && !agent_files_ask {
			// Before the names: `.cursor` is on that list too.
			"is a file agents take instructions from, so no engine may change it; the owner can \
             make that change by hand"
		} else if sign_in_by_name(real) {
			"may hold a sign-in, a key or personal data, going by its name, so no engine may \
             change it; the owner can make that change by hand"
		} else if self.login.holds(self.folder, real)? {
			"is where a mistake could stop the desktop from logging in, or is in a repository \
             that a login file or folder links into, so no engine may change it yet; the owner \
             can make that change by hand"
		} else if self.home_chat {
			"can't be changed from a Home chat, whose folder holds the whole home folder; if it \
             is in a project, open a chat there, and otherwise change it by hand"
		} else {
			return Ok(instructions);
		};
		Err(Refusal::new(format!("{written:?} {why}.")))
	}
}

/// Whether the file at `below`, or a folder on the way to it, has a name of
/// Rook's own.
fn is_named_as_rooks(below: &Path) -> bool {
	below
		.components()
		.any(|part| part.as_os_str().as_bytes().starts_with(ROOKS_OWN))
}

/// Whether `named` is a link or goes through one, also one that a `..` after it
/// takes out again. No folder above a chat's real folder is a link.
fn goes_through_a_link(named: &Path) -> bool {
	named.ancestors().any(Path::is_symlink)
}
