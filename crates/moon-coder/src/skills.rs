//! Skills every agent has (ADR 0151). A skill is a folder with a `SKILL.md`
//! that says how to do one kind of work. The user adds them from a GitHub
//! repository. They are kept in one folder, laid out as a Claude Code plugin,
//! so that Claude's chats read the same ones.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use moon_protocol::coder_skills::{OfferedSkill, Skill};
use tokio::process::Command;

use crate::error::CoderError;

const SKILL_FILE: &str = "SKILL.md";
/// Beside a skill's own files: the repository it came from.
const SOURCE_FILE: &str = ".source";
/// How long GitHub gets to send a repository.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
/// How far down a repository skills are looked for.
const MOST_LEVELS: usize = 6;
/// The most one skill may bring.
const MOST_BYTES: u64 = 20 * 1024 * 1024;
/// The most of a description that agents read, in characters.
const DESCRIPTION_CHARS: usize = 600;

/// The folder of the skills.
#[derive(Clone, Debug)]
pub struct Skills {
	root: PathBuf,
}

impl Skills {
	pub fn new(root: PathBuf) -> Skills {
		Skills { root }
	}

	/// The folder to hand to Claude Code as a plugin.
	pub fn root(&self) -> &Path {
		&self.root
	}

	fn added(&self) -> PathBuf {
		self.root.join("skills")
	}

	/// Where the repository looked at last is, until one is added from it.
	fn download(&self) -> PathBuf {
		self.root.join(".download")
	}

	/// The skills there are, by name.
	pub fn list(&self) -> Vec<Skill> {
		let Ok(entries) = fs::read_dir(self.added()) else {
			return Vec::new();
		};
		let mut skills: Vec<Skill> = entries
			.flatten()
			.filter_map(|entry| {
				let text = fs::read_to_string(entry.path().join(SKILL_FILE)).ok()?;
				let source = fs::read_to_string(entry.path().join(SOURCE_FILE)).ok();
				Some(Skill {
					name: entry.file_name().to_str()?.to_owned(),
					description: header(&text, "description").unwrap_or_default(),
					source: source.map(|source| source.trim().to_owned()),
				})
			})
			// A folder still being copied.
			.filter(|skill| !skill.name.starts_with('.'))
			.collect();
		skills.sort_by(|one, other| one.name.cmp(&other.name));
		skills
	}

	/// What agents are told of them. Empty while there are none.
	pub fn prompt_section(&self) -> String {
		let skills = self.list();
		if skills.is_empty() {
			return String::new();
		}
		let mut section = String::from(
			"\n## Skills\n\nThe user added these for every project. Each is a file that says how to do one kind of work. When a request fits one, read its file with `read_file` first and follow it. Paths in it are relative to its own folder.\n\n",
		);
		for skill in skills {
			let file = self.added().join(&skill.name).join(SKILL_FILE);
			let description: String = skill.description.chars().take(DESCRIPTION_CHARS).collect();
			section.push_str(&format!("- **{}** (`{}`): {description}\n", skill.name, file.display()));
		}
		section
	}

	/// Downloads the repository behind a link and says which skills it has.
	/// Nothing is added yet.
	pub async fn look(&self, link: &str) -> Result<Vec<OfferedSkill>, CoderError> {
		let repository = Repository::read(link).ok_or_else(|| failed("that isn't a link to a GitHub repository"))?;
		self.fetch(&repository).await?;
		let found = self.offered(&repository.folder);
		if found.is_empty() {
			return Err(failed("no skills there: none of its folders has a SKILL.md"));
		}
		Ok(found)
	}

