//! What the Sessions page shows of a chat's past, read from its records alone
//! ([ADR 0187](../../../specs/decisions/0187-sessions-page.md)).

use moon_protocol::assistant::{RookEvent, RookEventKind};
use serde_json::Value;

use crate::goal::{Goal, GoalStatus};
use crate::inference::ToolCall;
use crate::overseer::cut;
use crate::sessions::SessionRecord;

/// A longer silence inside a turn is not work: an open card, or a sleeping PC.
const LONG_GAP_MS: i64 = 30 * 60 * 1000;
const TEXT_CHARS: usize = 80;
/// An error is shown to the owner in full enough to act on.
const FAILURE_CHARS: usize = 600;
const MAX_COMMITS: usize = 5;
const MAX_EVENTS: usize = 8;

const EDIT_TOOLS: [&str; 5] = ["write_file", "edit_file", "Edit", "Write", "MultiEdit"];
const SHELL_TOOLS: [&str; 2] = ["bash", "Bash"];
const QUESTION_TOOL: &str = "ask_user";

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Progress {
	pub worked_ms: i64,
	/// Stalls that have ended. One that lasts is counted from `stalled_since_ms`.
	pub stalled_ms: i64,
	pub stalled_since_ms: Option<i64>,
	pub changed_at_ms: Option<i64>,
	/// What the last change was: files or a commit.
	pub change: String,
	/// Every file the chat changed, as it named them, latest last.
	pub files: Vec<String>,
	/// `sha subject`, newest last, as git printed them.
	pub commits: Vec<String>,
	pub pull_request: Option<String>,
	pub events: Vec<RookEvent>,
	pub goal: Option<Goal>,
	/// When the goal's text or status last changed.
	pub goal_since_ms: Option<i64>,
	/// The error of the last turn that failed.
	pub failure: Option<String>,
}

// What a call may turn out to have done, known once its result is in.
enum Pending {
	Edit(String),
	Commit,
	PullRequest,
}

#[derive(Default)]
struct Scan {
	progress: Progress,
	calls: Vec<(String, Pending)>,
	/// The turn has not ended.
	is_open: bool,
	stall_from: Option<i64>,
	previous_ms: i64,
}

impl Scan {
	fn event(&mut self, at_ms: i64, kind: RookEventKind, text: &str) {
		self.progress.events.push(RookEvent {
			at_ms,
			kind,
			text: cut(text, TEXT_CHARS),
		});
		let older = self.progress.events.len().saturating_sub(MAX_EVENTS);
		self.progress.events.drain(..older);
	}

	fn changed(&mut self, at_ms: i64, what: &str) {
		self.progress.changed_at_ms = Some(at_ms);
		self.progress.change = cut(what, TEXT_CHARS);
	}

	fn changed_files(&mut self, at_ms: i64, files: &[String]) {
		self.changed(at_ms, &files.join(", "));
		self.progress.files.retain(|known| !files.contains(known));
		self.progress.files.extend_from_slice(files);
	}

	fn work(&mut self, at_ms: i64) {
		let gap = at_ms - self.previous_ms;
		if self.is_open && (0..=LONG_GAP_MS).contains(&gap) {
			self.progress.worked_ms += gap;
		}
	}

	fn end_stall(&mut self, at_ms: i64) {
		if let Some(from) = self.stall_from.take() {
			self.progress.stalled_ms += (at_ms - from).max(0);
		}
	}

	fn user(&mut self, at_ms: i64) {
		// A turn that was cut off stood still until now.
		let was_cut = self.is_open && at_ms - self.previous_ms > LONG_GAP_MS;
		if was_cut {
			self.stall_from.get_or_insert(self.previous_ms);
		}
		self.work(at_ms);
		self.end_stall(at_ms);
		self.is_open = true;
	}

