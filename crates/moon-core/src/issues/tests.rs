use std::sync::{Arc, Mutex};

use super::*;
use crate::forge::testing::{answer, remote_on, serve, serve_with};

const DATE: &str = "date: Thu, 31 Dec 2026 12:00:00 GMT\r\n";

fn raw(number: u32, state: &str, labels: &[&str]) -> Value {
	json!({
		"number": number,
		"title": format!("Issue {number}"),
		"body": "",
		"state": state,
		"labels": labels.iter().map(|name| label(name)).collect::<Vec<_>>(),
		"milestone": null,
		"assignees": null,
		"comments": 2,
		"user": { "login": "maya" },
		"created_at": "2026-12-01T00:00:00Z",
		"updated_at": "2026-12-31T05:00:00-05:00",
		"closed_at": (state == "closed").then_some("2026-12-31T00:00:00Z"),
	})
}

/// Enough to tell ours apart.
fn id_of(name: &str) -> u64 {
	name.bytes().fold(7, |id, byte| id * 31 % 100_003 + u64::from(byte))
}

fn label(name: &str) -> Value {
	json!({ "id": id_of(name), "name": name, "color": "ff0000" })
}

fn page(rows: &[Value]) -> String {
	answer("200 OK", "", &Value::from(rows.to_vec()).to_string())
}

fn project(root: &str, kind: ForgeKind) -> Project {
	let mut remote = remote_on(root);
	remote.kind = kind;
	Project {
		shown: IssueRepo {
			id: "git.example.com/team/app".into(),
			name: "team/app".into(),
			folder_path: "/app".into(),
			error: None,
		},
		source: Ok(remote),
	}
}

fn column(state: &str, labels: &[&str]) -> IssueColumn {
	serde_json::from_value::<RawIssue>(raw(1, state, labels))
		.unwrap()
		.column()
}

fn time(text: &str) -> DateTime<Utc> {
	text.parse().unwrap()
}

// --- What an issue becomes ---

#[test]
fn a_status_label_gives_the_column_and_closing_wins() {
	assert_eq!(column("open", &["bug", "todo", "status/other"]), IssueColumn::Backlog);
	assert_eq!(column("open", &["bug", "status/todo"]), IssueColumn::Todo);
	assert_eq!(column("open", &["status/working"]), IssueColumn::Working);
	assert_eq!(column("open", &["status/needs-you"]), IssueColumn::NeedsYou);
	assert_eq!(column("closed", &["status/working"]), IssueColumn::Done);
	assert_eq!(
		column("open", &["status/todo", "status/working", "status/needs-you"]),
		IssueColumn::NeedsYou
	);
}

#[test]
fn a_row_leaves_out_the_status_label_and_gives_times_in_utc() {
	let issue: RawIssue = serde_json::from_value(raw(7, "open", &["bug", "status/todo"])).unwrap();
	let row = issue
		.into_issue("git.example.com/team/app", &remote_on("https://git.example.com/git"))
		.row;
	assert_eq!(row.url, "https://git.example.com/git/team/app/issues/7");
	assert_eq!(row.updated_at, "2026-12-31T10:00:00Z");
	let labels: Vec<_> = row.labels.iter().map(|label| label.name.as_str()).collect();
	assert_eq!(labels, ["bug"]);
	assert_eq!(row.key(), "git.example.com/team/app#7");
}

#[test]
fn an_issue_names_what_it_depends_on() {
	let found = |body: &str| depends_on(body, "git.example.com/git/team/app", "team/app");
	let app = |number: u32| format!("git.example.com/git/team/app#{number}");
	assert_eq!(
		found("## What\nSee #1.\n\n## Depends on\n\n- #2, #3\n- other/site#4 and #2\n\n## Notes\n#5"),
		[app(2), app(3), "git.example.com/git/other/site#4".to_owned()]
	);
	assert_eq!(found("#106 first.\nDepends on: #7\nAlso #8."), [app(7)]);
	assert_eq!(found("**Depends on** #7"), [app(7)]);
	assert_eq!(found("### Depends on\n#119, #124."), [app(119), app(124)]);
	for none in [
		"",
		"Nothing depends on #4 here",
		"## Depends on\n\nNothing.",
		"## Depends on\nurl/a/b/c#9 and é#x",
	] {
		assert_eq!(found(none), [] as [&str; 0], "{none}");
	}
}

// --- The workspace's repositories ---