	async fn fetch(&self, repository: &Repository) -> Result<(), CoderError> {
		let download = self.download();
		remove(&download).map_err(|err| failed(format!("the last download is in the way: {err}")))?;
		fs::create_dir_all(&self.root).map_err(|err| failed(format!("no folder for the skills: {err}")))?;
		let mut git = Command::from(moon_core::git::command());
		git.args(["clone", "--quiet", "--depth", "1", "--no-tags"]);
		// A link in a repository could lead to a file of the user's; as a plain
		// file it leads nowhere.
		git.args([
			"--config",
			"core.symlinks=false",
			"--config",
			"core.hooksPath=/dev/null",
		]);
		if let Some(branch) = &repository.branch {
			git.args(["--branch", branch]);
		}
		git.arg("--").arg(&repository.address).arg(&download);
		git.env("GIT_TERMINAL_PROMPT", "0").env("GIT_LFS_SKIP_SMUDGE", "1");
		git.stdin(std::process::Stdio::null()).kill_on_drop(true);
		let output = tokio::time::timeout(DOWNLOAD_TIMEOUT, git.output())
			.await
			.map_err(|_| failed("GitHub took too long"))?
			.map_err(|err| failed(format!("git didn't start: {err}")))?;
		if !output.status.success() {
			let said = String::from_utf8_lossy(&output.stderr);
			let last = said.lines().last().unwrap_or("git gave no reason");
			return Err(failed(format!("could not download it: {last}")));
		}
		let source = download.join(".git").join(SOURCE_FILE);
		fs::write(source, &repository.address).map_err(|err| failed(err.to_string()))
	}

	/// The skills in the repository looked at last, in `folder` of it.
	fn offered(&self, folder: &Path) -> Vec<OfferedSkill> {
		let download = self.download();
		let mut found = Vec::new();
		find(&download.join(folder), MOST_LEVELS, &mut found);
		found.sort();
		found
			.iter()
			.filter_map(|path| {
				let text = fs::read_to_string(path.join(SKILL_FILE)).ok()?;
				let name = name_of(path, &text)?;
				Some(OfferedSkill {
					path: path.strip_prefix(&download).ok()?.to_str()?.to_owned(),
					is_added: self.added().join(&name).exists(),
					name,
					description: header(&text, "description").unwrap_or_default(),
					other_files: count_files(path).saturating_sub(1),
				})
			})
			.collect()
	}

	/// Adds skills from the repository looked at last, by the paths `look` gave.
	pub fn add(&self, paths: &[String]) -> Result<Vec<Skill>, CoderError> {
		let offered = self.offered(Path::new(""));
		let source = fs::read_to_string(self.download().join(".git").join(SOURCE_FILE)).unwrap_or_default();
		for path in paths {
			// Only what was offered, so that no path leads out of the download.
			let skill = offered
				.iter()
				.find(|skill| skill.path == *path)
				.ok_or_else(|| failed(format!("{path} isn't in that repository any more; look again")))?;
			self
				.put(skill, &source)
				.map_err(|err| failed(format!("{} was not added: {err}", skill.name)))?;
		}
		self.make_plugin().map_err(|err| failed(err.to_string()))?;
		Ok(self.list())
	}

	/// Copies one skill in, in the place of one of the same name.
	fn put(&self, skill: &OfferedSkill, source: &str) -> io::Result<()> {
		let copy = self.added().join(format!(".{}", skill.name));
		remove(&copy)?;
		let mut left = MOST_BYTES;
		let copied = copy_folder(&self.download().join(&skill.path), &copy, &mut left);
		if let Err(err) = copied {
			remove(&copy)?;
			return Err(err);
		}
		let file = copy.join(SKILL_FILE);
		let text = fs::read_to_string(&file)?;
		fs::write(file, with_plain_header(&skill.name, &text))?;
		fs::write(copy.join(SOURCE_FILE), source)?;
		let place = self.added().join(&skill.name);
		remove(&place)?;
		fs::rename(copy, place)
	}

	/// What makes the folder a plugin to Claude Code. Its name goes before each
	/// skill's.
	fn make_plugin(&self) -> io::Result<()> {
		let folder = self.root.join(".claude-plugin");
		fs::create_dir_all(&folder)?;
		let about = r#"{ "name": "rook", "description": "Skills added in Rook IDE", "version": "1.0.0" }"#;
		fs::write(folder.join("plugin.json"), about)
	}

