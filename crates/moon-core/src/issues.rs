//! The issues of a workspace's repositories, for the Issues board (ADR 0193).

use std::collections::{HashMap, HashSet};
use std::time::Duration as Wait;

use camino::Utf8Path;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use moon_protocol::inbox::IssueLabel;
use moon_protocol::issues::{IssueColumn, IssueList, IssueRepo, IssueRow};
use serde::Deserialize;

use crate::forge::{forgejo_get, is_plain_path, origin_of, ForgeKind, ForgeRemote, Origin};

/// How long a closed issue stays in Done.
const DONE_DAYS: i64 = 30;
/// Forgejo gives at most 50 unless its owner allows more.
const PAGE_SIZE: usize = 50;
/// Stops a server that never sends a last page.
const MAX_PAGES: usize = 200;
/// How often a repository is read again when its issues change meanwhile.
const MAX_READS: usize = 5;
/// After this a repository is left out, so that it can't hold up the board.
const DEADLINE: Wait = Wait::from_secs(30);

/// The labels that put an open issue in a column. With several, the first wins:
/// work that waits for the owner must not be hidden by an older label.
const COLUMN_LABELS: [(&str, IssueColumn); 3] = [
	("status/needs-you", IssueColumn::NeedsYou),
	("status/working", IssueColumn::Working),
	("status/todo", IssueColumn::Todo),
];

#[derive(Deserialize)]
struct RawIssue {
	number: u32,
	title: String,
	state: String,
	#[serde(default)]
	labels: Option<Vec<IssueLabel>>,
	milestone: Option<RawMilestone>,
	#[serde(default)]
	assignees: Option<Vec<RawUser>>,
	#[serde(default)]
	comments: u32,
	updated_at: DateTime<Utc>,
	closed_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
struct RawMilestone {
	title: String,
}

#[derive(Deserialize)]
struct RawUser {
	login: String,
}

impl RawIssue {
	fn is_open(&self) -> bool {
		self.state == "open"
	}

	fn column(&self) -> IssueColumn {
		if !self.is_open() {
			return IssueColumn::Done;
		}
		let labels = self.labels.as_deref().unwrap_or_default();
		COLUMN_LABELS
			.iter()
			.find(|(name, _)| labels.iter().any(|label| label.name == *name))
			.map_or(IssueColumn::Backlog, |(_, column)| *column)
	}