#[test]
fn each_repository_is_listed_once_by_server_and_says_why_it_is_missing() {
	let on = |host: &str, kind: ForgeKind, repo: &str| {
		let mut remote = remote_on(&format!("https://{host}"));
		(remote.kind, remote.owner_repo) = (kind, repo.to_owned());
		remote.web_base = format!("https://{host}/{repo}");
		Some(Origin::Known(remote))
	};
	let unknown = |repo: &str| {
		Some(Origin::Unknown {
			host: "git.example.org".into(),
			owner_repo: repo.into(),
		})
	};
	let origin = |folder: &Utf8Path| match folder.as_str() {
		"/app" => on("one.org", ForgeKind::Forgejo, "team/app"),
		"/app-again" => on("one.org", ForgeKind::Forgejo, "Team/app"),
		"/other-server" => on("two.org", ForgeKind::Forgejo, "team/app"),
		"/github" => on("github.com", ForgeKind::GitHub, "team/app"),
		"/odd" => on("one.org", ForgeKind::Forgejo, "team/group/app"),
		"/unknown" => unknown("team/site"),
		"/unknown-odd" => unknown("site"),
		"/unreadable" => Some(Origin::Unreadable),
		_ => None,
	};
	let folders = [
		"/app",
		"/app-again",
		"/other-server",
		"/github",
		"/no-remote",
		"/odd",
		"/unknown",
		"/unknown-odd",
		"/unreadable",
	];
	let projects = projects_of(folders.map(str::to_owned).to_vec(), origin);
	let found: Vec<_> = projects
		.iter()
		.map(|project| (project.shown.id.as_str(), project.source.is_ok(), project.is_counted()))
		.collect();
	assert_eq!(
		found,
		[
			("one.org/team/app", true, false),
			("two.org/team/app", true, false),
			("github.com/team/app", true, true),
			("one.org/team/group/app", false, false),
			("git.example.org/team/site", false, false),
			("git.example.org/site", false, false),
			("/unreadable", false, false),
		]
	);
	let reason = projects[4].source.as_ref().unwrap_err();
	assert!(
		reason.contains("git.example.org") && reason.contains("~/.config/forgejo/token"),
		"{reason}"
	);
}

#[tokio::test]
async fn a_project_without_a_way_to_its_server_gives_its_reason_everywhere() {
	let project = Project {
		source: Err("no login".into()),
		..project("", ForgeKind::Forgejo)
	};
	assert_eq!(read(&project, None).await.unwrap_err(), "no login");
	assert_eq!(read_text(&project, 1).await.unwrap_err(), "no login");
	assert_eq!(
		move_to(&project, 1, IssueColumn::Done, true).await.unwrap_err(),
		"no login"
	);
}

// --- Reading ---

#[tokio::test]
async fn every_page_is_read_even_when_the_server_gives_fewer_than_asked() {
	let rows: Vec<_> = (1..=5).map(|number| raw(number, "open", &[])).collect();
	let (root, asked) = serve(vec![page(&rows[0..2]), page(&rows[2..4]), page(&rows[4..])]).await;
	let (issues, _) = read_pages::<RawIssue>(&remote_on(&root), "issues?state=open", 9)
		.await
		.unwrap();
	assert_eq!(
		issues.iter().map(|issue| issue.number).collect::<Vec<_>>(),
		[1, 2, 3, 4, 5]
	);
	assert!(asked.await.unwrap()[2].starts_with("GET /api/v1/repos/team/app/issues?state=open&limit=50&page=3 "));
}