	fn assistant(&mut self, at_ms: i64, tool_calls: &[ToolCall]) {
		self.work(at_ms);
		self.end_stall(at_ms);
		self.is_open = !tool_calls.is_empty();
		for call in tool_calls {
			if let Some(pending) = pending_of(&call.function.name, &call.function.arguments) {
				self.calls.push((call.id.clone(), pending));
			}
		}
	}

	fn result(&mut self, at_ms: i64, call_id: &str, tool: &str, content: &str) {
		// The wait for an answer is the owner's time, not work.
		if tool != QUESTION_TOOL {
			self.work(at_ms);
		}
		let Some(index) = self.calls.iter().position(|(id, _)| id == call_id) else {
			return;
		};
		match self.calls.remove(index).1 {
			Pending::Edit(path) if !is_error(content) => self.changed_files(at_ms, &[path]),
			Pending::Edit(_) => {}
			Pending::Commit => {
				for commit in commits_in(&output_of(content)) {
					self.changed(at_ms, &format!("commit {commit}"));
					self.event(at_ms, RookEventKind::Commit, &commit);
					self.progress.commits.push(cut(&commit, TEXT_CHARS));
				}
				let older = self.progress.commits.len().saturating_sub(MAX_COMMITS);
				self.progress.commits.drain(..older);
			}
			Pending::PullRequest => {
				if let Some(url) = pull_request_in(&output_of(content)) {
					self.event(at_ms, RookEventKind::PullRequest, &url);
					self.progress.pull_request = Some(url);
				}
			}
		}
	}

	fn goal(&mut self, at_ms: i64, goal: Option<&Goal>) {
		let before = self.progress.goal.as_ref().map(|goal| (goal.text.clone(), goal.status));
		self.progress.goal = goal.cloned();
		let Some(goal) = goal else {
			return;
		};
		if before.as_ref() == Some(&(goal.text.clone(), goal.status)) {
			return;
		}
		self.progress.goal_since_ms = Some(at_ms);
		match goal.status {
			GoalStatus::Stuck => {
				self.stall_from.get_or_insert(at_ms);
			}
			_ => self.end_stall(at_ms),
		}
		let said = match goal.status {
			GoalStatus::Active => format!("goal: {}", goal.text),
			GoalStatus::Paused => format!("goal paused: {}", goal.text),
			GoalStatus::Blocked => format!("blocked: {}", goal.note),
			GoalStatus::Stuck => format!("stuck: {}", goal.note),
			GoalStatus::Done => format!("done: {}", goal.text),
		};
		self.event(at_ms, RookEventKind::Goal, &said);
	}

	fn record(&mut self, record: &SessionRecord, at_ms: i64) {
		match record {
			SessionRecord::User { .. } => self.user(at_ms),
			SessionRecord::Assistant { tool_calls, .. } => self.assistant(at_ms, tool_calls),
			SessionRecord::Tool {
				tool_call_id,
				tool_name,
				content,
				..
			} => self.result(at_ms, tool_call_id, tool_name, content),
			SessionRecord::Error { message } => {
				self.work(at_ms);
				self.is_open = false;
				self.stall_from.get_or_insert(at_ms);
				self.progress.failure = Some(cut(message, FAILURE_CHARS));
				self.event(at_ms, RookEventKind::Failure, message);
			}
			SessionRecord::TurnDiff { files, .. } if !files.is_empty() => self.changed_files(at_ms, files),
			SessionRecord::Goal(goal) => return self.goal(at_ms, goal.as_ref()),
			_ => return,
		}
		self.previous_ms = at_ms;
	}
}

fn pending_of(tool: &str, arguments: &str) -> Option<Pending> {
	let args: Value = serde_json::from_str(arguments).ok()?;
	if EDIT_TOOLS.contains(&tool) {
		let path = args.get("path").or_else(|| args.get("file_path"))?.as_str()?;
		return Some(Pending::Edit(path.to_owned()));
	}
	if !SHELL_TOOLS.contains(&tool) {
		return None;
	}
	let command = args.get("command").or_else(|| args.get("cmd"))?.as_str()?;
	let opens_one = command.contains("gh pr create") || posts_a_pull_request(command);
	if opens_one {
		return Some(Pending::PullRequest);
	}
	command.contains("git commit").then_some(Pending::Commit)
}

