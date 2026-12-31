//! Finds places that mention a name and that the index has no link for, such as
//! a call through a variable (ADR 0175).

use std::time::Duration;

use camino::Utf8PathBuf;
use moon_core::search::search_content;
use moon_protocol::search::{ContentSearchOptions, ContentSearchResult};
use serde_json::{json, Value};

use super::index::{limited, Index};

/// An agent waits this long for the text, after the index has answered.
const LONGEST: Duration = Duration::from_secs(3);
/// Enough to be left with some once the known places are taken out.
const MOST_HITS: usize = 400;

const NO_USE_FOUND: &str = "No use was found. This does not prove that nothing uses it.";
const CUT_SHORT: &str = "The name is mentioned in more places than were looked at, so uses can be missing.";
const NOT_SEARCHED: &str = "The project's text could not be searched, so `used_by` can miss uses.";

/// Searches the project's text for `name` as a whole word. `None` is a search
/// that failed or took too long.
pub(super) async fn mentions(root: &str, name: &str) -> Option<ContentSearchResult> {
	let root = Utf8PathBuf::from(root);
	let options = ContentSearchOptions {
		query: name.to_owned(),
		case_sensitive: true,
		whole_word: true,
		max_matches: MOST_HITS,
		..Default::default()
	};
	let searched = tokio::task::spawn_blocking(move || search_content(&root, &options));
	match tokio::time::timeout(LONGEST, searched).await {
		Ok(Ok(Ok(found))) => Some(found),
		failed => {
			tracing::warn!(?failed, "the text could not be searched for the code graph");
			None
		}
	}
}

/// Adds to `told` the places in the text that the index lacks, and says what
/// the answer can't rule out.
pub(super) fn add(told: &mut Value, index: &Index, name: &str, found: Option<ContentSearchResult>) {
	let Some(found) = found else {
		told["note"] = json!(NOT_SEARCHED);
		return;
	};
	let known = index.known(name);
	let places = found
		.hits
		.iter()
		.filter_map(|hit| known.unless_known(&hit.path, hit.line));
	let places = limited(places);
	// The search doesn't say that it stopped when one file filled it.
	if found.truncated || found.hits.len() >= MOST_HITS {
		told["note"] = json!(CUT_SHORT);
	} else if places.is_empty() && !has_use(told) {
		told["note"] = json!(NO_USE_FOUND);
	}
	told["possible_uses"] = json!(places);
}

fn has_use(told: &Value) -> bool {
	let mut matches = told["matches"].as_array().into_iter().flatten();
	matches.any(|found| found["used_by"].as_array().is_some_and(|users| !users.is_empty()))
}
