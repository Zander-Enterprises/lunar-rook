//! Puts the skills that come with the app (ADR 0160) into the program.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn main() -> io::Result<()> {
	let folder = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it")).join("skills");
	println!("cargo::rerun-if-changed={}", folder.display());
	let mut files = BTreeMap::new();
	for entry in fs::read_dir(&folder)? {
		let entry = entry?;
		// Beside the skills are only the license and where they are from.
		if entry.file_type()?.is_dir() {
			collect(&entry.path(), &entry.file_name().to_string_lossy(), &mut files)?;
		}
	}

	let mut version = DefaultHasher::new();
	let mut list = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
	for (name, path) in &files {
		(name, fs::read(path)?).hash(&mut version);
		writeln!(list, "\t({name:?}, include_bytes!({path:?})),").expect("a string takes all");
	}
	writeln!(
		list,
		"];\n/// Another one for any change to them.\npub const VERSION: &str = \"{:016x}\";",
		version.finish()
	)
	.expect("a string takes all");
	let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets it"));
	fs::write(out.join("shipped_skills.rs"), list)
}

/// Every file below `folder`, by its path with `/` between the parts.
fn collect(folder: &Path, name: &str, files: &mut BTreeMap<String, PathBuf>) -> io::Result<()> {
	for entry in fs::read_dir(folder)? {
		let entry = entry?;
		let name = format!("{name}/{}", entry.file_name().to_string_lossy());
		if entry.file_type()?.is_dir() {
			collect(&entry.path(), &name, files)?;
		} else {
			files.insert(name, entry.path());
		}
	}
	Ok(())
}
