//! The skills that come with the app (ADR 0161), out of `skills/` of this
//! crate. `build.rs` lists them.

use std::collections::BTreeSet;

include!(concat!(env!("OUT_DIR"), "/shipped_skills.rs"));

pub fn names() -> BTreeSet<&'static str> {
	FILES.iter().filter_map(|(path, _)| path.split('/').next()).collect()
}

/// The files of one, by their paths in its folder.
pub fn files_of(name: &str) -> impl Iterator<Item = (&'static str, &'static [u8])> + '_ {
	FILES
		.iter()
		.filter_map(move |(path, text)| Some((path.strip_prefix(name)?.strip_prefix('/')?, *text)))
}
