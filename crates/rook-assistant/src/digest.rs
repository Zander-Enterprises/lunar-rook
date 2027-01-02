// A session's replay boiled down to what Canopy needs to route work, so a
// watching model pays for a few hundred tokens rather than the transcript.
use anyhow::{bail, Result};
use moon_coder::CoderEvent;
use moon_protocol::assistant::{RookCall, RookDigest};
use serde_json::Value;

pub const ASK_CHARS: usize = 200;
pub const ANSWER_CHARS: usize = 400;
pub const TARGET_CHARS: usize = 80;
pub const ERROR_CHARS: usize = 160;
pub const MAX_CALLS: usize = 12;
pub const MAX_FILES: usize = 12;
pub const MAX_ERRORS: usize = 3;
pub const DETAIL_CHARS: usize = 6000;
pub const GRAPH_CHARS: usize = 4000;
pub const MAP_CHARS: usize = 12000;
pub const NAME_CHARS: usize = 40;

const EDIT_TOOLS: [&str; 5] = ["write_file", "edit_file", "Edit", "Write", "MultiEdit"];
const QUESTION_TOOL: &str = "ask_user";
// Argument names that say what a call acts on, most telling first.
const TARGET_KEYS: [&str; 8] = [
	"path",
	"file_path",
	"command",
	"pattern",
	"query",
	"name",
	"url",
	"folder",
];

use moon_coder::overseer::cut;

fn target_of(args: &Value) -> String {
	let target = TARGET_KEYS
		.iter()
		.find_map(|key| args.get(key).and_then(Value::as_str))
		.unwrap_or_default();
	cut(target, TARGET_CHARS)
}

fn last_ask(events: &[CoderEvent]) -> Option<&str> {
	events.iter().rev().find_map(|event| match event {
		CoderEvent::UserMessage { text, .. } if !text.trim().is_empty() => Some(text.as_str()),
		_ => None,
	})
}

fn last_answer(events: &[CoderEvent]) -> Option<&str> {
	events.iter().rev().find_map(|event| match event {
		CoderEvent::AssistantMessageEnd { text, .. } if !text.trim().is_empty() => Some(text.as_str()),
		_ => None,
	})
}

// A card waits while its call has no result after it. The gate's own
// cards (commands, writes) are approvals; an agent's own are questions.
fn waiting_kind(events: &[CoderEvent]) -> Option<String> {
	let mut open: Vec<&str> = Vec::new();
	for event in events {
		match event {
			CoderEvent::ToolCall { id, name, .. } if name == QUESTION_TOOL => open.push(id),
			CoderEvent::ToolResult { id, .. } => open.retain(|asked| asked != id),
			_ => {}
		}
	}
	let newest = open.last()?;
	let kind = if newest.starts_with("host-command:") {
		"approval"
	} else {
		"question"
	};
	Some(kind.to_owned())
}

fn failed_calls(events: &[CoderEvent]) -> Vec<&str> {
	events
		.iter()
		.filter_map(|event| match event {
			CoderEvent::ToolResult { id, is_error: true, .. } => Some(id.as_str()),
			_ => None,
		})
		.collect()
}

// The same tool on the same target is one entry with a count, ordered by
// its latest use.
fn collapse_calls(events: &[CoderEvent]) -> (Vec<RookCall>, u32) {
	let failed = failed_calls(events);
	let mut calls: Vec<RookCall> = Vec::new();
	for event in events {
		let CoderEvent::ToolCall { id, name, args, .. } = event else {
			continue;
		};
		if name == QUESTION_TOOL {
			continue;
		}
		let (name, target) = (cut(name, NAME_CHARS), target_of(args));
		let failed = failed.contains(&id.as_str());
		match calls.iter().position(|call| call.name == name && call.target == target) {
			Some(index) => {
				let mut call = calls.remove(index);
				call.id.clone_from(id);
				call.count += 1;
				call.failed = failed;
				calls.push(call);
			}
			None => calls.push(RookCall {
				id: id.clone(),
				name,
				target,
				count: 1,
				failed,
			}),
		}
	}
	let earlier = calls.len().saturating_sub(MAX_CALLS);
	calls.drain(..earlier);
	(calls, earlier as u32)
}

fn changed_files(events: &[CoderEvent]) -> Vec<String> {
	let mut files: Vec<String> = Vec::new();
	let mut add = |path: &str| {
		let path = cut(path, TARGET_CHARS);
		if !path.is_empty() && !files.contains(&path) {
			files.push(path);
		}
	};
	for event in events {
		match event {
			CoderEvent::TurnDiff { files, .. } => files.iter().for_each(|path| add(path)),
			CoderEvent::ToolCall { name, args, .. } if EDIT_TOOLS.contains(&name.as_str()) => {
				for key in ["path", "file_path"] {
					if let Some(path) = args.get(key).and_then(Value::as_str) {
						add(path);
					}
				}
			}
			_ => {}
		}
	}
	files
}

