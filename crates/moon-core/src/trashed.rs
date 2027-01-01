//! Notes of the work folders Rook moved to the system's trash, so that 7 days
//! later it deletes those for good, and nothing else there. Any doubt keeps them.

use std::path::{Path, PathBuf};

use camino::Utf8Path;
use serde::{Deserialize, Serialize};

/// The directory of the notes, beside the coder sessions directory.
pub const DIR_NAME: &str = "trashed-folders";

/// How long a trashed folder and a saved commit are kept.
pub const KEEP_SECONDS: i64 = 7 * 24 * 60 * 60;

/// The trash keeps whole seconds.
const SLACK_SECONDS: i64 = 2;

/// A note whose folder is not found is kept this much longer: a trash on a drive
/// that is away is left out of the listing, not reported.
const MISSING_SECONDS: i64 = 30 * 24 * 60 * 60;

/// How long a look's word has to stand before anything is deleted on it.
const LOOK_GAP_SECONDS: i64 = 12 * 60 * 60;

/// Locked during a look, so that two Rooks can't both delete.
const LOCK: &str = ".lock";

/// The file with the time of the last look and, after a space, the time things
/// must have been due at for that look to delete them.
const LAST_LOOK: &str = "last-look";

/// One trashed folder: its full path, and the time just before and after the move.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
	pub path: PathBuf,
	pub before: i64,
	pub after: i64,
}

/// Something in the trash: where it was, when it went, and how to delete it.
pub struct Item<T> {
	pub path: PathBuf,
	pub time_deleted: i64,
	pub handle: T,
}

/// What to do about one note.
#[derive(Debug, PartialEq, Eq)]
pub enum Fate {
	/// Not due yet, or in doubt.
	Keep,
	/// The folder has long not been in the trash: drop the note.
	Forget,
	/// Delete the item at this index, then drop the note.
	Delete(usize),
}

/// What one look does.
#[derive(Debug, PartialEq, Eq)]
pub enum Plan {
	/// Too soon after the last: go by what that one could delete.
	Wait,
	/// No last look to go by: only note the time.
	Record,
	/// Delete what was already due at this time, the last look.
	Delete(i64),
}

/// The trash, which tests stand in for.
pub trait Trash {
	type Handle;
	fn list(&self) -> Result<Vec<Item<Self::Handle>>, String>;
	fn purge(&self, handle: Self::Handle) -> Result<(), String>;
}

/// The time as notes and saved commits have it, in unix seconds.
pub fn now() -> i64 {
	chrono::Utc::now().timestamp()
}

/// A clock that is wrong once must not delete young work, so a thing goes only
/// at the first look well after one that already saw it as due.
pub fn plan(last_look: Option<i64>, now: i64) -> Plan {
	match last_look {
		Some(last) if last <= now && now.saturating_sub(last) < LOOK_GAP_SECONDS => Plan::Wait,
		Some(last) if last <= now => Plan::Delete(last),
		_ => Plan::Record,
	}
}

/// Decides about a note. Only the one item from the same place and time is its folder.
pub fn fate<T>(note: &Note, items: &[Item<T>], now: i64) -> Fate {
	if age(note, now) < KEEP_SECONDS {
		return Fate::Keep;
	}
	let indexed = items.iter().enumerate();
	let same_place: Vec<(usize, &Item<T>)> = indexed.filter(|(_, item)| item.path == note.path).collect();
	// An item without a time could be the folder.
	if same_place.iter().any(|(_, item)| item.time_deleted < 0) {
		return Fate::Keep;
	}
	let moved = note.before.saturating_sub(SLACK_SECONDS)..=note.after.saturating_add(SLACK_SECONDS);
	let mut matches = same_place
		.into_iter()
		.filter(|(_, item)| moved.contains(&item.time_deleted));
	match (matches.next(), matches.next()) {
		(None, _) if age(note, now) >= KEEP_SECONDS + MISSING_SECONDS => Fate::Forget,
		(None, _) => Fate::Keep,
		(Some((index, _)), None) => Fate::Delete(index),
		(Some(_), Some(_)) => Fate::Keep,
	}
}

/// Negative for a time in the future.
fn age(note: &Note, now: i64) -> i64 {
	now.saturating_sub(note.before.max(note.after))
}