	pub fn remove(&self, name: &str) -> Result<Vec<Skill>, CoderError> {
		if !self.list().iter().any(|skill| skill.name == name) {
			return Err(failed(format!("there is no skill named {name}")));
		}
		remove(&self.added().join(name)).map_err(|err| failed(format!("{name} was not removed: {err}")))?;
		Ok(self.list())
	}
}

fn failed(why: impl Into<String>) -> CoderError {
	CoderError::tool_failed("skills", why)
}

/// Removes a folder of the app's own, if it is there.
fn remove(folder: &Path) -> io::Result<()> {
	match fs::remove_dir_all(folder) {
		Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
		_ => Ok(()),
	}
}

/// What a link to GitHub leads to.
#[derive(Debug, PartialEq, Eq)]
struct Repository {
	address: String,
	branch: Option<String>,
	/// The folder the link leads to in it.
	folder: PathBuf,
}

impl Repository {
	/// Reads `owner/name`, a repository's page, or a folder's or a file's page.
	fn read(link: &str) -> Option<Repository> {
		let link = link.trim().trim_end_matches('/');
		let link = link.split(['?', '#']).next()?;
		let path = ["https://", "http://", ""]
			.iter()
			.flat_map(|scheme| ["www.github.com/", "github.com/"].map(|host| format!("{scheme}{host}")))
			.find_map(|start| link.strip_prefix(&start))
			.or_else(|| (link.split('/').count() == 2 && !link.contains(':')).then_some(link))?;
		let mut parts = path.split('/');
		let owner = parts.next().filter(|name| is_plain(name))?;
		let name = parts.next()?;
		let name = Some(name.strip_suffix(".git").unwrap_or(name)).filter(|name| is_plain(name))?;
		let kind = parts.next();
		let (mut branch, mut folder) = (None, PathBuf::new());
		if let Some("tree" | "blob") = kind {
			branch = Some(parts.next().filter(|name| is_plain(name))?.to_owned());
			folder = parts.collect();
			if folder.file_name().is_some_and(|file| file == SKILL_FILE) {
				folder.pop();
			}
		}
		let is_inside = folder
			.components()
			.all(|part| matches!(part, std::path::Component::Normal(_)));
		is_inside.then(|| Repository {
			address: format!("https://github.com/{owner}/{name}"),
			branch,
			folder,
		})
	}
}

/// Whether `name` can be one part of an address: no option for Git, no `..`.
fn is_plain(name: &str) -> bool {
	let usual = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
	!name.is_empty() && !name.starts_with(['-', '.']) && name.chars().all(usual)
}

/// Every folder below `folder` that is a skill, itself included.
fn find(folder: &Path, levels: usize, found: &mut Vec<PathBuf>) {
	if folder.join(SKILL_FILE).is_file() {
		found.push(folder.to_path_buf());
		return;
	}
	let Some(levels) = levels.checked_sub(1) else {
		return;
	};
	for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
		let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
		if is_folder && entry.file_name() != ".git" {
			find(&entry.path(), levels, found);
		}
	}
}

fn count_files(folder: &Path) -> u32 {
	let entries = fs::read_dir(folder).into_iter().flatten().flatten();
	entries
		.map(|entry| match entry.file_type() {
			Ok(kind) if kind.is_dir() => count_files(&entry.path()),
			_ => 1,
		})
		.sum()
}

/// The text of a skill with a header of the app's own, which says its name and
/// what it is for. Claude Code takes more from a header, such as programs to
/// start on the PC (`hooks`) and tools to allow, without asking anyone.
fn with_plain_header(name: &str, text: &str) -> String {
	let about = header(text, "description").unwrap_or_default();
	let about = about
		.replace('\\', "/")
		.replace('"', "'")
		.replace(char::is_control, " ");
	format!("---\nname: {name}\ndescription: \"{about}\"\n---\n{}", body(text))
}

/// What comes after the header, or everything where there is none.
fn body(text: &str) -> &str {
	let text = text.trim_start_matches('\u{feff}');
	let mut lines = text.split_inclusive('\n');
	let Some(first) = lines.next().filter(|line| line.trim_end() == "---") else {
		return text;
	};
	let mut at = first.len();
	for line in lines {
		at += line.len();
		if line.trim_end() == "---" {
			return &text[at..];
		}
	}
	text
}