fn recent_errors(events: &[CoderEvent]) -> Vec<String> {
	let mut errors: Vec<String> = events
		.iter()
		.filter_map(|event| match event {
			CoderEvent::Error { message } => Some(cut(message, ERROR_CHARS)),
			_ => None,
		})
		.collect();
	let older = errors.len().saturating_sub(MAX_ERRORS);
	errors.drain(..older);
	errors
}

pub fn digest(events: &[CoderEvent]) -> RookDigest {
	let (calls, earlier_calls) = collapse_calls(events);
	let mut files = changed_files(events);
	let files_changed_more = files.len().saturating_sub(MAX_FILES) as u32;
	files.truncate(MAX_FILES);
	RookDigest {
		ask: cut(last_ask(events).unwrap_or_default(), ASK_CHARS),
		answer: cut(last_answer(events).unwrap_or_default(), ANSWER_CHARS),
		calls,
		earlier_calls,
		files_changed: files,
		files_changed_more,
		waiting: waiting_kind(events),
		errors: recent_errors(events),
	}
}

/// Keeps line breaks, unlike [`cut`], and marks where it stopped.
pub fn cut_block(text: &str, max: usize) -> String {
	if text.chars().count() <= max {
		return text.to_owned();
	}
	let mut short: String = text.chars().take(max).collect();
	short.push_str("\n[cut]");
	short
}

fn call_text(events: &[CoderEvent], call: &str) -> Option<String> {
	let (name, args) = events.iter().find_map(|event| match event {
		CoderEvent::ToolCall { id, name, args, .. } if id == call => Some((name, args)),
		_ => None,
	})?;
	let result = events.iter().find_map(|event| match event {
		CoderEvent::ToolResult { id, result, .. } if id == call => Some(result),
		_ => None,
	});
	let result = match result {
		Some(Value::String(text)) => text.clone(),
		Some(other) => other.to_string(),
		None => "(no result yet)".to_owned(),
	};
	Some(format!("{name} {args}\n---\n{result}"))
}