/// Writes a note in a file of its own, as two Rooks may run at once.
pub fn write_note(dir: &Utf8Path, note: &Note) -> std::io::Result<()> {
	std::fs::create_dir_all(dir)?;
	let mut file = tempfile::Builder::new().suffix(".json").tempfile_in(dir)?;
	serde_json::to_writer(&mut file, note)?;
	file.keep().map_err(|err| err.error)?;
	Ok(())
}

/// The notes in `dir` with their files. One that can't be read stays where it is.
pub fn notes(dir: &Utf8Path) -> Vec<(PathBuf, Note)> {
	let Ok(entries) = std::fs::read_dir(dir) else {
		return Vec::new();
	};
	let files = entries.flatten().map(|entry| entry.path());
	let files = files.filter(|file| file.extension().is_some_and(|extension| extension == "json"));
	files
		.filter_map(|file| match read_note(&file) {
			Ok(note) => Some((file, note)),
			Err(err) => {
				tracing::warn!(error = %err, file = %file.display(), "could not read the note of a trashed folder");
				None
			}
		})
		.collect()
}

fn read_note(file: &Path) -> std::io::Result<Note> {
	Ok(serde_json::from_slice(&std::fs::read(file)?)?)
}

/// Runs `delete` with the time things must have been due at, if this look may
/// delete. The lock is held for all of it.
pub fn look(dir: &Utf8Path, now: i64, delete: impl FnOnce(i64)) {
	if let Err(err) = std::fs::create_dir_all(dir) {
		tracing::warn!(error = %err, "could not make the directory for trashed folders");
		return;
	}
	let Some(_lock) = lock(dir) else {
		return;
	};
	let file = dir.join(LAST_LOOK);
	let text = std::fs::read_to_string(&file).unwrap_or_default();
	let mut times = text.split_whitespace().map(|time| time.parse::<i64>().ok());
	let last_look = times.next().flatten();
	let (due_at, noted) = match plan(last_look, now) {
		// Another workspace may have looked, and this one has other projects.
		Plan::Wait => (times.next().flatten(), None),
		Plan::Record => (None, Some(now.to_string())),
		Plan::Delete(due_at) => (Some(due_at), Some(format!("{now} {due_at}"))),
	};
	// Before deleting, so that a look that breaks off doesn't hold up later ones.
	if let Some(Err(err)) = noted.map(|times| std::fs::write(&file, times)) {
		tracing::warn!(error = %err, "could not note the time of a look, so nothing was deleted");
		return;
	}
	if let Some(due_at) = due_at {
		delete(due_at);
	}
}

/// Deletes the noted folders that were due at `due_at`. Call it from `look`.
pub fn expire<T: Trash>(dir: &Utf8Path, trash: &T, due_at: i64) {
	for (file, note) in notes(dir) {
		if age(&note, due_at) < KEEP_SECONDS {
			continue;
		}
		// Listed for each: the trash changes while earlier folders are deleted.
		let mut items = match trash.list() {
			Ok(items) => items,
			Err(err) => {
				tracing::warn!(error = %err, "could not read the trash, so no more of it was deleted");
				return;
			}
		};
		match fate(&note, &items, due_at) {
			Fate::Keep => {}
			Fate::Forget => forget(&file),
			Fate::Delete(index) => match trash.purge(items.swap_remove(index).handle) {
				Ok(()) => forget(&file),
				Err(err) => {
					tracing::warn!(error = %err, folder = %note.path.display(), "could not delete a folder from the trash");
				}
			},
		}
	}
}

/// `None` when the lock fails.
fn lock(dir: &Utf8Path) -> Option<std::fs::File> {
	let locked = std::fs::File::create(dir.join(LOCK)).and_then(|file| {
		file.lock()?;
		Ok(file)
	});
	locked
		.inspect_err(|err| tracing::warn!(error = %err, "could not lock the notes of trashed folders"))
		.ok()
}

fn forget(file: &Path) {
	if let Err(err) = std::fs::remove_file(file) {
		tracing::warn!(error = %err, file = %file.display(), "could not drop the note of a trashed folder");
	}
}

/// Deletes the noted folders that were due at `due_at` from the system's trash.
#[cfg(any(
	target_os = "windows",
	all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))
))]
pub fn expire_system_trash(dir: &Utf8Path, due_at: i64) {
	expire(dir, &system::SystemTrash, due_at);
}

/// The trash can't be listed here: the folders stay until the owner empties it.
#[cfg(not(any(
	target_os = "windows",
	all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))
)))]
pub fn expire_system_trash(_dir: &Utf8Path, _due_at: i64) {}