/// A pull request a finished tool call opened.
pub(crate) struct Opened {
	pub url: String,
	/// The head branch, when the command spells one out.
	pub head: Option<String>,
}

/// Whether the call `tool` made with `arguments`, answered with `content`,
/// opened a pull request. The clean-up of work folders relies on it (ADR 0200).
pub(crate) fn opened_pull_request(tool: &str, arguments: &str, content: &str) -> Option<Opened> {
	if !matches!(pending_of(tool, arguments), Some(Pending::PullRequest)) || has_failed(content) {
		return None;
	}
	let url = pull_request_in(&output_of(content))?;
	let head = command_in(arguments).and_then(|command| head_named_in(&command));
	Some(Opened { url, head })
}

/// The command of a recorded shell call: `bash` records `cmd`, and other
/// agents' calls are recorded the same way.
pub(crate) fn command_in(arguments: &str) -> Option<String> {
	let args: Value = serde_json::from_str(arguments).ok()?;
	let command = args.get("command").or_else(|| args.get("cmd"))?.as_str()?;
	Some(command.to_owned())
}

/// A POST to the list of pull requests. Comments, reviews and merges go to paths below it.
fn posts_a_pull_request(command: &str) -> bool {
	command.split("forgejo-api POST").skip(1).any(|rest| {
		let path = rest.split_whitespace().next().unwrap_or_default();
		let path = path.trim_matches(['"', '\'']);
		let path = path.split('?').next().unwrap_or_default();
		path.trim_end_matches('/').ends_with("/pulls")
	})
}

/// The branch in `--head x`, `-H x` or `"head": "x"`. A value the shell works
/// out, such as `$BRANCH`, names nothing.
fn head_named_in(command: &str) -> Option<String> {
	let plain = command.replace('\\', "");
	let mut words = plain.split_whitespace();
	let flagged = loop {
		match words.next() {
			Some("--head" | "-H") => break words.next(),
			Some(word) if word.starts_with("--head=") => break word.strip_prefix("--head="),
			Some(_) => {}
			None => break None,
		}
	};
	let quoted = || {
		let (_, rest) = plain.split_once("\"head\"")?;
		let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
		rest.split_once('"').map(|(value, _)| value)
	};
	let value = flagged.or_else(quoted)?.trim_matches(['"', '\'']);
	let branch = value.rsplit(':').next()?;
	let is_name = |c: char| c.is_ascii_alphanumeric() || "._/-".contains(c);
	(!branch.is_empty() && branch.chars().all(is_name)).then(|| branch.to_owned())
}

/// Whether the result says the command did not go through.
fn has_failed(content: &str) -> bool {
	if is_error(content) || content.starts_with("Exit code ") {
		return true;
	}
	let value = serde_json::from_str::<Value>(content).ok();
	let exit = value.as_ref().and_then(|value| value.get("exit_code")?.as_i64());
	exit.is_some_and(|code| code != 0)
}

fn is_error(content: &str) -> bool {
	matches!(
		serde_json::from_str::<Value>(content),
		Ok(Value::Object(map)) if map.len() == 1 && map.contains_key("error")
	)
}

// Rook's shell answers with JSON that holds the output; others answer with it.
fn output_of(content: &str) -> String {
	let stdout = serde_json::from_str::<Value>(content)
		.ok()
		.and_then(|value| value.get("stdout").and_then(Value::as_str).map(str::to_owned));
	stdout.unwrap_or_else(|| content.to_owned())
}