/// The whole text of one message or call, up to [`DETAIL_CHARS`].
pub fn detail(events: &[CoderEvent], item: &str) -> Result<String> {
	let text = match item {
		"ask" => last_ask(events).map(str::to_owned),
		"answer" => last_answer(events).map(str::to_owned),
		call => call_text(events, call),
	};
	match text {
		Some(text) => Ok(cut_block(&text, DETAIL_CHARS)),
		None => bail!("Nothing called `{item}` in the recent history of this session"),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use moon_coder::overseer::sessions_json;
	use moon_protocol::assistant::{RookFacts, RookGoal, RookSession, RookState, RookWorkspace};
	use serde_json::json;

	fn user(text: &str) -> CoderEvent {
		CoderEvent::UserMessage {
			id: "u".into(),
			text: text.into(),
			images: vec![],
			queued: false,
			from_coordinator: false,
			created_at_ms: None,
		}
	}

	fn answer(text: &str) -> CoderEvent {
		CoderEvent::AssistantMessageEnd {
			id: "a".into(),
			text: text.into(),
			thinking: None,
			created_at_ms: None,
		}
	}

	fn call(id: &str, name: &str, args: Value) -> CoderEvent {
		CoderEvent::ToolCall {
			id: id.into(),
			name: name.into(),
			args,
			started_at_ms: None,
		}
	}

	fn result(id: &str, text: &str, is_error: bool) -> CoderEvent {
		CoderEvent::ToolResult {
			id: id.into(),
			result: json!(text),
			is_error,
			duration_ms: None,
		}
	}

	#[test]
	fn repeated_calls_collapse_and_content_never_enters_the_digest() {
		let secret = "x".repeat(50_000);
		let events = vec![
			user("fix the login redirect"),
			call("1", "read_file", json!({"path":"src/login.rs"})),
			result("1", &secret, false),
			call("2", "read_file", json!({"path":"src/login.rs"})),
			result("2", &secret, false),
			call(
				"3",
				"bash",
				json!({"command":"cargo test -p login --lib -- --nocapture\nsecond line"}),
			),
			result("3", "failed", true),
			call(
				"4",
				"edit_file",
				json!({"path":"src/login.rs","find":&secret,"replace":"y"}),
			),
			result("4", "ok", false),
			answer("Done."),
		];
		let digest = digest(&events);
		assert_eq!(digest.ask, "fix the login redirect");
		assert_eq!(digest.answer, "Done.");
		let names: Vec<_> = digest
			.calls
			.iter()
			.map(|c| (c.name.as_str(), c.count, c.failed))
			.collect();
		assert_eq!(
			names,
			[("read_file", 2, false), ("bash", 1, true), ("edit_file", 1, false)]
		);
		assert_eq!(digest.calls[0].id, "2");
		assert_eq!(
			digest.calls[1].target,
			"cargo test -p login --lib -- --nocapture second line"
		);
		assert_eq!(digest.files_changed, ["src/login.rs"]);
		assert_eq!(digest.waiting, None);
		assert!(serde_json::to_string(&digest).unwrap().len() < 1000);
	}

	// More of everything than a digest keeps, each text made of `filler`.
	fn crowded(filler: &str) -> Vec<CoderEvent> {
		let long = filler.repeat(5000);
		let mut events = vec![user(&long), answer(&long)];
		for index in 0..100 {
			events.push(call(
				&format!("c{index}"),
				"edit_file",
				json!({"path": format!("{index}/{long}")}),
			));
			events.push(CoderEvent::Error { message: long.clone() });
		}
		events
	}

	#[test]
	fn the_worst_case_digest_stays_under_its_budget() {
		let digest = digest(&crowded("word "));
		assert_eq!(digest.calls.len(), MAX_CALLS);
		assert_eq!(digest.earlier_calls, 100 - MAX_CALLS as u32);
		assert_eq!(digest.files_changed.len(), MAX_FILES);
		assert_eq!(digest.files_changed_more, 100 - MAX_FILES as u32);
		assert_eq!(digest.errors.len(), MAX_ERRORS);
		assert!(digest.ask.chars().count() <= ASK_CHARS);
		assert!(digest.answer.chars().count() <= ANSWER_CHARS);
		assert!(digest.errors.iter().all(|e| e.chars().count() <= ERROR_CHARS));
		let size = serde_json::to_string(&digest).unwrap().len();
		assert!(size < 6000, "digest was {size} bytes");
	}

	// The whole of what `session_digest` answers (ADR 0208).
	fn told(digest: RookDigest, filler: &str) -> String {
		let long = filler.repeat(5000);
		let facts = RookFacts {
			state: RookState::WaitingForOwner,
			goal: Some(RookGoal {
				text: long.clone(),
				status: "blocked".into(),
				note: long.clone(),
			}),
			commits: vec![long.clone(); 20],
			pull_request: Some(long.clone()),
			waiting_for: vec![long.clone(); 20],
			stalled_since_ms: Some(0),
			stalled_ms: i64::MAX,
			..RookFacts::default()
		};
		let session = RookSession {
			id: "i".repeat(64),
			title: long.clone(),
			project: long,
			digest: Some(digest),
			running: false,
			failed: false,
			interrupted: false,
			archived: false,
			updated_at_ms: 1,
			facts: Some(facts),
		};
		let workspace = RookWorkspace {
			id: "w".into(),
			name: "Work".into(),
			error: None,
			unanswered: false,
			sessions: vec![session],
			text: None,
			projects: Vec::new(),
			pull_requests: Vec::new(),
		};
		sessions_json(&[workspace], i64::MAX).to_string()
	}

	#[test]
	fn the_worst_case_of_a_whole_session_digest_stays_under_its_budget() {
		// Wide characters, ones JSON escapes, and ones that are dropped.
		for filler in ["\u{1f980}", "\"", "\\", "\u{1}"] {
			let mut events = crowded(filler);
			for index in 0..MAX_CALLS {
				// Ids as long as providers make them, and the longest names and targets.
				events.push(call(
					&format!("{index:064}"),
					&format!("{index}{}", filler.repeat(NAME_CHARS * 2)),
					json!({"command": filler.repeat(TARGET_CHARS * 2)}),
				));
			}
			events.push(call("q", QUESTION_TOOL, json!({})));
			let size = told(digest(&events), filler).len();
			assert!(size < 21_000, "{filler:?}: {size} bytes");
		}
	}

	#[test]
	fn a_digest_says_that_a_card_waits_and_nothing_of_it() {
		let asked = json!({"questions":[{
			"id":"q1",
			"question":"Drop the users table?",
			"options":[{"id":"o1","label":"Obliterate"}],
		}]});
		let events = vec![user("tidy up"), call("q", QUESTION_TOOL, asked)];
		let told = told(digest(&events), "a");
		assert!(told.contains(r#""waiting":"question""#), "{told}");
		for secret in ["users table", "Obliterate"] {
			assert!(!told.contains(secret), "{told}");
		}
	}

	#[test]
	fn a_question_without_an_answer_means_waiting() {
		let asked = vec![call("q", QUESTION_TOOL, json!({"question":"Which?"}))];
		assert_eq!(digest(&asked).waiting.as_deref(), Some("question"));
		let gate = vec![call("host-command:bash:1", QUESTION_TOOL, json!({}))];
		assert_eq!(digest(&gate).waiting.as_deref(), Some("approval"));
		assert!(digest(&asked).calls.is_empty());
		let mut answered = asked;
		answered.push(result("q", "this one", false));
		assert_eq!(digest(&answered).waiting, None);
	}

	#[test]
	fn detail_returns_one_item_capped_and_rejects_unknown_ones() {
		let big = "y".repeat(DETAIL_CHARS * 3);
		let events = vec![
			user("ask"),
			call("1", "read_file", json!({"path":"a"})),
			result("1", &big, false),
			answer("final"),
		];
		assert_eq!(detail(&events, "ask").unwrap(), "ask");
		assert_eq!(detail(&events, "answer").unwrap(), "final");
		let text = detail(&events, "1").unwrap();
		assert!(text.starts_with("read_file "));
		assert!(text.chars().count() <= DETAIL_CHARS + "\n[cut]".len());
		assert!(text.ends_with("[cut]"));
		assert!(detail(&events, "nope").is_err());
	}
}