#[cfg(any(
	target_os = "windows",
	all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))
))]
mod system {
	use super::{Item, Trash};

	pub(super) struct SystemTrash;

	impl Trash for SystemTrash {
		type Handle = trash::TrashItem;

		fn list(&self) -> Result<Vec<Item<Self::Handle>>, String> {
			let listed = trash::os_limited::list().map_err(|err| err.to_string())?;
			Ok(
				listed
					.into_iter()
					.map(|item| Item {
						path: item.original_path(),
						time_deleted: item.time_deleted,
						handle: item,
					})
					.collect(),
			)
		}

		fn purge(&self, handle: Self::Handle) -> Result<(), String> {
			#[cfg(unix)]
			super::mounts::refuse(std::path::Path::new(&handle.id))?;
			trash::os_limited::purge_all([handle]).map_err(|err| err.to_string())
		}
	}
}

/// Deleting goes through a mount point and would empty what is mounted there.
#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))]
mod mounts {
	use std::ffi::OsString;
	use std::os::unix::ffi::OsStringExt;
	use std::path::{Path, PathBuf};

	/// Fails when something is mounted in the item of `info_file`, or that can't be told.
	pub(super) fn refuse(info_file: &Path) -> Result<(), String> {
		let folder = folder_of(info_file)?;
		let mounts = std::fs::read("/proc/self/mountinfo").map_err(|err| format!("the mounts can't be read ({err})"))?;
		if holds_mount(&mounts, &folder) {
			return Err("a drive or folder is mounted in it".to_owned());
		}
		Ok(())
	}

	/// Where the item is, as `purge_all` works it out; links resolved as in the mounts.
	fn folder_of(info_file: &Path) -> Result<PathBuf, String> {
		let trash = info_file.parent().and_then(Path::parent);
		let (Some(trash), Some(name)) = (trash, info_file.file_stem()) else {
			return Err(format!("{} is not a trash info file", info_file.display()));
		};
		let files = std::fs::canonicalize(trash.join("files")).map_err(|err| err.to_string())?;
		Ok(files.join(name))
	}

	/// Whether a mount point of `mountinfo` is `folder` or below it.
	fn holds_mount(mountinfo: &[u8], folder: &Path) -> bool {
		mountinfo
			.split(|byte| *byte == b'\n')
			.filter_map(|line| line.split(|byte| *byte == b' ').nth(4))
			.any(|point| PathBuf::from(OsString::from_vec(unescape(point))).starts_with(folder))
	}

	/// Mount points have space, tab, newline and backslash as `\` and three octal digits.
	fn unescape(field: &[u8]) -> Vec<u8> {
		let mut plain = Vec::with_capacity(field.len());
		let mut rest = field;
		while let Some((&byte, after)) = rest.split_first() {
			let escaped = after.get(..3).filter(|_| byte == b'\\').and_then(octal);
			plain.push(escaped.unwrap_or(byte));
			rest = match escaped {
				Some(_) => &after[3..],
				None => after,
			};
		}
		plain
	}

	fn octal(digits: &[u8]) -> Option<u8> {
		u8::from_str_radix(std::str::from_utf8(digits).ok()?, 8).ok()
	}

	#[cfg(test)]
	mod tests {
		use super::*;

		const MOUNTS: &[u8] = b"22 1 8:1 / / rw - ext4 /dev/a rw\n\
			40 22 8:2 / /bin/files/task\\040one/drive rw - ext4 /dev/b rw\n\
			41 22 8:3 / /bin/files/other-2 rw - ext4 /dev/c rw\n";

		#[test]
		fn only_a_mount_at_or_below_the_folder_counts() {
			assert!(holds_mount(MOUNTS, Path::new("/bin/files/task one")));
			assert!(holds_mount(MOUNTS, Path::new("/bin/files/other-2")));
			assert!(!holds_mount(MOUNTS, Path::new("/bin/files/other")));
			assert!(!holds_mount(MOUNTS, Path::new("/bin/files/task")));
		}

		#[test]
		fn escapes_are_read_back() {
			assert_eq!(unescape(br"a\040b\011c\012d\134e"), b"a b\tc\nd\\e");
			assert_eq!(unescape(br"end\04"), br"end\04");
		}
	}
}

#[cfg(test)]
mod tests {
	use std::cell::RefCell;