// The line git prints for a new commit: `[branch abc1234] subject`.
fn commit_in(line: &str) -> Option<String> {
	let (inside, subject) = line.strip_prefix('[')?.split_once("] ")?;
	let sha = inside.split_whitespace().last()?;
	let is_sha = sha.len() >= 7 && sha.chars().all(|c| c.is_ascii_hexdigit());
	is_sha.then(|| format!("{sha} {subject}"))
}

fn commits_in(output: &str) -> Vec<String> {
	output.lines().filter_map(commit_in).collect()
}

fn is_pull_request(url: &str) -> bool {
	let Some((start, number)) = url.rsplit_once('/') else {
		return false;
	};
	let is_number = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
	is_number && (start.ends_with("/pull") || start.ends_with("/pulls")) && !start.contains("/api/")
}

/// The pull request a result is about. Its description may link others, and a
/// forge lists `body` before `html_url`.
fn pull_request_in(output: &str) -> Option<String> {
	let first = serde_json::Deserializer::from_str(output.trim_start())
		.into_iter::<Value>()
		.next();
	let own = first.and_then(|value| value.ok()?.get("html_url")?.as_str().map(str::to_owned));
	own.filter(|url| is_pull_request(url)).or_else(|| last_link_in(output))
}

fn last_link_in(output: &str) -> Option<String> {
	output
		.split(|c: char| c.is_whitespace() || "\"'<>()[]{},".contains(c))
		.rfind(|word| word.starts_with("http") && is_pull_request(word))
		.map(str::to_owned)
}

