//! Joins the files that sessions changed through the code graph, so that
//! Canopy sees all work of a project at once (ADR 0196).

use std::collections::BTreeSet;

use moon_protocol::assistant::RookFacts;
use moon_protocol::coder_graph::ProjectGraph;
use moon_protocol::work_map::{SessionWork, SharedFiles, WorkMap};

use crate::overseer::cut;

pub(crate) const MOST_SESSIONS: usize = 10;
/// Canopy pays for every word of it.
const MOST_FILES: usize = 6;
const MOST_OTHERS: usize = 4;
const TEXT_CHARS: usize = 80;

/// What one session has changed.
pub(crate) struct Work {
	pub title: String,
	pub facts: RookFacts,
	/// Its branch, for one in a worktree.
	pub branch: Option<String>,
	/// Paths below the session's folder.
	pub files: BTreeSet<String>,
	/// Files that use those, by the graph.
	pub affected: BTreeSet<String>,
	/// Changed files that the graph doesn't know: new ones, or no code.
	pub unknown: usize,
}

impl Work {
	pub fn new(
		title: &str,
		facts: RookFacts,
		branch: Option<String>,
		files: BTreeSet<String>,
		graph: &ProjectGraph,
	) -> Work {
		let known: BTreeSet<&str> = graph.files.iter().map(String::as_str).collect();
		Work {
			title: title.to_owned(),
			facts,
			branch,
			affected: users_of(&files, graph),
			unknown: files.iter().filter(|file| !known.contains(file.as_str())).count(),
			files,
		}
	}
}

/// The files that use one of `files`, without those themselves.
fn users_of(files: &BTreeSet<String>, graph: &ProjectGraph) -> BTreeSet<String> {
	let file_at = |place: u32| graph.files.get(place as usize);
	let uses = graph
		.links
		.iter()
		.filter_map(|link| Some((file_at(link.from)?, file_at(link.to)?)));
	let users = uses.filter(|(user, used)| files.contains(*used) && !files.contains(*user));
	users.map(|(user, _)| user.clone()).collect()
}

/// The paths below `root`. What was changed elsewhere is no work on it.
pub(crate) fn below(root: &str, files: &[String]) -> BTreeSet<String> {
	let inside = files.iter().filter_map(|file| {
		let path = match file.starts_with('/') {
			true => file.strip_prefix(root.trim_end_matches('/'))?.strip_prefix('/')?,
			false => file.strip_prefix("./").unwrap_or(file),
		};
		(!path.is_empty() && !path.split('/').any(|part| part == "..")).then(|| path.to_owned())
	});
	inside.collect()
}

/// The other sessions that `shared` finds files for, with those files.
fn others<'a>(works: &'a [Work], own: &Work, shared: impl Fn(&'a Work) -> Vec<String>) -> Vec<SharedFiles> {
	let others = works.iter().filter(|other| other.facts.id != own.facts.id);
	let found = others.map(|other| SharedFiles {
		session: other.facts.id.clone(),
		files: shared(other),
	});
	found.filter(|found| !found.files.is_empty()).collect()
}

/// Joins what each session did with what the others did.
pub(crate) fn join(works: &[Work]) -> Vec<SessionWork> {
	let common = |one: &BTreeSet<String>, other: &BTreeSet<String>| one.intersection(other).cloned().collect();
	let joined = works.iter().map(|work| SessionWork {
		session: work.facts.id.clone(),
		title: work.title.clone(),
		status: work.facts.state,
		goal: work.facts.goal.as_ref().map(|goal| goal.text.clone()),
		branch: work.branch.clone(),
		changed: work.files.iter().cloned().collect(),
		affects: work.affected.iter().cloned().collect(),
		not_in_graph: work.unknown as u32,
		same_files_as: others(works, work, |other| common(&work.files, &other.files)),
		uses_changes_of: others(works, work, |other| common(&work.files, &other.affected)),
	});
	joined.collect()
}

fn few(files: &[String]) -> Vec<String> {
	let mut told: Vec<String> = files.iter().take(MOST_FILES).cloned().collect();
	if files.len() > MOST_FILES {
		told.push(format!("and {} more", files.len() - MOST_FILES));
	}
	told
}

fn few_others(others: &[SharedFiles]) -> Vec<SharedFiles> {
	let told = others.iter().take(MOST_OTHERS).map(|other| SharedFiles {
		session: other.session.clone(),
		files: few(&other.files),
	});
	let more = (others.len() > MOST_OTHERS).then(|| SharedFiles {
		session: format!("and {} more", others.len() - MOST_OTHERS),
		files: Vec::new(),
	});
	told.chain(more).collect()
}