	use camino::Utf8PathBuf;

	use super::*;

	const THEN: i64 = 1_800_000_000;
	const LATER: i64 = THEN + KEEP_SECONDS + 60;
	const LONG_AFTER: i64 = LATER + MISSING_SECONDS;
	const FOLDER: &str = "/project/.worktrees/task";

	fn note(path: &str) -> Note {
		Note {
			path: path.into(),
			before: THEN,
			after: THEN + 1,
		}
	}

	fn item(path: &str, time_deleted: i64) -> Item<String> {
		Item {
			path: path.into(),
			time_deleted,
			handle: path.to_owned(),
		}
	}

	#[test]
	fn an_old_folder_goes_and_a_newer_one_stays() {
		let items = [item("/other", THEN), item(FOLDER, THEN)];
		assert_eq!(fate(&note(FOLDER), &items, LATER), Fate::Delete(1));
		let just_before = THEN + KEEP_SECONDS;
		assert_eq!(fate(&note(FOLDER), &items, just_before), Fate::Keep);
	}

	#[test]
	fn the_owners_own_file_from_the_same_place_is_not_deleted() {
		let theirs = [item(FOLDER, THEN + 60)];
		assert_eq!(fate(&note(FOLDER), &theirs, LATER), Fate::Keep);
		assert_eq!(fate(&note(FOLDER), &theirs, LONG_AFTER), Fate::Forget);
		let both = [item(FOLDER, THEN - 60), item(FOLDER, THEN)];
		assert_eq!(fate(&note(FOLDER), &both, LATER), Fate::Delete(1));
	}

	#[test]
	fn two_matches_delete_nothing() {
		let items = [item(FOLDER, THEN), item(FOLDER, THEN + 2)];
		assert_eq!(fate(&note(FOLDER), &items, LATER), Fate::Keep);
	}

	#[test]
	fn a_missing_folder_only_loses_its_note_much_later() {
		assert_eq!(fate::<String>(&note(FOLDER), &[], LATER), Fate::Keep);
		assert_eq!(fate::<String>(&note(FOLDER), &[], LONG_AFTER), Fate::Forget);
	}

	#[test]
	fn only_a_time_within_two_seconds_of_the_move_matches() {
		for (time, expected) in [
			(THEN - 3, Fate::Keep),
			(THEN - 2, Fate::Delete(0)),
			(THEN + 3, Fate::Delete(0)),
			(THEN + 4, Fate::Keep),
		] {
			assert_eq!(fate(&note(FOLDER), &[item(FOLDER, time)], LATER), expected, "{time}");
		}
	}

	/// What a look at `now` deletes by, if anything.
	fn looked(dir: &Utf8Path, now: i64) -> Option<i64> {
		let mut due_at = None;
		look(dir, now, |time| due_at = Some(time));
		due_at
	}

	#[test]
	fn a_look_deletes_only_by_a_look_well_before_it() {
		let temporary = tempfile::TempDir::new().unwrap();
		// Made by the first look, which refs alone can need.
		let dir = Utf8Path::from_path(temporary.path()).unwrap().join(DIR_NAME);
		assert_eq!(looked(&dir, THEN), None);
		assert_eq!(looked(&dir, THEN + LOOK_GAP_SECONDS - 1), None);
		assert_eq!(looked(&dir, THEN + LOOK_GAP_SECONDS), Some(THEN));
		// Another workspace, soon after, goes by the same time.
		assert_eq!(looked(&dir, THEN + LOOK_GAP_SECONDS + 1), Some(THEN));
		// A clock far ahead still goes by the last look, and once corrected starts over.
		let ahead = THEN + 10 * KEEP_SECONDS;
		assert_eq!(looked(&dir, ahead), Some(THEN + LOOK_GAP_SECONDS));
		assert_eq!(looked(&dir, LATER), None);
		assert_eq!(looked(&dir, LATER + 1), None);
		assert_eq!(looked(&dir, LATER + LOOK_GAP_SECONDS), Some(LATER));
		std::fs::write(dir.join(LAST_LOOK), "?").unwrap();
		assert_eq!(looked(&dir, LONG_AFTER), None);
	}

	#[test]
	fn an_item_without_a_time_and_a_note_from_the_future_delete_nothing() {
		let items = [item(FOLDER, THEN), item(FOLDER, -1)];
		assert_eq!(fate(&note(FOLDER), &items, LATER), Fate::Keep);
		assert_eq!(fate(&note(FOLDER), &items[..1], THEN - 60), Fate::Keep);
	}

