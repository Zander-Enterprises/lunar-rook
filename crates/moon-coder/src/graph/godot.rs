//! Uses between the files of a Godot game. Graphify doesn't read GDScript, so
//! this looks for the two ways its files name each other: by a `res://` path,
//! and by a script's `class_name`.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

const KINDS: [&str; 4] = ["gd", "tscn", "tres", "gdshader"];
/// Folders with nothing of the game's own in them.
const NOT_ITS_OWN: [&str; 4] = ["node_modules", "target", "addons", "build"];
const MOST_FILES: usize = 20_000;
const MOST_BYTES: u64 = 1024 * 1024;
/// How far down a project a game is looked for.
const MOST_LEVELS: usize = 12;

/// Which file uses which, by their paths below `project`.
pub(super) fn links(project: &Path) -> BTreeSet<(String, String)> {
	let mut found = Found::default();
	found.walk(project, None, MOST_LEVELS);
	let mut links = BTreeSet::new();
	let texts = found.files.iter().filter_map(|(file, game)| {
		let text = std::fs::read_to_string(file).ok()?;
		Some((file, game, text))
	});
	let texts: Vec<_> = texts.collect();
	let names: HashMap<(&Path, &str), &Path> = texts
		.iter()
		.filter_map(|(file, game, text)| {
			let line = text
				.lines()
				.find_map(|line| line.trim_start().strip_prefix("class_name "))?;
			let name = line.split(|c: char| !is_in_name(c)).next()?;
			Some(((game.as_path(), name), file.as_path()))
		})
		.collect();
	let below = |file: &Path| file.strip_prefix(project).ok()?.to_str().map(str::to_owned);
	for (file, game, text) in &texts {
		let by_path = text.split("res://").skip(1).filter_map(|rest| {
			let path = rest.split(['"', '\'', '\n']).next()?;
			let used = game.join(path);
			found.is_known(&used).then_some(used)
		});
		let is_script = file.extension().is_some_and(|kind| kind == "gd");
		let by_name = without_comments(text)
			.filter(|_| is_script)
			.flat_map(|line| line.split(|c: char| !is_in_name(c)))
			.filter_map(|word| names.get(&(game.as_path(), word)).map(|used| used.to_path_buf()));
		for used in by_path.chain(by_name).filter(|used| used != *file) {
			if let (Some(from), Some(to)) = (below(file), below(&used)) {
				links.insert((from, to));
			}
		}
	}
	links
}

fn is_in_name(c: char) -> bool {
	c.is_alphanumeric() || c == '_'
}

fn without_comments(text: &str) -> impl Iterator<Item = &str> {
	text.lines().map(|line| line.split('#').next().unwrap_or_default())
}

#[derive(Default)]
struct Found {
	/// Each file with the folder of its game, which `res://` stands for.
	files: HashMap<PathBuf, PathBuf>,
}

impl Found {
	fn is_known(&self, file: &Path) -> bool {
		self.files.contains_key(file)
	}

	fn walk(&mut self, folder: &Path, game: Option<&Path>, levels: usize) {
		let Some(levels) = levels.checked_sub(1) else {
			return;
		};
		let game = match folder.join("project.godot").is_file() {
			true => Some(folder),
			false => game,
		};
		for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
			let name = entry.file_name();
			let is_hidden = name.as_encoded_bytes().starts_with(b".");
			let Ok(kind) = entry.file_type() else {
				continue;
			};
			let path = entry.path();
			if kind.is_dir() {
				if !is_hidden && !NOT_ITS_OWN.iter().any(|other| name == *other) {
					self.walk(&path, game, levels);
				}
				continue;
			}
			let is_ours = path
				.extension()
				.is_some_and(|kind| KINDS.iter().any(|ours| kind == *ours));
			let is_small = || entry.metadata().is_ok_and(|about| about.len() <= MOST_BYTES);
			if let (Some(game), true) = (
				game,
				kind.is_file() && is_ours && self.files.len() < MOST_FILES && is_small(),
			) {
				self.files.insert(path, game.to_path_buf());
			}
		}
	}
}