/// The map for a model that reads it: long lists and texts are cut, and the
/// oldest sessions left out and counted until it is at most `most` bytes.
pub fn cut_short(mut map: WorkMap, most: usize) -> WorkMap {
	for work in &mut map.sessions {
		work.title = cut(&work.title, TEXT_CHARS);
		work.goal = work.goal.as_deref().map(|goal| cut(goal, TEXT_CHARS));
		work.changed = few(&work.changed);
		work.affects = few(&work.affects);
		work.same_files_as = few_others(&work.same_files_as);
		work.uses_changes_of = few_others(&work.uses_changes_of);
	}
	let is_long = |map: &WorkMap| serde_json::to_string(map).is_ok_and(|text| text.len() > most);
	while is_long(&map) && map.sessions.pop().is_some() {
		map.more_sessions += 1;
	}
	map
}

#[cfg(test)]
mod tests {
	use super::*;
	use moon_protocol::coder_graph::GraphLink;

	/// `page` uses `store`, which uses `disk`.
	fn graph() -> ProjectGraph {
		ProjectGraph {
			is_on: true,
			obstacle: None,
			files: ["page", "store", "disk"].map(String::from).to_vec(),
			links: vec![GraphLink { from: 0, to: 1 }, GraphLink { from: 1, to: 2 }],
		}
	}

	fn work(id: &str, files: &[&str]) -> Work {
		let facts = RookFacts {
			id: id.into(),
			..RookFacts::default()
		};
		let files = files.iter().map(|file| (*file).to_owned()).collect();
		Work::new(id, facts, None, files, &graph())
	}

	fn meets(session: &str, files: &[&str]) -> SharedFiles {
		SharedFiles {
			session: session.into(),
			files: files.iter().map(|file| (*file).to_owned()).collect(),
		}
	}

	#[test]
	fn a_session_affects_what_uses_its_files() {
		let told = join(&[work("a", &["store", "new"])]);
		assert_eq!(told[0].changed, ["new", "store"]);
		assert_eq!(told[0].affects, ["page"]);
		assert_eq!(told[0].not_in_graph, 1);
		assert_eq!(told[0].same_files_as, []);
		// Both changed: neither is merely affected.
		assert!(work("a", &["store", "page"]).affected.is_empty());
	}

	#[test]
	fn two_sessions_meet_in_one_file_or_through_the_graph() {
		let told = join(&[
			work("a", &["store"]),
			work("b", &["page"]),
			work("c", &["store", "disk"]),
		]);
		assert_eq!(told[0].same_files_as, [meets("c", &["store"])]);
		assert_eq!(told[2].same_files_as, [meets("a", &["store"])]);
		assert_eq!(told[1].uses_changes_of, [meets("a", &["page"]), meets("c", &["page"])]);
		// It goes one way: the store doesn't use the page.
		assert_eq!(told[2].uses_changes_of, []);
	}

	#[test]
	fn only_files_below_the_sessions_folder_count() {
		let files = ["/p/app/src/a.rs", "./b.rs", "c.rs", "/p/app2/d.rs", "../e.rs", "/p/app"].map(String::from);
		let found: Vec<String> = below("/p/app", &files).into_iter().collect();
		assert_eq!(found, ["b.rs", "c.rs", "src/a.rs"]);
	}

	#[test]
	fn a_model_is_told_how_much_was_left_out() {
		let many: Vec<String> = (0..9).map(|number| format!("f{number}")).collect();
		let many: Vec<&str> = many.iter().map(String::as_str).collect();
		let sessions = join(&["a", "b", "c", "d", "e", "f"].map(|id| work(id, &many)));
		let whole = WorkMap {
			sessions,
			..WorkMap::default()
		};
		let map = cut_short(whole.clone(), usize::MAX);
		let first = &map.sessions[0];
		assert_eq!(first.changed.len(), MOST_FILES + 1);
		assert_eq!(first.changed.last().unwrap(), "and 3 more");
		assert_eq!(first.same_files_as.len(), MOST_OTHERS + 1);
		assert_eq!(first.same_files_as.last().unwrap().session, "and 1 more");
		assert_eq!(first.same_files_as[0].files.last().unwrap(), "and 3 more");
		// Whole sessions go, the oldest first.
		let short = cut_short(whole.clone(), 1500);
		assert!(serde_json::to_string(&short).unwrap().len() <= 1500);
		assert_eq!(short.sessions[0].session, "a");
		assert_eq!(short.sessions.len() + short.more_sessions as usize, 6);
		assert_eq!(cut_short(whole, 10).more_sessions, 6);
	}
}