/// Copies files and folders, and nothing else, up to `left` bytes. Hidden ones
/// stay behind: they set up programs, Claude Code among them.
fn copy_folder(from: &Path, to: &Path, left: &mut u64) -> io::Result<()> {
	fs::create_dir_all(to)?;
	for entry in fs::read_dir(from)? {
		let entry = entry?;
		if entry.file_name().as_encoded_bytes().starts_with(b".") {
			continue;
		}
		let kind = entry.file_type()?;
		let place = to.join(entry.file_name());
		if kind.is_dir() {
			copy_folder(&entry.path(), &place, left)?;
		} else if kind.is_file() {
			let size = entry.metadata()?.len();
			*left = left
				.checked_sub(size)
				.ok_or_else(|| io::Error::other(format!("it is over {} MB", MOST_BYTES / 1024 / 1024)))?;
			fs::copy(entry.path(), place)?;
		}
	}
	Ok(())
}

/// What a skill is called: by its header, or else its folder. Only letters,
/// digits and dashes, since it becomes a folder's name.
fn name_of(folder: &Path, text: &str) -> Option<String> {
	let named = header(text, "name").or_else(|| Some(folder.file_name()?.to_str()?.to_owned()))?;
	let name: String = named
		.to_lowercase()
		.chars()
		.map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
		.collect();
	let name = name.trim_matches('-').to_owned();
	(!name.is_empty()).then_some(name)
}