	#[derive(Default)]
	struct StandIn {
		/// Where each item was and when it went.
		items: RefCell<Vec<(&'static str, i64)>>,
		is_unreadable: bool,
		stuck: Option<&'static str>,
		/// After a deletion the rest is restored, and other files take the places.
		is_replaced_after_purge: bool,
		purged: RefCell<Vec<String>>,
	}

	/// A trash with items that went at `THEN`.
	fn holding(paths: &[&'static str]) -> StandIn {
		let items = paths.iter().map(|path| (*path, THEN)).collect();
		StandIn {
			items: RefCell::new(items),
			..Default::default()
		}
	}

	impl Trash for StandIn {
		type Handle = String;

		fn list(&self) -> Result<Vec<Item<String>>, String> {
			if self.is_unreadable {
				return Err("unreadable".to_owned());
			}
			Ok(
				self
					.items
					.borrow()
					.iter()
					.map(|&(path, time)| item(path, time))
					.collect(),
			)
		}

		fn purge(&self, handle: String) -> Result<(), String> {
			if self.stuck == Some(handle.as_str()) {
				return Err("stuck".to_owned());
			}
			if self.is_replaced_after_purge {
				for (_, time) in self.items.borrow_mut().iter_mut() {
					*time = THEN + 60;
				}
			}
			self.purged.borrow_mut().push(handle);
			Ok(())
		}
	}

	fn noted(paths: &[&str]) -> (tempfile::TempDir, Utf8PathBuf) {
		let temporary = tempfile::TempDir::new().unwrap();
		let dir = Utf8Path::from_path(temporary.path()).unwrap().join(DIR_NAME);
		for path in paths {
			write_note(&dir, &note(path)).unwrap();
		}
		(temporary, dir)
	}

	fn left(dir: &Utf8Path) -> Vec<PathBuf> {
		let mut paths: Vec<PathBuf> = notes(dir).into_iter().map(|(_, note)| note.path).collect();
		paths.sort();
		paths
	}

	#[test]
	fn a_trash_that_cannot_be_read_keeps_every_note() {
		let (_temporary, dir) = noted(&["/a", "/b"]);
		let trash = StandIn {
			is_unreadable: true,
			..Default::default()
		};
		expire(&dir, &trash, LONG_AFTER);
		assert_eq!(left(&dir), [PathBuf::from("/a"), PathBuf::from("/b")]);
	}

	#[test]
	fn one_item_that_cannot_be_deleted_keeps_its_note_and_the_others_still_go() {
		let (_temporary, dir) = noted(&["/a", "/b", "/c"]);
		let trash = StandIn {
			stuck: Some("/b"),
			..holding(&["/a", "/b", "/c"])
		};
		expire(&dir, &trash, LATER);
		let mut purged = trash.purged.take();
		purged.sort();
		assert_eq!(purged, ["/a", "/c"]);
		assert_eq!(left(&dir), [PathBuf::from("/b")]);
	}

	#[test]
	fn an_unreadable_note_is_skipped_and_stays() {
		let (_temporary, dir) = noted(&["/a"]);
		let broken = dir.join("broken.json");
		std::fs::write(&broken, "{").unwrap();
		let trash = holding(&["/a"]);
		expire(&dir, &trash, LATER);
		assert_eq!(trash.purged.take(), ["/a"]);
		assert!(broken.exists() && left(&dir).is_empty());
	}

	#[test]
	fn what_changed_while_another_folder_was_deleted_is_not_deleted() {
		let (_temporary, dir) = noted(&["/a", "/b"]);
		let trash = StandIn {
			is_replaced_after_purge: true,
			..holding(&["/a", "/b"])
		};
		expire(&dir, &trash, LATER);
		assert_eq!(trash.purged.take().len(), 1);
		assert_eq!(left(&dir).len(), 1);
	}

	#[test]
	fn a_note_without_a_match_is_kept_for_30_days_more() {
		let (_temporary, dir) = noted(&["/a"]);
		expire(&dir, &holding(&[]), LATER);
		assert_eq!(left(&dir), [PathBuf::from("/a")]);
		expire(&dir, &holding(&[]), LONG_AFTER);
		assert!(left(&dir).is_empty());
	}
}