#[tokio::test]
async fn full_pages_end_with_an_empty_one_or_null_or_when_all_are_counted() {
	for last in ["[]", "null"] {
		let (root, _asked) = serve(vec![page(&[label("a")]), answer("200 OK", "", last)]).await;
		let rows = read_pages::<RawLabel>(&remote_on(&root), "labels", 9).await.unwrap().0;
		assert_eq!(rows.len(), 1);
	}
	let counted = answer("200 OK", "x-total-count: 1\r\n", &json!([label("a")]).to_string());
	let (root, asked) = serve(vec![counted]).await;
	assert!(read_pages::<RawLabel>(&remote_on(&root), "labels", 9).await.is_ok());
	assert_eq!(asked.await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_server_that_never_ends_or_sends_nonsense_is_an_error() {
	let (root, _asked) = serve(vec![page(&[label("a")]), page(&[label("a")])]).await;
	let err = read_pages::<RawLabel>(&remote_on(&root), "labels", 2).await.err();
	assert!(err.unwrap().contains("more than Rook reads"));
	let (root, _asked) = serve(vec![answer("200 OK", "", r#"[{"id":"one"}]"#)]).await;
	let err = read_pages::<RawLabel>(&remote_on(&root), "labels", 2).await.err();
	assert!(err.unwrap().contains("can't read"));
}

/// The listing a request asks for: its state and page.
fn wanted(request: &str) -> (bool, u32) {
	let page = request.split("page=").last().unwrap().split(' ').next().unwrap();
	(request.contains("state=open"), page.parse().unwrap())
}

#[tokio::test]
async fn an_issue_that_slips_past_a_page_is_found_by_reading_again() {
	let row = |number| raw(number, "open", &[]);
	let mut first_pages = 0;
	// While the first page was read, #1 closed and #3 moved up to it.
	let (root, _asked) = serve_with(12, move |request| {
		let (is_open, number) = wanted(request);
		first_pages += usize::from(is_open && number == 1);
		match (is_open, number) {
			(true, 1) if first_pages == 1 => page(&[row(1), row(2)]),
			(true, 1) => page(&[row(2), row(3)]),
			(true, 2) => page(&[row(4)]),
			(false, 1) => {
				// Closed long ago, and only commented on lately.
				let mut old = raw(5, "closed", &[]);
				old["closed_at"] = "2020-01-01T00:00:00Z".into();
				let mut lately = raw(1, "closed", &[]);
				lately["closed_at"] = time_text(Utc::now()).into();
				page(&[lately, old])
			}
			_ => page(&[]),
		}
	})
	.await;
	let reading = read(&project(&root, ForgeKind::Forgejo), None).await.unwrap();
	let mut shown: Vec<_> = reading
		.issues
		.iter()
		.map(|issue| (issue.row.number, issue.row.column == IssueColumn::Done))
		.collect();
	shown.sort_unstable();
	assert_eq!(shown, [(1, true), (2, false), (3, false), (4, false)]);
}

#[tokio::test]
async fn a_repository_that_never_rests_is_shown_as_far_as_it_was_read() {
	let mut newest = 0;
	let (root, asked) = serve_with(MAX_READS * 3, move |request| match wanted(request) {
		(true, 1) => {
			newest += 1;
			page(&[raw(newest, "open", &[])])
		}
		_ => page(&[]),
	})
	.await;
	let (issues, _) = read_all(&remote_on(&root), Utc::now()).await.unwrap();
	assert_eq!(issues.len(), MAX_READS);
	assert_eq!(asked.await.unwrap().len(), MAX_READS * 3);
}

#[tokio::test]
async fn a_failed_page_fails_the_repository_rather_than_hiding_issues() {
	let (root, _asked) = serve_with(4, |request| match wanted(request) {
		(true, 1) => page(&[raw(1, "open", &[])]),
		(true, _) => answer("500 Oops", "", r#"{"message":"down"}"#),
		_ => page(&[]),
	})
	.await;
	let err = read(&project(&root, ForgeKind::Forgejo), None).await.unwrap_err();
	assert_eq!(err, "git.example.com returned 500: down");
}

#[tokio::test]
async fn changes_are_asked_from_the_mark() {
	let rows = json!([raw(1, "open", &["status/todo"])]).to_string();
	let (root, asked) = serve(vec![answer("200 OK", &format!("x-total-count: 1\r\n{DATE}"), &rows)]).await;
	let since = time("2026-12-31T09:00:00Z");
	let reading = read(&project(&root, ForgeKind::Forgejo), Some(since)).await.unwrap();
	assert_eq!(reading.issues[0].row.column, IssueColumn::Todo);
	assert_eq!(reading.mark, time("2026-12-31T10:00:00Z"));
	let asked = asked.await.unwrap().remove(0);
	assert!(
		asked.contains("sort=oldest&state=all&since=2026-12-31T09:00:00Z&"),
		"{asked}"
	);
}

#[test]
fn the_mark_never_passes_the_first_answer_and_never_goes_back() {
	let changed = |at: &str| {
		let mut issue: RawIssue = serde_json::from_value(raw(1, "open", &[])).unwrap();
		issue.updated_at = time(at);
		vec![issue]
	};
	let (nine, ten, eleven) = ("2026-12-31T09:00:00Z", "2026-12-31T10:00:00Z", "2026-12-31T11:00:00Z");
	// Changed while we read: an earlier page may have missed another change.
	assert_eq!(mark_of(&changed(eleven), None, Some(time(ten))), time(ten));
	assert_eq!(mark_of(&changed(nine), None, Some(time(ten))), time(nine));
	assert_eq!(mark_of(&[], Some(time(ten)), Some(time(eleven))), time(ten));
	assert_eq!(mark_of(&[], None, Some(time(ten))), time(ten));
	assert_eq!(mark_of(&changed(nine), Some(time(ten)), Some(time(eleven))), time(ten));
	// Without the server's time, a little back by this PC's.
	let mark = mark_of(&[], None, None);
	let age = Utc::now() - mark;
	assert!(age >= Duration::minutes(CLOCK_SLACK_MINUTES));
}

#[test]
fn the_later_state_of_an_issue_stays() {
	let issue = |state, at: &str| {
		let mut issue: RawIssue = serde_json::from_value(raw(1, state, &[])).unwrap();
		issue.updated_at = time(at);
		issue
	};
	let (early, late) = ("2026-12-31T10:00:00Z", "2026-12-31T11:00:00Z");
	let mut found = HashMap::new();
	let both = [issue("closed", late), issue("open", early)];
	assert!(keep_latest(&mut found, both.into_iter()));
	assert!(!found[&1].is_open());
	assert!(!keep_latest(&mut found, [issue("open", late)].into_iter()));
	assert!(found[&1].is_open());
}

#[tokio::test]
async fn a_silent_server_is_given_up() {
	let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
	let remote = remote_on(&format!("http://{}", silent.local_addr().unwrap()));
	let work = server_ask(&remote, "/x", Ask::Get);
	let err = within(Wait::from_millis(50), &remote, work).await.err().unwrap();
	assert!(err.contains("took longer"), "{err}");
}

#[tokio::test]
async fn an_issue_is_read_with_its_comments() {
	let mut issue = raw(7, "open", &["bug", "status/todo"]);
	issue["body"] = "one\r\ntwo".into();
	issue["milestone"] = json!({ "id": 3, "title": "1.4" });
	let comment = json!({
		"user": { "login": "theo" },
		"body": "hello",
		"created_at": "2026-12-31T09:00:00Z",
		"html_url": "https://x",
	});
	let (root, _asked) = serve(vec![
		answer("200 OK", "", &issue.to_string()),
		answer("200 OK", "x-total-count: 1\r\n", &json!([comment]).to_string()),
	])
	.await;
	let text = read_text(&project(&root, ForgeKind::Forgejo), 7).await.unwrap();
	assert_eq!(text.words.body, "one\ntwo");
	assert_eq!(
		(text.author.as_deref(), text.milestone.as_deref()),
		(Some("maya"), Some("1.4"))
	);
	assert_eq!((text.labels.len(), text.comments[0].body.as_str()), (1, "hello"));
}

// --- Changing ---

/// A server with one issue, #7, which remembers what it is told.
struct Desk {
	kind: ForgeKind,
	issue: Value,
	known: Vec<String>,
	is_scoped: bool,
	/// Requests with this in their first line fail.
	fails: &'static str,
}

const STATUS: [&str; 3] = ["status/needs-you", "status/working", "status/todo"];

impl Desk {
	fn new(state: &str, labels: &[&str]) -> Self {
		Self {
			kind: ForgeKind::Forgejo,
			issue: raw(7, state, labels),
			known: STATUS
				.into_iter()
				.chain(["bug", "feature/x y"])
				.map(str::to_owned)
				.collect(),
			is_scoped: true,
			fails: "nothing",
		}
	}

	fn labels(&self) -> Vec<String> {
		let labels = self.issue["labels"].as_array().unwrap();
		labels
			.iter()
			.map(|label| label["name"].as_str().unwrap().to_owned())
			.collect()
	}

	fn set_labels(&mut self, names: Vec<String>) {
		self.issue["labels"] = names.iter().map(|name| label(name)).collect::<Vec<_>>().into();
	}

	fn answer(&mut self, request: &str) -> String {
		let (head, body) = request.split_once("\r\n\r\n").unwrap();
		let line = head.lines().next().unwrap().replace("/api/v1/repos/team/app", "");
		if line.contains(self.fails) {
			return answer("500 Oops", "", r#"{"message":"down"}"#);
		}
		let body: Value = serde_json::from_str(body).unwrap_or_default();
		let value = match line.split(' ').take(2).collect::<Vec<_>>()[..] {
			["GET", "/issues/7"] => self.issue.clone(),
			["GET", path] if path.starts_with("/labels") => {
				self.known.iter().map(|name| label(name)).collect::<Vec<_>>().into()
			}
			["GET", path] if path.starts_with("/milestones") => {
				json!([{ "id": 31, "number": 4, "title": "1.4" }])
			}
			["POST", "/labels"] => {
				assert_eq!(body["exclusive"] == true, self.kind == ForgeKind::Forgejo);
				self.known.push(body["name"].as_str().unwrap().to_owned());
				json!({})
			}
			["POST", "/issues"] => {
				self.issue["title"] = body["title"].clone();
				self.issue["body"] = body["body"].clone();
				self.issue["made_with"] = body["milestone"].clone();
				self.issue.clone()
			}
			["POST", "/issues/7/labels"] => {
				let mut labels = self.labels();
				for name in body["labels"].as_array().unwrap() {
					let name = name.as_str().unwrap().to_owned();
					// Forgejo says nothing of a label it does not know.
					if !self.known.contains(&name) {
						continue;
					}
					if self.is_scoped && name.starts_with("status/") {
						labels.retain(|other| !other.starts_with("status/"));
					}
					labels.push(name);
				}
				self.set_labels(labels);
				self.issue["labels"].clone()
			}
			["POST", "/issues/7/comments"] => {
				self.issue["said"] = body["body"].clone();
				json!({})
			}
			["PATCH", "/issues/7"] => {
				for (name, value) in body.as_object().unwrap() {
					self.issue[if name == "milestone" { "set_milestone" } else { name }] = value.clone();
				}
				self.issue.clone()
			}
			["DELETE", path] => {
				let which = path.rsplit_once("/labels/").unwrap().1.to_owned();
				let mut labels = self.labels();
				labels.retain(|name| match self.kind {
					ForgeKind::Forgejo => id_of(name).to_string() != which,
					ForgeKind::GitHub => url_part(name) != which,
				});
				self.set_labels(labels);
				return answer("204 No Content", "", "");
			}
			_ => panic!("{line}"),
		};
		let count = value.as_array().map_or(0, Vec::len);
		answer("200 OK", &format!("x-total-count: {count}\r\n"), &value.to_string())
	}

	async fn opens(self) -> (Project, Arc<Mutex<Desk>>) {
		let kind = self.kind;
		let desk = Arc::new(Mutex::new(self));
		let asked = desk.clone();
		let (root, _served) = serve_with(99, move |request| asked.lock().unwrap().answer(request)).await;
		(project(&root, kind), desk)
	}
}

#[tokio::test]
async fn an_issue_goes_to_every_column_and_keeps_its_other_labels() {
	use IssueColumn::{Backlog, Done, NeedsYou, Todo, Working};
	for kind in [ForgeKind::Forgejo, ForgeKind::GitHub] {
		for column in [Backlog, Todo, Working, NeedsYou, Done] {
			for (state, from) in [("open", "status/todo"), ("closed", "status/working")] {
				for is_scoped in [true, false] {
					let desk = Desk {
						is_scoped,
						kind,
						..Desk::new(state, &["bug", from, "feature/x y"])
					};
					let (project, _) = desk.opens().await;
					let issue = move_to(&project, 7, column, true).await.unwrap();
					assert_eq!(issue.row.column, column, "{kind:?} from {state}");
					let labels: Vec<_> = issue.row.labels.iter().map(|label| label.name.as_str()).collect();
					assert_eq!(labels, ["bug", "feature/x y"], "{kind:?} {column:?} from {state}");
				}
			}
		}
	}
}

#[tokio::test]
async fn a_move_that_fails_halfway_leaves_the_issue_in_a_column() {
	for fails in ["DELETE", "POST"] {
		let desk = Desk {
			is_scoped: false,
			fails,
			..Desk::new("open", &["bug", "status/todo"])
		};
		let (project, desk) = desk.opens().await;
		let err = move_to(&project, 7, IssueColumn::Working, true).await.unwrap_err();
		assert!(err.contains("down"), "{err}");
		let labels = desk.lock().unwrap().labels();
		assert!(labels.contains(&"bug".into()), "{labels:?}");
		assert!(labels.iter().any(|name| name.starts_with("status/")), "{labels:?}");
	}
}

#[tokio::test]
async fn labels_that_are_missing_are_named_and_can_be_made() {
	for kind in [ForgeKind::Forgejo, ForgeKind::GitHub] {
		let desk = Desk {
			known: vec!["bug".into(), "status/todo".into()],
			kind,
			..Desk::new("open", &["bug"])
		};
		let (project, _) = desk.opens().await;
		let missing = missing_labels(&project).await.unwrap();
		let names: Vec<_> = missing.iter().map(|label| label.name).collect();
		assert_eq!(names, ["status/needs-you", "status/working"]);
		create_labels(&project, &missing).await.unwrap();
		assert!(missing_labels(&project).await.unwrap().is_empty());
	}
}

#[tokio::test]
async fn a_label_the_server_did_not_add_is_an_error() {
	let (project, _) = Desk::new("open", &[]).opens().await;
	let request = IssueSortRequest {
		number: 7,
		add_labels: vec!["no-such".into()],
		..IssueSortRequest::default()
	};
	let err = sort(&project, &request).await.unwrap_err();
	assert!(err.contains("did not add the label no-such"), "{err}");
}

#[tokio::test]
async fn a_pull_request_is_never_changed() {
	let mut desk = Desk::new("open", &[]);
	desk.issue["pull_request"] = json!({ "merged": false });
	let (project, desk) = desk.opens().await;
	let before = desk.lock().unwrap().issue.clone();
	let words = IssueWords::default();
	let request = IssueSortRequest {
		number: 7,
		milestone: Some("1.4".into()),
		..IssueSortRequest::default()
	};
	let errors = [
		move_to(&project, 7, IssueColumn::Done, true).await.err(),
		edit(&project, 7, &words, &words).await.err(),
		sort(&project, &request).await.err(),
		comment(&project, 7, "hello").await.err(),
	];
	for err in errors {
		assert!(err.unwrap().contains("is a pull request"));
	}
	assert_eq!(desk.lock().unwrap().issue, before);
}

fn words(title: &str, body: &str) -> IssueWords {
	IssueWords {
		title: title.into(),
		body: body.into(),
	}
}

#[tokio::test]
async fn an_edit_is_saved_only_over_what_the_owner_saw() {
	let mut desk = Desk::new("open", &[]);
	desk.issue["body"] = "one\r\ntwo".into();
	let (project, desk) = desk.opens().await;
	let (was, now) = (words("Issue 7", "one\ntwo"), words("Better", "three"));
	assert_eq!(edit(&project, 7, &was, &now).await, Ok(None));
	assert_eq!(desk.lock().unwrap().issue["body"], "three");
	// The same once more, as after a lost answer.
	assert_eq!(edit(&project, 7, &was, &now).await, Ok(None));
	// Someone else wrote meanwhile.
	desk.lock().unwrap().issue["body"] = "theirs".into();
	let theirs = edit(&project, 7, &now, &words("Mine", "mine")).await.unwrap();
	assert_eq!(theirs, Some(words("Better", "theirs")));
	assert_eq!(desk.lock().unwrap().issue["title"], "Better");
}

#[tokio::test]
async fn an_issue_is_made_with_labels_and_milestone() {
	let draft = |milestone: Option<&str>| IssueDraft {
		repo: String::new(),
		words: words("New", "text"),
		labels: vec!["bug".into()],
		milestone: milestone.map(str::to_owned),
	};
	for (kind, number) in [(ForgeKind::Forgejo, 31), (ForgeKind::GitHub, 4)] {
		let desk = Desk {
			kind,
			..Desk::new("open", &[])
		};
		let (project, desk) = desk.opens().await;
		assert_eq!(create(&project, &draft(Some("1.4"))).await, Ok((7, None)));
		let desk = desk.lock().unwrap();
		assert_eq!(desk.issue["made_with"], number);
		assert_eq!(
			(desk.labels(), &desk.issue["title"]),
			(vec!["bug".into()], &json!("New"))
		);
	}
	// Nothing is made for a milestone that is not there.
	let (project, desk) = Desk::new("open", &[]).opens().await;
	let err = create(&project, &draft(Some("9"))).await.unwrap_err();
	assert!(err.contains("no open milestone 9"), "{err}");
	assert_eq!(desk.lock().unwrap().issue["title"], "Issue 7");
	let mut sneaky = draft(None);
	sneaky.labels = vec!["status/todo".into()];
	assert!(create(&project, &sneaky).await.unwrap_err().contains("Move the card"));
	// One that was made without its labels is said to be there.
	let desk = Desk {
		fails: "/issues/7/labels",
		..Desk::new("open", &[])
	};
	let (project, _) = desk.opens().await;
	let (number, problem) = create(&project, &draft(None)).await.unwrap();
	assert_eq!(number, 7);
	assert!(problem.unwrap().starts_with("Made without its labels"));
}

#[tokio::test]
async fn labels_and_milestone_change_without_touching_the_rest() {
	let request = |milestone: &str| IssueSortRequest {
		repo: String::new(),
		number: 7,
		add_labels: vec!["feature/x y".into()],
		remove_labels: vec!["bug".into(), "not there".into()],
		milestone: Some(milestone.into()),
	};
	for kind in [ForgeKind::Forgejo, ForgeKind::GitHub] {
		let desk = Desk {
			kind,
			..Desk::new("open", &["bug", "status/todo"])
		};
		let (project, desk) = desk.opens().await;
		sort(&project, &request("1.4")).await.unwrap();
		assert_eq!(desk.lock().unwrap().labels(), ["status/todo", "feature/x y"]);
		let none = desk.lock().unwrap().issue["set_milestone"].clone();
		assert_eq!(none, if kind == ForgeKind::Forgejo { 31 } else { 4 });
		sort(&project, &request("")).await.unwrap();
		let none = desk.lock().unwrap().issue["set_milestone"].clone();
		assert_eq!(
			none,
			if kind == ForgeKind::Forgejo {
				json!(0)
			} else {
				Value::Null
			}
		);
	}
	let (project, _) = Desk::new("open", &[]).opens().await;
	let sneaky = IssueSortRequest {
		number: 7,
		remove_labels: vec!["status/todo".into()],
		..IssueSortRequest::default()
	};
	let err = sort(&project, &sneaky).await.unwrap_err();
	assert!(err.contains("Move the card"), "{err}");
}

#[tokio::test]
async fn a_comment_is_added_and_the_options_are_read() {
	let (project, desk) = Desk::new("open", &[]).opens().await;
	comment(&project, 7, "hello").await.unwrap();
	assert_eq!(desk.lock().unwrap().issue["said"], "hello");
	let options = options(&project).await.unwrap();
	let labels: Vec<_> = options.labels.iter().map(|label| label.name.as_str()).collect();
	assert_eq!(
		(labels, options.milestones),
		(vec!["bug", "feature/x y"], vec!["1.4".into()])
	);
}

#[tokio::test]
async fn github_is_asked_in_its_own_words_and_its_pull_requests_are_left_out() {
	let rows = json!([raw(1, "open", &[]), pull_row()]).to_string();
	let (root, asked) = serve(vec![answer("200 OK", "x-total-count: 2\r\n", &rows)]).await;
	let github = project(&root, ForgeKind::GitHub);
	let reading = read(&github, Some(time("2026-12-31T09:00:00Z"))).await.unwrap();
	assert_eq!(reading.issues.len(), 1);
	let asked = asked.await.unwrap().remove(0);
	assert!(
		asked.contains("issues?sort=created&direction=asc&state=all") && asked.contains("&per_page=100&"),
		"{asked}"
	);
}

fn pull_row() -> Value {
	let mut pull = raw(2, "open", &[]);
	pull["pull_request"] = json!({});
	pull
}

#[test]
fn a_label_is_one_part_of_an_address() {
	assert_eq!(url_part("status/needs-you"), "status%2Fneeds-you");
	assert_eq!(url_part("a b?é"), "a%20b%3F%C3%A9");
}

#[tokio::test]
async fn a_closed_issue_is_opened_only_when_the_owner_wants_it() {
	let (project, desk) = Desk::new("closed", &["status/working"]).opens().await;
	let issue = move_to(&project, 7, IssueColumn::NeedsYou, false).await.unwrap();
	assert_eq!(issue.row.column, IssueColumn::Done);
	assert_eq!(desk.lock().unwrap().labels(), ["status/working"]);
	assert_eq!(look(&project, 7).await.unwrap().row.column, IssueColumn::Done);
	let issue = move_to(&project, 7, IssueColumn::NeedsYou, true).await.unwrap();
	assert_eq!(issue.row.column, IssueColumn::NeedsYou);
}