	fn into_row(self, repo: &str, web_base: &str) -> IssueRow {
		let column = self.column();
		let labels = self.labels.unwrap_or_default();
		IssueRow {
			repo: repo.to_owned(),
			number: self.number,
			url: format!("{web_base}/issues/{}", self.number),
			title: self.title,
			column,
			chat: None,
			// The column already says what these do.
			labels: labels
				.into_iter()
				.filter(|label| COLUMN_LABELS.iter().all(|(name, _)| label.name != *name))
				.collect(),
			milestone: self.milestone.map(|milestone| milestone.title),
			assignees: self
				.assignees
				.unwrap_or_default()
				.into_iter()
				.map(|user| user.login)
				.collect(),
			comment_count: self.comments,
			updated_at: self.updated_at.to_rfc3339_opts(SecondsFormat::Secs, true),
		}
	}
}

/// A repository of the workspace, and how to read it or why we can't.
struct Project {
	/// Its name on the board, where no two are the same, and its folder.
	shown: IssueRepo,
	source: Result<ForgeRemote, String>,
}

/// Read the `origin` of each project folder, each repository once.
pub async fn list(folders: Vec<String>) -> Result<IssueList, String> {
	let projects = tokio::task::spawn_blocking(move || projects_of(folders, origin_of))
		.await
		.map_err(|err| format!("looking for the workspace's repositories stopped: {err}"))?;
	let oldest_done = Utc::now() - Duration::days(DONE_DAYS);

	// All at once. Together they take as long as the slowest.
	let reads: Vec<_> = projects
		.into_iter()
		.map(|project| {
			(
				project.shown.clone(),
				tokio::spawn(read_project(project, oldest_done, DEADLINE)),
			)
		})
		.collect();
	let mut list = IssueList::default();
	for (shown, read) in reads {
		let (repo, issues) = read
			.await
			.unwrap_or_else(|err| (failed(shown, format!("reading it stopped: {err}")), Vec::new()));
		list.repos.push(repo);
		list.issues.extend(issues);
	}
	list
		.issues
		.sort_by(|first, second| second.updated_at.cmp(&first.updated_at));
	Ok(list)
}

fn failed(shown: IssueRepo, reason: String) -> IssueRepo {
	IssueRepo {
		error: Some(reason),
		..shown
	}
}

fn projects_of(folders: Vec<String>, origin_of: impl Fn(&Utf8Path) -> Option<Origin>) -> Vec<Project> {
	let mut seen = HashSet::new();
	let mut names = HashSet::new();
	let mut projects = Vec::new();
	for folder_path in folders {
		let Some(origin) = origin_of(Utf8Path::new(&folder_path)) else {
			continue;
		};
		let (host, owner_repo, source) = source_of(origin, &folder_path);
		if !seen.insert((host.clone(), owner_repo.to_lowercase())) {
			continue;
		}
		// Two servers can have a repository of the same name.
		let repo = if names.insert(owner_repo.clone()) {
			owner_repo
		} else {
			format!("{host}/{owner_repo}")
		};
		let shown = IssueRepo {
			repo,
			folder_path,
			error: None,
		};
		projects.push(Project { shown, source });
	}
	projects
}

/// The server, the repository, and how to read it.
fn source_of(origin: Origin, folder_path: &str) -> (String, String, Result<ForgeRemote, String>) {
	let no_repository = || Err("The address of its origin does not name a repository.".to_owned());
	let remote = match origin {
		// It has no name of its own that we can show.
		Origin::Unreadable => {
			let reason = "Rook can't read the address of its origin.".to_owned();
			return ("this PC".to_owned(), folder_path.to_owned(), Err(reason));
		}
		Origin::Unknown { host, owner_repo } if !is_repo_path(&owner_repo) => {
			return (host, owner_repo, no_repository());
		}
		Origin::Unknown { host, owner_repo } => {
			let reason = format!(
				"Rook has no login for {host}. For a Forgejo server, put its address in ~/.config/forgejo/url and an access token in ~/.config/forgejo/token, and let only your own user change or read them."
			);
			return (host, owner_repo, Err(reason));
		}
		Origin::Known(remote) => remote,
	};
	let (host, owner_repo) = (remote.host.clone(), remote.owner_repo.clone());
	let source = if remote.kind == ForgeKind::GitHub {
		Err("The board does not show issues on GitHub yet.".to_owned())
	} else if !is_repo_path(&owner_repo) {
		no_repository()
	} else {
		Ok(remote)
	};
	(host, owner_repo, source)
}

/// `owner/name` and nothing else.
fn is_repo_path(path: &str) -> bool {
	is_plain_path(path) && path.split('/').count() == 2
}

async fn read_project(project: Project, oldest_done: DateTime<Utc>, deadline: Wait) -> (IssueRepo, Vec<IssueRow>) {
	let Project { shown, source } = project;
	let remote = match source {
		Ok(remote) => remote,
		Err(reason) => return (failed(shown, reason), Vec::new()),
	};
	match tokio::time::timeout(deadline, read_repo(&remote, oldest_done)).await {
		Ok(Ok(issues)) => {
			let rows = issues
				.into_iter()
				.map(|issue| issue.into_row(&shown.repo, &remote.web_base))
				.collect();
			(shown, rows)
		}
		Ok(Err(reason)) => (failed(shown, reason), Vec::new()),
		Err(_) => {
			let reason = format!("{} took longer than {} seconds.", remote.host, deadline.as_secs());
			(failed(shown, reason), Vec::new())
		}
	}
}

/// The open issues and those closed since `oldest_done`.
///
/// An issue that closes while we read moves the later ones up a page, past the
/// one we ask for next. So we read again until nothing new turns up.
async fn read_repo(remote: &ForgeRemote, oldest_done: DateTime<Utc>) -> Result<Vec<RawIssue>, String> {
	// `since` goes by the last change, which is never before the closing.
	let closed = format!(
		"state=closed&sort=oldest&since={}",
		oldest_done.to_rfc3339_opts(SecondsFormat::Secs, true)
	);
	let mut found = HashMap::new();
	for _ in 0..MAX_READS {
		let (open, closed) = tokio::try_join!(
			read_pages(remote, "state=open&sort=oldest", MAX_PAGES),
			read_pages(remote, &closed, MAX_PAGES)
		)?;
		if !keep_latest(&mut found, open.into_iter().chain(closed)) {
			break;
		}
	}
	Ok(
		found
			.into_values()
			.filter(|issue| issue.is_open() || issue.closed_at.is_some_and(|closed| closed >= oldest_done))
			.collect(),
	)
}

/// Adds what was read, and says whether any issue is new. Of an issue that was
/// read twice, the later state stays.
fn keep_latest(found: &mut HashMap<u32, RawIssue>, read: impl Iterator<Item = RawIssue>) -> bool {
	let before = found.len();
	for issue in read {
		let is_older = found
			.get(&issue.number)
			.is_some_and(|known| known.updated_at > issue.updated_at);
		if !is_older {
			found.insert(issue.number, issue);
		}
	}
	found.len() > before
}

/// Every page of a listing. A server can give fewer than we ask for, so only a
/// page shorter than the first, or an empty one, is the last.
async fn read_pages(remote: &ForgeRemote, query: &str, max_pages: usize) -> Result<Vec<RawIssue>, String> {
	let mut issues: Vec<RawIssue> = Vec::new();
	let mut first_length = 0;
	for page in 1..=max_pages {
		let path = format!(
			"/repos/{}/issues?type=issues&limit={PAGE_SIZE}&page={page}&{query}",
			remote.owner_repo
		);
		let answer = forgejo_get(remote, &path).await?;
		let rows: Option<Vec<RawIssue>> =
			serde_json::from_value(answer).map_err(|err| format!("{} sent issues Rook can't read: {err}", remote.host))?;
		let rows = rows.unwrap_or_default();
		let length = rows.len();
		issues.extend(rows);
		if page == 1 {
			first_length = length;
		}
		if length == 0 || length < first_length {
			return Ok(issues);
		}
	}
	Err(format!(
		"{} has more issues than Rook reads ({} so far)",
		remote.owner_repo,
		issues.len()
	))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::forge::testing::{answer, remote_on, serve, serve_with};

	fn raw(number: u32, state: &str, labels: &[&str], closed_at: Option<&str>) -> serde_json::Value {
		let labels: Vec<_> = labels
			.iter()
			.map(|name| serde_json::json!({ "name": name, "color": "ff0000" }))
			.collect();
		serde_json::json!({
			"number": number,
			"title": format!("Issue {number}"),
			"state": state,
			"labels": labels,
			"milestone": null,
			"assignees": null,
			"comments": 2,
			"updated_at": "2026-12-31T19:00:00-05:00",
			"closed_at": closed_at,
		})
	}

	fn column(state: &str, labels: &[&str]) -> IssueColumn {
		serde_json::from_value::<RawIssue>(raw(1, state, labels, None))
			.unwrap()
			.column()
	}

	fn page(rows: &[serde_json::Value]) -> String {
		answer("200 OK", "", &serde_json::Value::from(rows.to_vec()).to_string())
	}

	#[test]
	fn an_open_issue_without_a_status_is_in_the_backlog() {
		assert_eq!(column("open", &[]), IssueColumn::Backlog);
		assert_eq!(column("open", &["bug", "todo", "status/other"]), IssueColumn::Backlog);
	}

	#[test]
	fn a_status_label_gives_the_column_and_closing_wins() {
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
		let issue: RawIssue = serde_json::from_value(raw(7, "open", &["bug", "status/todo"], None)).unwrap();
		let row = issue.into_row("team/app", "https://git.example.com/git/team/app");
		assert_eq!(row.url, "https://git.example.com/git/team/app/issues/7");
		assert_eq!(row.updated_at, "2027-01-01T00:00:00Z");
		let labels: Vec<_> = row.labels.iter().map(|label| label.name.as_str()).collect();
		assert_eq!(labels, ["bug"]);
	}

	fn issue(number: u32, state: &str, updated_at: &str) -> RawIssue {
		let mut issue: RawIssue = serde_json::from_value(raw(number, state, &[], None)).unwrap();
		issue.updated_at = updated_at.parse().unwrap();
		issue
	}

	#[test]
	fn the_later_state_of_an_issue_stays() {
		let (early, late) = ("2026-12-31T10:00:00Z", "2026-12-31T11:00:00Z");
		let mut found = HashMap::new();
		assert!(keep_latest(
			&mut found,
			[issue(1, "closed", late), issue(1, "open", early)].into_iter()
		));
		assert!(!found[&1].is_open());
		assert!(!keep_latest(&mut found, [issue(1, "open", late)].into_iter()));
		assert!(found[&1].is_open());
		assert!(keep_latest(&mut found, [issue(2, "open", early)].into_iter()));
	}

	#[tokio::test]
	async fn a_repository_that_never_rests_is_shown_as_far_as_it_was_read() {
		let mut newest = 0;
		let (root, asked) = serve_with(MAX_READS * 3, move |request| match wanted(request) {
			(true, 1) => {
				newest += 1;
				page(&[raw(newest, "open", &[], None)])
			}
			_ => page(&[]),
		})
		.await;
		let issues = read_repo(&remote_on(&root), Utc::now()).await.unwrap();
		assert_eq!(issues.len(), MAX_READS);
		assert_eq!(asked.await.unwrap().len(), MAX_READS * 3);
	}

	/// The listing a request asks for: its state and page.
	fn wanted(request: &str) -> (bool, u32) {
		let page = request.split("page=").nth(1).unwrap().split('&').next().unwrap();
		(request.contains("state=open"), page.parse().unwrap())
	}

	#[tokio::test]
	async fn an_issue_that_slips_past_a_page_is_found_by_reading_again() {
		let closed_at = Some("2026-12-31T00:00:00Z");
		let row = |number| raw(number, "open", &[], None);
		let mut first_pages = 0;
		// While the first page was read, #1 closed and #3 moved up to it.
		let (root, _asked) = serve_with(12, move |request| {
			let (is_open, number) = wanted(request);
			first_pages += usize::from(is_open && number == 1);
			match (is_open, number) {
				(true, 1) if first_pages == 1 => page(&[row(1), row(2)]),
				(true, 1) => page(&[row(2), row(3)]),
				(true, 2) => page(&[row(4)]),
				(false, 1) => page(&[
					raw(1, "closed", &[], closed_at),
					// Closed long ago, and only commented on lately.
					raw(5, "closed", &[], Some("2026-11-30T23:59:59Z")),
				]),
				_ => page(&[]),
			}
		})
		.await;
		let oldest_done = "2026-12-01T00:00:00Z".parse().unwrap();
		let issues = read_repo(&remote_on(&root), oldest_done).await.unwrap();
		let mut shown: Vec<_> = issues.iter().map(|issue| (issue.number, issue.is_open())).collect();
		shown.sort_unstable();
		assert_eq!(shown, [(1, false), (2, true), (3, true), (4, true)]);
	}

	#[test]
	fn only_owner_and_name_can_become_part_of_an_address() {
		assert!(is_repo_path("team/app"));
		assert!(is_repo_path("Team-1/my_app.rs"));
		for path in [
			"app",
			"a/b/c",
			"../app",
			"team/..",
			"team/",
			"team/app?x=1",
			"team/a%2Fb",
			"",
		] {
			assert!(!is_repo_path(path), "{path}");
		}
	}

	#[test]
	fn each_repository_is_listed_once_and_says_why_it_is_missing() {
		let origin = |folder: &Utf8Path| {
			let on = |root: &str, repo: &str| {
				let mut remote = remote_on(root);
				remote.host = root.to_owned();
				remote.owner_repo = repo.to_owned();
				Some(Origin::Known(remote))
			};
			match folder.as_str() {
				"/app" | "/app-again" => on("one", "team/app"),
				"/other-server" => on("two", "team/app"),
				"/odd" => on("one", "team/group/app"),
				"/unknown-odd" => Some(Origin::Unknown {
					host: "git.example.org".into(),
					owner_repo: "app".into(),
				}),
				"/unreadable" | "/unreadable-too" => Some(Origin::Unreadable),
				"/github" => {
					let mut remote = remote_on("https://github.com");
					remote.kind = ForgeKind::GitHub;
					remote.owner_repo = "team/hub".into();
					Some(Origin::Known(remote))
				}
				"/unknown" => Some(Origin::Unknown {
					host: "git.example.org".into(),
					owner_repo: "team/site".into(),
				}),
				_ => None,
			}
		};
		let folders = [
			"/app",
			"/app-again",
			"/other-server",
			"/unknown",
			"/no-remote",
			"/odd",
			"/unknown-odd",
			"/unreadable",
			"/unreadable-too",
			"/github",
		];
		let projects = projects_of(folders.map(str::to_owned).to_vec(), origin);
		let found: Vec<_> = projects
			.iter()
			.map(|project| (project.shown.repo.as_str(), project.source.is_ok()))
			.collect();
		assert_eq!(
			found,
			[
				("team/app", true),
				("two/team/app", true),
				("team/site", false),
				("team/group/app", false),
				("app", false),
				("/unreadable", false),
				("/unreadable-too", false),
				("team/hub", false),
			]
		);
		let reason = projects[2].source.as_ref().unwrap_err();
		assert!(
			reason.contains("git.example.org") && reason.contains("~/.config/forgejo/token"),
			"{reason}"
		);
	}

	#[tokio::test]
	async fn every_page_is_read_even_when_the_server_gives_fewer_than_asked() {
		let rows: Vec<_> = (1..=5).map(|number| raw(number, "open", &[], None)).collect();
		let (root, asked) = serve(vec![page(&rows[0..2]), page(&rows[2..4]), page(&rows[4..])]).await;
		let issues = read_pages(&remote_on(&root), "state=open", 9).await.unwrap();
		assert_eq!(
			issues.iter().map(|issue| issue.number).collect::<Vec<_>>(),
			[1, 2, 3, 4, 5]
		);
		let asked = asked.await.unwrap();
		assert!(asked[2].starts_with("GET /api/v1/repos/team/app/issues?type=issues&limit=50&page=3&state=open "));
	}

	#[tokio::test]
	async fn full_pages_end_with_an_empty_one_or_null() {
		for last in ["[]", "null"] {
			let (root, _asked) = serve(vec![page(&[raw(1, "open", &[], None)]), answer("200 OK", "", last)]).await;
			assert_eq!(read_pages(&remote_on(&root), "", 9).await.unwrap().len(), 1);
		}
	}

	#[tokio::test]
	async fn a_server_that_never_ends_or_sends_nonsense_is_an_error() {
		let full = page(&[raw(1, "open", &[], None)]);
		let (root, _asked) = serve(vec![full.clone(), full]).await;
		let err = read_pages(&remote_on(&root), "", 2).await.err().unwrap();
		assert!(err.contains("more issues than Rook reads"), "{err}");

		let (root, _asked) = serve(vec![answer("200 OK", "", r#"[{"number":"one"}]"#)]).await;
		let err = read_pages(&remote_on(&root), "", 2).await.err().unwrap();
		assert!(err.contains("can't read"), "{err}");
	}

	fn project(source: Result<ForgeRemote, String>) -> Project {
		let shown = IssueRepo {
			repo: "team/app".into(),
			folder_path: "/app".into(),
			error: None,
		};
		Project { shown, source }
	}

	#[tokio::test]
	async fn a_failed_page_fails_the_repository_rather_than_hiding_issues() {
		let (root, _asked) = serve_with(4, |request| match wanted(request) {
			(true, 1) => page(&[raw(1, "open", &[], None)]),
			(true, _) => answer("500 Oops", "", r#"{"message":"down"}"#),
			_ => page(&[]),
		})
		.await;
		let (repo, issues) = read_project(project(Ok(remote_on(&root))), Utc::now(), DEADLINE).await;
		assert!(issues.is_empty());
		assert_eq!(repo.error.as_deref(), Some("git.example.com returned 500: down"));
	}

	#[tokio::test]
	async fn a_repository_that_cannot_be_read_or_is_slow_says_so() {
		let (repo, _) = read_project(project(Err("no login".into())), Utc::now(), DEADLINE).await;
		assert_eq!(repo.error.as_deref(), Some("no login"));

		// It takes the connection and never answers.
		let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
		let root = format!("http://{}", silent.local_addr().unwrap());
		let read = read_project(project(Ok(remote_on(&root))), Utc::now(), Wait::from_millis(50));
		let (repo, issues) = read.await;
		assert!(issues.is_empty());
		assert!(repo.error.unwrap().contains("took longer"));
	}

	#[tokio::test]
	async fn the_list_names_a_repository_it_has_no_login_for() {
		let folder = tempfile::tempdir().unwrap();
		std::fs::create_dir(folder.path().join(".git")).unwrap();
		let config = "[remote \"origin\"]\n\turl = git@nowhere.invalid:team/app.git\n";
		std::fs::write(folder.path().join(".git/config"), config).unwrap();
		let list = list(vec![folder.path().to_str().unwrap().to_owned()]).await.unwrap();
		assert_eq!(list.repos[0].repo, "team/app");
		assert!(list.repos[0].error.as_ref().unwrap().contains("nowhere.invalid"));
		assert!(list.issues.is_empty());
	}
}
