//! A short list kept in a file of its own, which every window of the app reads.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::de::DeserializeOwned;
use serde::Serialize;

#[derive(Clone)]
pub(crate) struct KeptList {
	file: PathBuf,
	/// One change at a time.
	changing: Arc<Mutex<()>>,
}

impl KeptList {
	pub(crate) fn new(file: PathBuf) -> Self {
		Self {
			file,
			changing: Arc::default(),
		}
	}

	/// What is on the list. Nothing if it can't be read.
	pub(crate) fn read<T: DeserializeOwned>(&self) -> Vec<T> {
		self.read_file().unwrap_or_default()
	}

	pub(crate) fn change<T: Serialize + DeserializeOwned>(&self, how: impl FnOnce(&mut Vec<T>)) -> io::Result<()> {
		let _one_at_a_time = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
		let mut list = match self.read_file() {
			Ok(list) => list,
			// Damaged: put aside, so that nothing on it is lost for good.
			Err(err) if err.kind() == io::ErrorKind::InvalidData => {
				std::fs::rename(&self.file, self.file.with_extension("damaged"))?;
				Vec::new()
			}
			Err(err) => return Err(err),
		};
		how(&mut list);
		self.write(&list)
	}

	fn read_file<T: DeserializeOwned>(&self) -> io::Result<Vec<T>> {
		let text = match std::fs::read(&self.file) {
			Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
			text => text?,
		};
		serde_json::from_slice(&text).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
	}

	/// Replaces the file whole, so that no one reads half of it.
	fn write<T: Serialize>(&self, list: &[T]) -> io::Result<()> {
		let folder = self.file.parent().unwrap_or(Path::new("."));
		std::fs::create_dir_all(folder)?;
		let next = self.file.with_extension(format!("{}.tmp", std::process::id()));
		std::fs::write(&next, serde_json::to_vec_pretty(list)?)?;
		std::fs::rename(&next, &self.file)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_damaged_list_is_put_aside_and_not_overwritten() {
		let folder = tempfile::tempdir().unwrap();
		let file = folder.path().join("data/list.json");
		let list = KeptList::new(file.clone());
		assert!(list.read::<u32>().is_empty());
		list.change(|numbers: &mut Vec<u32>| numbers.push(1)).unwrap();
		assert_eq!(KeptList::new(file.clone()).read::<u32>(), [1], "another window");
		std::fs::write(&file, "[1, 2").unwrap();
		assert!(list.read::<u32>().is_empty());
		list.change(|numbers: &mut Vec<u32>| numbers.push(3)).unwrap();
		assert_eq!(list.read::<u32>(), [3]);
		let aside = std::fs::read_to_string(file.with_extension("damaged")).unwrap();
		assert_eq!(aside, "[1, 2");
	}
}