/// Reads a chat's records, each with the time it was written.
pub fn progress(records: &[SessionRecord], timestamps: &[i64]) -> Progress {
	let mut scan = Scan {
		previous_ms: timestamps.first().copied().unwrap_or_default(),
		..Scan::default()
	};
	for (record, at_ms) in records.iter().zip(timestamps) {
		scan.record(record, *at_ms);
	}
	// A stall that lasts, or a turn that never ended.
	let since = scan.stall_from.or_else(|| scan.is_open.then_some(scan.previous_ms));
	scan.progress.stalled_since_ms = since;
	scan.progress
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::inference::FunctionCall;
	use serde_json::json;

	const MINUTE: i64 = 60_000;

	fn user() -> SessionRecord {
		SessionRecord::User {
			text: "go".into(),
			images: Vec::new(),
			from_coordinator: false,
		}
	}

	fn assistant(calls: &[(&str, &str, Value)]) -> SessionRecord {
		let tool_calls = calls
			.iter()
			.map(|(id, name, args)| ToolCall {
				id: (*id).into(),
				kind: "function".into(),
				function: FunctionCall {
					name: (*name).into(),
					arguments: args.to_string(),
				},
				extra_content: None,
			})
			.collect();
		SessionRecord::Assistant {
			content: None,
			thinking: None,
			thinking_blocks: Vec::new(),
			tool_calls,
			model: None,
			stop_reason: None,
		}
	}

	fn result(id: &str, name: &str, content: Value) -> SessionRecord {
		SessionRecord::Tool {
			tool_call_id: id.into(),
			tool_name: name.into(),
			content: content.to_string(),
			duration_ms: None,
			images: Vec::new(),
		}
	}

	#[test]
	fn a_pull_request_that_links_another_is_still_the_one_opened() {
		let own = "https://forge.example/o/r/pulls/8";
		let other = "https://forge.example/o/r/pulls/3";
		// In the order Forgejo sends the fields.
		let reply = json!({
			"id": 11, "url": own, "number": 8, "title": "t",
			"body": format!("Follows {other}"),
			"html_url": own, "diff_url": format!("{own}.diff"),
		});
		let reply = serde_json::to_string(&reply).unwrap();
		assert!(reply.find(other) < reply.find("html_url"));
		let opened = |printed: &str| {
			let content = json!({ "exit_code": 0, "stdout": printed }).to_string();
			let arguments = json!({ "command": "forgejo-api POST repos/o/r/pulls -" }).to_string();
			opened_pull_request("bash", &arguments, &content).map(|opened| opened.url)
		};
		assert_eq!(opened(&reply).as_deref(), Some(own));
		assert_eq!(opened(&format!("{reply}\nHTTP 201")).as_deref(), Some(own));
		// Through a script that prints the number and the address.
		assert_eq!(opened(&format!("8 {own}\n")).as_deref(), Some(own));
		assert_eq!(opened(&format!("see {other}\ncreated {own}\n")).as_deref(), Some(own));
	}

	#[test]
	fn work_is_counted_and_a_failed_turn_stalls_until_the_next_message() {
		let records = [
			user(),
			assistant(&[]),
			user(),
			SessionRecord::Error {
				message: "limit".into(),
			},
			user(),
			assistant(&[]),
		];
		let times = [0, 2, 10, 11, 71, 72].map(|minute| minute * MINUTE);
		let progress = progress(&records, &times);
		assert_eq!(progress.worked_ms, 4 * MINUTE);
		assert_eq!(progress.stalled_ms, 60 * MINUTE);
		assert_eq!(progress.stalled_since_ms, None);
	}

	#[test]
	fn every_changed_file_is_kept_once_and_a_failed_edit_is_none() {
		let records = [
			assistant(&[
				("1", "edit_file", json!({ "path": "a.rs" })),
				("2", "Write", json!({ "file_path": "/p/b.rs" })),
				("3", "edit_file", json!({ "path": "c.rs" })),
			]),
			result("1", "edit_file", json!("ok")),
			result("2", "Write", json!("ok")),
			result("3", "edit_file", json!({ "error": "no match" })),
			SessionRecord::TurnDiff {
				files: vec!["a.rs".into(), "d.rs".into()],
				diff: String::new(),
			},
		];
		let progress = progress(&records, &[0, 1, 2, 3, 4]);
		assert_eq!(progress.files, ["/p/b.rs", "a.rs", "d.rs"]);
		assert_eq!(progress.change, "a.rs, d.rs");
	}

	#[test]
	fn the_wait_for_an_answer_is_not_work() {
		let records = [
			user(),
			assistant(&[("q", "ask_user", json!({}))]),
			result("q", "ask_user", json!({})),
		];
		let progress = progress(&records, &[0, MINUTE, 20 * MINUTE]);
		assert_eq!(progress.worked_ms, MINUTE);
		assert_eq!(progress.stalled_since_ms, Some(20 * MINUTE));
	}

	#[test]
	fn commits_and_a_pull_request_are_read_from_what_git_and_the_host_printed() {
		let records = [
			user(),
			assistant(&[
				("a", "bash", json!({"command":"git commit -m x"})),
				("b", "bash", json!({"command":"forgejo-api POST repos/o/r/pulls -"})),
				("c", "write_file", json!({"path":"src/a.rs"})),
			]),
			result(
				"a",
				"bash",
				json!({"stdout":"[feat/x 1a2b3c4d] Add the page\n 1 file changed"}),
			),
			result(
				"b",
				"bash",
				json!({"stdout":"{\"url\":\"https://host/api/v1/repos/o/r/pulls/7\",\"html_url\":\"https://host/o/r/pulls/7\"}"}),
			),
			result("c", "write_file", json!({"error":"refused"})),
		];
		let progress = progress(&records, &[0, 1, 2, 3, 4]);
		assert_eq!(progress.commits, ["1a2b3c4d Add the page"]);
		assert_eq!(progress.pull_request.as_deref(), Some("https://host/o/r/pulls/7"));
		assert_eq!(progress.change, "commit 1a2b3c4d Add the page");
		assert_eq!(progress.changed_at_ms, Some(2));
		assert_eq!(progress.events.len(), 2);
	}

	#[test]
	fn a_goal_keeps_the_time_its_status_or_text_changed() {
		let mut goal = Goal::new("ship");
		let set = SessionRecord::Goal(Some(goal.clone()));
		goal.rest(GoalStatus::Blocked, "no key");
		let blocked = SessionRecord::Goal(Some(goal.clone()));
		goal.rest(GoalStatus::Blocked, "still no key");
		let noted = SessionRecord::Goal(Some(goal));
		let progress = progress(&[set, blocked, noted], &[1, 5, 9]);
		assert_eq!(progress.goal_since_ms, Some(5));
	}

	#[test]
	fn the_last_failure_is_kept() {
		let failed = |message: &str| SessionRecord::Error {
			message: message.into(),
		};
		let records = [user(), failed("first"), user(), failed("limit")];
		let progress = progress(&records, &[0, 1, 2, 3]);
		assert_eq!(progress.failure.as_deref(), Some("limit"));
	}

	#[test]
	fn a_stuck_goal_stalls_and_is_logged_once() {
		let mut goal = Goal::new("ship");
		let set = SessionRecord::Goal(Some(goal.clone()));
		goal.rest(GoalStatus::Stuck, "nothing changed");
		let stuck = SessionRecord::Goal(Some(goal.clone()));
		let again = SessionRecord::Goal(Some(goal));
		let progress = progress(&[set, stuck, again], &[1, 5, 9]);
		assert_eq!(progress.stalled_since_ms, Some(5));
		assert_eq!(progress.events.len(), 2);
		assert_eq!(progress.goal.map(|goal| goal.status), Some(GoalStatus::Stuck));
	}

	fn opened(command: &str, content: Value) -> Option<(String, Option<String>)> {
		let args = json!({ "command": command }).to_string();
		opened_pull_request("bash", &args, &content.to_string()).map(|opened| (opened.url, opened.head))
	}

	#[test]
	fn only_a_call_that_went_through_and_made_a_pull_request_opened_one() {
		let url = "https://host/o/r/pulls/7";
		let printed = json!({ "stdout": url, "exit_code": 0 });
		let create = "forgejo-api POST repos/o/r/pulls -";
		assert_eq!(opened(create, printed.clone()), Some((url.to_owned(), None)));
		assert_eq!(
			opened(create, json!({ "stdout": url, "exit_code": 1 })),
			None,
			"it failed"
		);
		assert_eq!(opened(create, json!({ "error": url })), None, "it did not run");
		assert_eq!(
			opened(create, json!({ "stdout": "conflict", "exit_code": 0 })),
			None,
			"no URL"
		);
		for other in [
			"forgejo-api POST repos/o/r/pulls/7/reviews -",
			"forgejo-api POST repos/o/r/pulls/7/merge -",
			"forgejo-api GET repos/o/r/pulls",
			"git commit -m x",
		] {
			assert_eq!(opened(other, printed.clone()), None, "{other}");
		}
		let args = json!({ "command": "gh pr create" }).to_string();
		assert!(opened_pull_request("bash", &args, "Exit code 1\nhttps://host/o/r/pull/5").is_none());
		assert!(opened_pull_request("bash", &args, "https://host/o/r/pull/5").is_some());
	}

	#[test]
	fn the_head_branch_is_read_when_the_command_spells_it_out() {
		for (command, head) in [
			("gh pr create --head moon/x --base main", Some("moon/x")),
			("gh pr create --head=me:moon/x", Some("moon/x")),
			("gh pr create -H moon/x", Some("moon/x")),
			(
				r#"echo '{"head":"moon/x"}' | forgejo-api POST repos/o/r/pulls -"#,
				Some("moon/x"),
			),
			(
				r#"echo "{\"head\": \"moon/x\"}" | forgejo-api POST repos/o/r/pulls -"#,
				Some("moon/x"),
			),
			(r#"gh pr create --head "$BRANCH""#, None),
			("gh pr create --fill", None),
		] {
			assert_eq!(head_named_in(command).as_deref(), head, "{command}");
		}
	}
}