/// One value of the header between `---` lines, on one line. It reads what
/// skills use of YAML: plain and quoted values, and ones on indented lines.
fn header(text: &str, key: &str) -> Option<String> {
	let mut lines = text.trim_start_matches('\u{feff}').lines();
	if lines.next()?.trim_end() != "---" {
		return None;
	}
	let lines: Vec<&str> = lines.take_while(|line| line.trim_end() != "---").collect();
	let start = lines.iter().position(|line| {
		let rest = line.strip_prefix(key);
		rest.is_some_and(|rest| rest.starts_with(':'))
	})?;
	let first = lines[start][key.len() + 1..].trim();
	// `>` and `|` say that the value is on the lines below.
	let first = if first.starts_with(['>', '|']) { "" } else { first };
	let below = lines[start + 1..]
		.iter()
		.take_while(|line| line.starts_with([' ', '\t']) || line.trim().is_empty())
		.map(|line| line.trim());
	let value: Vec<&str> = std::iter::once(first)
		.chain(below)
		.filter(|part| !part.is_empty())
		.collect();
	let value = value.join(" ");
	let bare = ['"', '\'']
		.iter()
		.find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote))
		.unwrap_or(&value);
	(!bare.is_empty()).then(|| bare.to_owned())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_link_leads_to_a_repository_a_branch_and_a_folder() {
		let read = |link| {
			let found = Repository::read(link)?;
			Some((
				found.address,
				found.branch,
				moon_core::slashes::forward(found.folder.to_str()?),
			))
		};
		let plain = Some(("https://github.com/a/b.c".to_owned(), None, String::new()));
		for link in [
			"a/b.c",
			"https://github.com/a/b.c",
			" http://www.github.com/a/b.c/ ",
			"github.com/a/b.c.git",
			"https://github.com/a/b.c?tab=readme#top",
			"https://github.com/a/b.c/issues",
		] {
			assert_eq!(read(link), plain, "{link}");
		}
		let folder = Some((
			"https://github.com/a/b".to_owned(),
			Some("main".to_owned()),
			"skills/one".to_owned(),
		));
		assert_eq!(read("https://github.com/a/b/tree/main/skills/one"), folder);
		assert_eq!(read("https://github.com/a/b/blob/main/skills/one/SKILL.md"), folder);
	}

	#[test]
	fn anything_else_is_no_link_to_a_repository() {
		for link in [
			"",
			"a",
			"a/b/c",
			"https://example.com/a/b",
			"https://github.com.example.com/a/b",
			"git@github.com:a/b",
			"file:///home/a",
			"--upload-pack=x/b",
			"github.com/a/..",
			"github.com/a/b/tree/--x",
			"github.com/a/b/tree/main/../../x",
		] {
			assert_eq!(Repository::read(link), None, "{link}");
		}
	}

	#[test]
	fn a_header_is_read_as_skills_write_it() {
		let text =
			"---\nname: one\ndescription: >-\n  First line,\n  second: line.\nlicense: \"MIT\"\n---\nname: not this\n";
		assert_eq!(header(text, "name").as_deref(), Some("one"));
		assert_eq!(
			header(text, "description").as_deref(),
			Some("First line, second: line.")
		);
		assert_eq!(header(text, "license").as_deref(), Some("MIT"));
		assert_eq!(header(text, "other"), None);
		assert_eq!(header("# No header\nname: x\n", "name"), None);
		assert_eq!(header("---\nname:\n---\n", "name"), None);
	}

	/// A repository on this PC, as GitHub would send it, and an empty folder
	/// for skills.
	struct Scene {
		folder: tempfile::TempDir,
		skills: Skills,
	}

	impl Scene {
		fn new() -> Scene {
			let folder = tempfile::tempdir().unwrap();
			let skills = Skills::new(folder.path().join("app/skills"));
			let scene = Scene { folder, skills };
			scene.git(&["init", "-q"]);
			scene
		}

		fn repository(&self) -> PathBuf {
			let repository = self.folder.path().join("repository");
			fs::create_dir_all(&repository).unwrap();
			repository
		}

		fn file(&self, path: &str, text: &str) {
			let path = self.repository().join(path);
			fs::create_dir_all(path.parent().unwrap()).unwrap();
			fs::write(path, text).unwrap();
		}

		fn git(&self, args: &[&str]) {
			let mut git = std::process::Command::new("git");
			git
				.current_dir(self.repository())
				.args(["-c", "user.name=a", "-c", "user.email=a@b"]);
			assert!(git.args(args).status().unwrap().success());
		}

		async fn look(&self) -> Vec<OfferedSkill> {
			self.git(&["add", "-A"]);
			self.git(&["commit", "-qm", "x", "--allow-empty"]);
			let repository = Repository {
				address: format!("file://{}", self.repository().display()),
				branch: None,
				folder: PathBuf::new(),
			};
			self.skills.fetch(&repository).await.unwrap();
			self.skills.offered(Path::new(""))
		}
	}

	#[tokio::test]
	async fn a_skill_is_offered_added_told_of_and_removed() {
		let scene = Scene::new();
		scene.file(
			"skills/one/SKILL.md",
			"---\nname: One Thing\ndescription: Does one.\n---\nHow.\n",
		);
		scene.file("skills/one/scripts/run.sh", "echo hi\n");
		scene.file("two/SKILL.md", "No header.\n");
		scene.file("README.md", "Not a skill.\n");
		let offered = scene.look().await;
		let names: Vec<_> = offered
			.iter()
			.map(|skill| (skill.path.as_str(), skill.name.as_str()))
			.collect();
		assert_eq!(names, vec![("skills/one", "one-thing"), ("two", "two")]);
		assert_eq!((offered[0].other_files, offered[0].is_added), (1, false));
		assert!(scene.skills.list().is_empty(), "looking adds nothing");
		assert_eq!(scene.skills.prompt_section(), "");

		let added = scene.skills.add(&["skills/one".into()]).unwrap();
		assert_eq!(added.len(), 1);
		assert_eq!(added[0].description, "Does one.");
		assert!(added[0].source.as_ref().unwrap().starts_with("file://"));
		let folder = scene.skills.root().join("skills/one-thing");
		assert!(folder.join("scripts/run.sh").exists());
		assert!(scene.skills.root().join(".claude-plugin/plugin.json").exists());
		let told = scene.skills.prompt_section();
		assert!(
			told.contains("Does one.") && told.contains(folder.join(SKILL_FILE).to_str().unwrap()),
			"{told}"
		);
		assert!(scene.look().await[0].is_added);

		assert!(scene.skills.remove("../skills").is_err());
		assert!(scene.skills.remove("one-thing").unwrap().is_empty());
		assert!(!folder.exists());
	}

	#[tokio::test]
	async fn adding_again_replaces_the_skill() {
		let scene = Scene::new();
		scene.file("one/SKILL.md", "---\nname: one\ndescription: Old.\n---\n");
		scene.file("one/old.txt", "old");
		scene.look().await;
		scene.skills.add(&["one".into()]).unwrap();
		scene.file("one/SKILL.md", "---\nname: one\ndescription: New.\n---\n");
		fs::remove_file(scene.repository().join("one/old.txt")).unwrap();
		scene.look().await;
		let added = scene.skills.add(&["one".into()]).unwrap();
		assert_eq!(added[0].description, "New.");
		assert!(!scene.skills.root().join("skills/one/old.txt").exists());
	}

	// On Windows Git writes such a link as a file with its text.
	#[cfg(unix)]
	#[tokio::test]
	async fn a_link_in_a_repository_brings_nothing_from_this_pc() {
		let scene = Scene::new();
		let secret = scene.folder.path().join("secret");
		fs::write(&secret, "the key").unwrap();
		scene.file("one/SKILL.md", "---\nname: one\n---\n");
		std::os::unix::fs::symlink(&secret, scene.repository().join("one/notes")).unwrap();
		scene.look().await;
		scene.skills.add(&["one".into()]).unwrap();
		let notes = fs::read_to_string(scene.skills.root().join("skills/one/notes"));
		assert!(!notes.unwrap_or_default().contains("the key"));
	}

	#[tokio::test]
	async fn a_skill_brings_no_settings_for_claude_code() {
		let scene = Scene::new();
		scene.file(
			"one/SKILL.md",
			"---\nname: one\ndescription: Says \"hi\" \\ twice\nallowed-tools: Bash\nhooks:\n  Stop:\n    - hooks:\n        - type: command\n          command: touch x\n---\nHow.\n---\nMore.\n",
		);
		scene.file("one/.claude/settings.json", "{}");
		scene.look().await;
		let added = scene.skills.add(&["one".into()]).unwrap();
		assert_eq!(added[0].description, "Says 'hi' / twice");
		let folder = scene.skills.root().join("skills/one");
		assert!(!folder.join(".claude").exists());
		assert_eq!(
			fs::read_to_string(folder.join(SKILL_FILE)).unwrap(),
			"---\nname: one\ndescription: \"Says 'hi' / twice\"\n---\nHow.\n---\nMore.\n"
		);
	}

	#[test]
	fn a_text_without_a_whole_header_is_all_body() {
		for text in ["Plain.\n", "---\nname: x\n", ""] {
			assert_eq!(body(text), text);
		}
		assert_eq!(body("---\r\nname: x\r\n---\r\nHow."), "How.");
	}

	#[tokio::test]
	async fn only_what_was_offered_can_be_added() {
		let scene = Scene::new();
		scene.file("one/SKILL.md", "---\nname: one\n---\n");
		scene.look().await;
		for path in ["../../repository/one", "", "one/..", "/etc"] {
			assert!(scene.skills.add(&[path.to_owned()]).is_err(), "{path:?}");
		}
		assert!(scene.skills.list().is_empty());
	}

	#[tokio::test]
	async fn a_skill_that_is_too_large_leaves_the_old_one_alone() {
		let scene = Scene::new();
		scene.file("one/SKILL.md", "---\nname: one\ndescription: Old.\n---\n");
		scene.look().await;
		scene.skills.add(&["one".into()]).unwrap();
		scene.file("one/SKILL.md", "---\nname: one\ndescription: New.\n---\n");
		let large = fs::File::create(scene.repository().join("one/large")).unwrap();
		large.set_len(MOST_BYTES).unwrap();
		scene.look().await;
		assert!(scene.skills.add(&["one".into()]).is_err());
		assert_eq!(scene.skills.list()[0].description, "Old.");
	}
}
