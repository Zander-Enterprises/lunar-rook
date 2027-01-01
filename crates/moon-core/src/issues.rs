//! Reads and changes the issues of a workspace's repositories, for the Issues
//! board (ADR 0193, 0197, 0198). What the board remembers is in `board.rs`.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::time::Duration as Wait;

use camino::Utf8Path;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use moon_protocol::inbox::{ConversationComment, IssueLabel};
use moon_protocol::issues::{
	issue_key, IssueColumn, IssueDraft, IssueOptions, IssueRepo, IssueRow, IssueSortRequest, IssueText, IssueWords,
};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::forge::{is_plain_path, origin_of, server_ask, Ask, ForgeKind, ForgeRemote, Origin};

/// How long a closed issue stays in Done.
const DONE_DAYS: i64 = 30;
/// Stops a server that never sends a last page.
const MAX_PAGES: usize = 200;
/// How often a repository is read again when its issues change meanwhile.
const MAX_READS: usize = 5;
/// After this a repository is left out, so that it can't hold up the board.
const DEADLINE: Wait = Wait::from_secs(30);
/// The same for a look at what changed, which is small.
const CHANGES_DEADLINE: Wait = Wait::from_secs(10);
/// How far this PC's clock and the server's may be apart, when the server does
/// not say its time.
const CLOCK_SLACK_MINUTES: i64 = 10;

/// A label that puts an open issue in a column.
pub struct ColumnLabel {
	pub name: &'static str,
	column: IssueColumn,
	color: &'static str,
	about: &'static str,
}

impl ColumnLabel {
	pub fn all() -> impl Iterator<Item = &'static ColumnLabel> {
		COLUMN_LABELS.iter()
	}
}

/// With several of them, the first wins: work that waits for the owner must not
/// be hidden by an older label.
static COLUMN_LABELS: [ColumnLabel; 3] = [
	ColumnLabel {
		name: "status/needs-you",
		column: IssueColumn::NeedsYou,
		color: "e8a33d",
		about: "Waits for the owner's answer or merge",
	},
	ColumnLabel {
		name: "status/working",
		column: IssueColumn::Working,
		color: "3fb950",
		about: "A chat works on it",
	},
	ColumnLabel {
		name: "status/todo",
		column: IssueColumn::Todo,
		color: "5b8def",
		about: "Chosen to work on next",
	},
];

fn is_column_label(name: &str) -> bool {
	COLUMN_LABELS.iter().any(|label| label.name == name)
}

// ---------------------------------------------------------------
// What the server sends.
// ---------------------------------------------------------------

#[derive(Deserialize)]
struct RawIssue {
	number: u32,
	title: String,
	#[serde(default)]
	body: Option<String>,
	state: String,
	#[serde(default)]
	labels: Option<Vec<RawLabel>>,
	milestone: Option<RawMilestone>,
	#[serde(default)]
	assignees: Option<Vec<RawUser>>,
	#[serde(default)]
	comments: u32,
	user: Option<RawUser>,
	created_at: Option<DateTime<Utc>>,
	updated_at: DateTime<Utc>,
	closed_at: Option<DateTime<Utc>>,
	/// GitHub lists pull requests among the issues.
	pull_request: Option<Value>,
}

#[derive(Deserialize, Clone)]
struct RawLabel {
	id: u64,
	name: String,
	#[serde(default)]
	color: String,
}

#[derive(Deserialize)]
struct RawMilestone {
	/// Forgejo names a milestone by its id, GitHub by its number.
	#[serde(default)]
	id: u64,
	#[serde(default)]
	number: u64,
	title: String,
}

#[derive(Deserialize)]
struct RawUser {
	login: String,
}

#[derive(Deserialize)]
struct RawComment {
	user: Option<RawUser>,
	#[serde(default)]
	body: Option<String>,
	created_at: DateTime<Utc>,
	html_url: String,
}

fn names(users: Option<Vec<RawUser>>) -> Vec<String> {
	users.unwrap_or_default().into_iter().map(|user| user.login).collect()
}

/// Without the label that says the column.
fn shown_labels(labels: Option<Vec<RawLabel>>) -> Vec<IssueLabel> {
	labels
		.unwrap_or_default()
		.into_iter()
		.filter(|label| !is_column_label(&label.name))
		.map(|label| IssueLabel {
			name: label.name,
			color: label.color,
		})
		.collect()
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
			.find(|wanted| labels.iter().any(|label| label.name == wanted.name))
			.map_or(IssueColumn::Backlog, |label| label.column)
	}

	fn into_issue(self, repo: &str, remote: &ForgeRemote) -> Issue {
		let depends_on = depends_on(self.body.as_deref().unwrap_or_default(), repo, &remote.owner_repo);
		let row = IssueRow {
			repo: repo.to_owned(),
			number: self.number,
			url: format!("{}/issues/{}", remote.web_base, self.number),
			column: self.column(),
			title: self.title,
			chat: None,
			labels: shown_labels(self.labels),
			milestone: self.milestone.map(|milestone| milestone.title),
			assignees: names(self.assignees),
			comment_count: self.comments,
			updated_at: time_text(self.updated_at),
			waits_for: Vec::new(),
		};
		Issue { row, depends_on }
	}
}

fn time_text(time: DateTime<Utc>) -> String {
	time.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// The issues named under "Depends on", as the board names them. It can be a
/// heading or a line that starts with the words.
fn depends_on(body: &str, repo: &str, owner_repo: &str) -> Vec<String> {
	let server = repo.strip_suffix(owner_repo).unwrap_or_default();
	let mut is_under_heading = false;
	let mut found = Vec::new();
	for line in body.lines() {
		let words = line.trim_start_matches(['#', '*', '_', '-', ' ', '\t']).to_lowercase();
		let starts_it = words.starts_with("depends on");
		if line.trim_start().starts_with('#') && !starts_it && line.trim_start().trim_start_matches('#').starts_with(' ') {
			is_under_heading = false;
			continue;
		}
		if starts_it {
			is_under_heading = line.trim_start().starts_with('#');
		}
		if !starts_it && !is_under_heading {
			continue;
		}
		for (name, number) in references(line) {
			let key = match name {
				"" => issue_key(repo, number),
				other => issue_key(&format!("{server}{other}"), number),
			};
			if !found.contains(&key) {
				found.push(key);
			}
		}
	}
	found
}

/// `#12` and `owner/name#12` in a line, as the name before and the number.
fn references(line: &str) -> Vec<(&str, u32)> {
	line
		.match_indices('#')
		.filter_map(|(at, _)| {
			let digits = &line[at + 1..];
			let end = digits
				.find(|character: char| !character.is_ascii_digit())
				.unwrap_or(digits.len());
			let number = digits[..end].parse().ok()?;
			let start = line[..at]
				.rfind(|character: char| !(character.is_ascii_alphanumeric() || "-_./".contains(character)))
				.map_or(0, |before| {
					before + line[before..].chars().next().map_or(1, char::len_utf8)
				});
			let name = &line[start..at];
			(name.is_empty() || is_repo_path(name)).then_some((name, number))
		})
		.collect()
}

// ---------------------------------------------------------------
// The workspace's repositories.
// ---------------------------------------------------------------

/// An issue as the board keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
	pub row: IssueRow,
	/// Keys of the issues it names as needed first, open or not.
	pub depends_on: Vec<String>,
}

/// A repository of the workspace, and how to reach it or why we can't.
#[derive(Debug, Clone)]
pub struct Project {
	pub shown: IssueRepo,
	pub source: Result<ForgeRemote, String>,
}

impl Project {
	/// GitHub counts requests, so its repositories are read less often.
	pub fn is_counted(&self) -> bool {
		self
			.source
			.as_ref()
			.is_ok_and(|remote| remote.kind == ForgeKind::GitHub)
	}
}

/// The `origin` of each project folder, each repository once.
pub async fn projects(folders: Vec<String>) -> Result<Vec<Project>, String> {
	tokio::task::spawn_blocking(move || projects_of(folders, origin_of))
		.await
		.map_err(|err| format!("looking for the workspace's repositories stopped: {err}"))
}

fn projects_of(folders: Vec<String>, origin_of: impl Fn(&Utf8Path) -> Option<Origin>) -> Vec<Project> {
	let mut seen = HashSet::new();
	let mut projects = Vec::new();
	for folder_path in folders {
		let Some(origin) = origin_of(Utf8Path::new(&folder_path)) else {
			continue;
		};
		let (id, name, source) = source_of(origin, &folder_path);
		if !seen.insert(id.to_lowercase()) {
			continue;
		}
		let shown = IssueRepo {
			id,
			name,
			folder_path,
			error: None,
		};
		projects.push(Project { shown, source });
	}
	projects
}

/// The repository's id and name, and how to reach it.
fn source_of(origin: Origin, folder_path: &str) -> (String, String, Result<ForgeRemote, String>) {
	let no_repository = || Err("The address of its origin does not name a repository.".to_owned());
	match origin {
		// It has no name of its own that we can show.
		Origin::Unreadable => {
			let reason = "Rook can't read the address of its origin.".to_owned();
			(folder_path.to_owned(), folder_path.to_owned(), Err(reason))
		}
		Origin::Unknown { host, owner_repo } => {
			let source = if is_repo_path(&owner_repo) {
				Err(format!(
					"Rook has no login for {host}. For a Forgejo server, put its address in ~/.config/forgejo/url and an access token in ~/.config/forgejo/token, and let only your own user change or read them."
				))
			} else {
				no_repository()
			};
			(format!("{host}/{owner_repo}"), owner_repo, source)
		}
		Origin::Known(remote) => {
			let id = remote.web_base.trim_start_matches("https://").to_owned();
			let name = remote.owner_repo.clone();
			let source = if is_repo_path(&name) {
				Ok(remote)
			} else {
				no_repository()
			};
			(id, name, source)
		}
	}
}

/// `owner/name` and nothing else.
fn is_repo_path(path: &str) -> bool {
	is_plain_path(path) && path.split('/').count() == 2
}

// ---------------------------------------------------------------
// Reading.
// ---------------------------------------------------------------

/// What was read of a repository, and from when to ask for changes.
#[derive(Debug)]
pub struct Reading {
	pub issues: Vec<Issue>,
	pub mark: DateTime<Utc>,
}

/// Everything on the board, or with `since` only what changed from then on.
pub async fn read(project: &Project, since: Option<DateTime<Utc>>) -> Result<Reading, String> {
	let remote = project.source.as_ref().map_err(Clone::clone)?;
	let deadline = since.map_or(DEADLINE, |_| CHANGES_DEADLINE);
	let oldest_done = Utc::now() - Duration::days(DONE_DAYS);
	within(deadline, remote, async {
		let (issues, asked_at) = match since {
			Some(since) => read_changes(remote, since).await?,
			None => read_all(remote, oldest_done).await?,
		};
		let mark = mark_of(&issues, since, asked_at);
		let issues = issues
			.into_iter()
			.filter(|issue| issue.pull_request.is_none())
			.filter(|issue| issue.is_open() || issue.closed_at.is_some_and(|closed| closed >= oldest_done))
			.map(|issue| issue.into_issue(&project.shown.id, remote))
			.collect();
		Ok(Reading { issues, mark })
	})
	.await
}

async fn within<Done>(
	deadline: Wait,
	remote: &ForgeRemote,
	work: impl Future<Output = Result<Done, String>>,
) -> Result<Done, String> {
	tokio::time::timeout(deadline, work).await.unwrap_or_else(|_| {
		Err(format!(
			"{} took longer than {} seconds.",
			remote.host,
			deadline.as_secs()
		))
	})
}

/// The last change that was seen, but never later than the first answer: an
/// issue can change after its page was read, and before a later page was.
fn mark_of(issues: &[RawIssue], since: Option<DateTime<Utc>>, asked_at: Option<DateTime<Utc>>) -> DateTime<Utc> {
	let limit = asked_at.unwrap_or_else(|| Utc::now() - Duration::minutes(CLOCK_SLACK_MINUTES));
	let seen = issues.iter().map(|issue| issue.updated_at).max();
	let mark = seen.or(since).map_or(limit, |seen| seen.min(limit));
	since.map_or(mark, |since| mark.max(since))
}

type Listing<Row> = (Vec<Row>, Option<DateTime<Utc>>);

/// Everything that changed at `since` or later. An issue that changes while we
/// read only moves others to a later page, so once is enough.
async fn read_changes(remote: &ForgeRemote, since: DateTime<Utc>) -> Result<Listing<RawIssue>, String> {
	read_issues(remote, &format!("state=all&since={}", time_text(since))).await
}

/// The open issues and the closed ones that changed since `oldest_done`.
///
/// An issue that closes while we read moves the later ones up a page, past the
/// one we ask for next. So we read again until nothing new turns up.
async fn read_all(remote: &ForgeRemote, oldest_done: DateTime<Utc>) -> Result<Listing<RawIssue>, String> {
	// `since` goes by the last change, which is never before the closing.
	let closed = format!("state=closed&since={}", time_text(oldest_done));
	let mut found = HashMap::new();
	let mut asked_at = None;
	for _ in 0..MAX_READS {
		let ((open, at), (closed, _)) = tokio::try_join!(read_issues(remote, "state=open"), read_issues(remote, &closed))?;
		// What changed after the last round can be missed only by that round.
		asked_at = at;
		if !keep_latest(&mut found, open.into_iter().chain(closed)) {
			break;
		}
	}
	Ok((found.into_values().collect(), asked_at))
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

async fn read_issues(remote: &ForgeRemote, query: &str) -> Result<Listing<RawIssue>, String> {
	// Oldest first, so that an issue made while we read lands on the last page.
	let order = match remote.kind {
		ForgeKind::Forgejo => "type=issues&sort=oldest",
		ForgeKind::GitHub => "sort=created&direction=asc",
	};
	read_pages(remote, &format!("issues?{order}&{query}"), MAX_PAGES).await
}

/// Every page of one of the repository's listings, and when the server gave the
/// first. Most servers say how many rows there are. A server can give fewer
/// than we ask for, so without that only a page shorter than the first, or an
/// empty one, is the last.
async fn read_pages<Row: DeserializeOwned>(
	remote: &ForgeRemote,
	listing: &str,
	max_pages: usize,
) -> Result<Listing<Row>, String> {
	let mut rows: Vec<Row> = Vec::new();
	let mut first_length = 0;
	let mut asked_at = None;
	let sign = if listing.contains('?') { '&' } else { '?' };
	// The most each gives. A Forgejo's owner can set another number.
	let size = match remote.kind {
		ForgeKind::Forgejo => "limit=50",
		ForgeKind::GitHub => "per_page=100",
	};
	for page in 1..=max_pages {
		let path = format!("/repos/{}/{listing}{sign}{size}&page={page}", remote.owner_repo);
		let answer = server_ask(remote, &path, Ask::Get).await?;
		let more: Option<Vec<Row>> = read_json(remote, answer.value)?;
		let more = more.unwrap_or_default();
		let length = more.len();
		rows.extend(more);
		if page == 1 {
			(first_length, asked_at) = (length, answer.given_at);
		}
		let has_all = answer.total.is_some_and(|total| rows.len() >= total);
		if has_all || length == 0 || length < first_length {
			return Ok((rows, asked_at));
		}
	}
	Err(format!(
		"{} has more than Rook reads ({} so far)",
		remote.owner_repo,
		rows.len()
	))
}

fn read_json<Wanted: DeserializeOwned>(remote: &ForgeRemote, value: Value) -> Result<Wanted, String> {
	serde_json::from_value(value).map_err(|err| format!("{} sent something Rook can't read: {err}", remote.host))
}

fn issue_path(remote: &ForgeRemote, number: u32) -> String {
	format!("/repos/{}/issues/{number}", remote.owner_repo)
}

/// The issue as it is on the server now. Never a pull request.
async fn read_one(remote: &ForgeRemote, number: u32) -> Result<RawIssue, String> {
	let answer = server_ask(remote, &issue_path(remote, number), Ask::Get).await?;
	let issue: RawIssue = read_json(remote, answer.value)?;
	if issue.pull_request.is_some() {
		return Err(format!("#{number} is a pull request."));
	}
	Ok(issue)
}

pub async fn read_text(project: &Project, number: u32) -> Result<IssueText, String> {
	let remote = project.source.as_ref().map_err(Clone::clone)?;
	within(DEADLINE, remote, async {
		let issue = read_one(remote, number).await?;
		let (comments, _) = match issue.comments {
			0 => Default::default(),
			_ => read_pages::<RawComment>(remote, &format!("issues/{number}/comments"), MAX_PAGES).await?,
		};
		Ok(IssueText {
			repo: project.shown.id.clone(),
			number,
			url: format!("{}/issues/{number}", remote.web_base),
			open: issue.is_open(),
			author: issue.user.map(|user| user.login),
			created_at: issue.created_at.map(time_text).unwrap_or_default(),
			labels: shown_labels(issue.labels),
			milestone: issue.milestone.map(|milestone| milestone.title),
			assignees: names(issue.assignees),
			words: IssueWords {
				title: issue.title,
				body: plain_lines(issue.body),
			},
			comments: comments.into_iter().map(comment_of).collect(),
		})
	})
	.await
}

fn comment_of(comment: RawComment) -> ConversationComment {
	ConversationComment {
		author: comment.user.map(|user| user.login),
		body: comment.body.unwrap_or_default(),
		created_at: time_text(comment.created_at),
		url: comment.html_url,
		review: None,
	}
}

/// Text written on a website has `\r\n` line ends, and a text field has not.
/// Left as they are, every issue would look changed.
fn plain_lines(body: Option<String>) -> String {
	body.unwrap_or_default().replace("\r\n", "\n")
}

/// The labels and open milestones of a repository.
pub async fn options(project: &Project) -> Result<IssueOptions, String> {
	let remote = project.source.as_ref().map_err(Clone::clone)?;
	within(DEADLINE, remote, async {
		let ((labels, _), milestones) = tokio::try_join!(
			read_pages::<RawLabel>(remote, "labels", MAX_PAGES),
			read_milestones(remote)
		)?;
		Ok(IssueOptions {
			labels: shown_labels(Some(labels)),
			milestones: milestones.into_iter().map(|milestone| milestone.title).collect(),
		})
	})
	.await
}

async fn read_milestones(remote: &ForgeRemote) -> Result<Vec<RawMilestone>, String> {
	Ok(read_pages(remote, "milestones?state=open", MAX_PAGES).await?.0)
}

// ---------------------------------------------------------------
// Changing. Each function returns what the server has afterwards.
// ---------------------------------------------------------------

/// The column labels that the repository lacks.
pub async fn missing_labels(project: &Project) -> Result<Vec<&'static ColumnLabel>, String> {
	let remote = project.source.as_ref().map_err(Clone::clone)?;
	within(DEADLINE, remote, async {
		let (known, _) = read_pages::<RawLabel>(remote, "labels", MAX_PAGES).await?;
		Ok(
			COLUMN_LABELS
				.iter()
				.filter(|label| known.iter().all(|known| known.name != label.name))
				.collect(),
		)
	})
	.await
}

pub async fn create_labels(project: &Project, missing: &[&ColumnLabel]) -> Result<(), String> {
	let remote = project.source.as_ref().map_err(Clone::clone)?;
	let path = format!("/repos/{}/labels", remote.owner_repo);
	for label in missing {
		let mut text = json!({ "name": label.name, "color": label.color, "description": label.about });
		// Forgejo then allows an issue only one of them.
		if remote.kind == ForgeKind::Forgejo {
			text["exclusive"] = true.into();
		}
		server_ask(remote, &path, Ask::Post(&text)).await?;
	}
	Ok(())
}

/// The issue as the board shows it.
pub async fn look(project: &Project, number: u32) -> Result<Issue, String> {
	let remote = project.source.as_ref().map_err(Clone::clone)?;
	within(DEADLINE, remote, async {
		Ok(read_one(remote, number).await?.into_issue(&project.shown.id, remote))
	})
	.await
}

/// Put an issue in a column. The labels this needs must be there. A closed one
/// is left as it is unless the owner wants it `reopened`.
pub async fn move_to(project: &Project, number: u32, column: IssueColumn, reopened: bool) -> Result<Issue, String> {
	let remote = project.source.as_ref().map_err(Clone::clone)?;
	within(DEADLINE, remote, async {
		let issue = read_one(remote, number).await?;
		if !issue.is_open() && !reopened {
			return Ok(issue.into_issue(&project.shown.id, remote));
		}
		if column == IssueColumn::Done {
			set_state(remote, number, "closed").await?;
		} else {
			let was_open = issue.is_open();
			set_column_label(remote, number, issue.labels.unwrap_or_default(), column).await?;
			if !was_open {
				set_state(remote, number, "open").await?;
			}
		}
		Ok(read_one(remote, number).await?.into_issue(&project.shown.id, remote))
	})
	.await
}

/// Adds the column's label first, so that a failure halfway leaves the issue
/// somewhere. The others go one at a time: sending the whole set would undo a
/// label that someone else just added.
async fn set_column_label(
	remote: &ForgeRemote,
	number: u32,
	mut labels: Vec<RawLabel>,
	column: IssueColumn,
) -> Result<(), String> {
	let wanted = COLUMN_LABELS.iter().find(|label| label.column == column);
	if let Some(wanted) = wanted {
		labels = add_labels(remote, number, &[wanted.name.to_owned()]).await?;
	}
	for label in labels.iter().filter(|label| is_column_label(&label.name)) {
		if wanted.is_none_or(|wanted| label.name != wanted.name) {
			remove_label(remote, number, label).await?;
		}
	}
	Ok(())
}

async fn set_state(remote: &ForgeRemote, number: u32, state: &str) -> Result<(), String> {
	let text = json!({ "state": state });
	server_ask(remote, &issue_path(remote, number), Ask::Patch(&text)).await?;
	Ok(())
}

/// The issue's labels afterwards. Forgejo says nothing about a label it does
/// not know, so we look.
async fn add_labels(remote: &ForgeRemote, number: u32, names: &[String]) -> Result<Vec<RawLabel>, String> {
	let path = format!("{}/labels", issue_path(remote, number));
	let answer = server_ask(remote, &path, Ask::Post(&json!({ "labels": names }))).await?;
	let labels: Option<Vec<RawLabel>> = read_json(remote, answer.value)?;
	let labels = labels.unwrap_or_default();
	match names
		.iter()
		.find(|name| labels.iter().all(|label| label.name != **name))
	{
		Some(name) => Err(format!("{} did not add the label {name}.", remote.host)),
		None => Ok(labels),
	}
}

async fn remove_label(remote: &ForgeRemote, number: u32, label: &RawLabel) -> Result<(), String> {
	let which = match remote.kind {
		ForgeKind::Forgejo => label.id.to_string(),
		ForgeKind::GitHub => url_part(&label.name),
	};
	let path = format!("{}/labels/{which}", issue_path(remote, number));
	server_ask(remote, &path, Ask::Delete).await?;
	Ok(())
}

/// A name as one part of an address.
fn url_part(name: &str) -> String {
	name
		.bytes()
		.map(|byte| match byte {
			b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
			_ => format!("%{byte:02X}"),
		})
		.collect()
}

async fn milestone_number(remote: &ForgeRemote, title: &str) -> Result<u64, String> {
	read_milestones(remote)
		.await?
		.into_iter()
		.find(|milestone| milestone.title == title)
		.map(|milestone| match remote.kind {
			ForgeKind::Forgejo => milestone.id,
			ForgeKind::GitHub => milestone.number,
		})
		.ok_or_else(|| format!("{} has no open milestone {title}.", remote.owner_repo))
}

fn refuse_column_labels(names: &[String]) -> Result<(), String> {
	match names.iter().find(|name| is_column_label(name)) {
		Some(name) => Err(format!("{name} says the column. Move the card instead.")),
		None => Ok(()),
	}
}

/// Make an issue. Returns its number, and what went wrong after it was made.
pub async fn create(project: &Project, draft: &IssueDraft) -> Result<(u32, Option<String>), String> {
	let remote = project.source.as_ref().map_err(Clone::clone)?;
	refuse_column_labels(&draft.labels)?;
	let number = within(DEADLINE, remote, async {
		// Looked up first, so that nothing is made when it is wrong.
		let mut text = json!({ "title": draft.words.title, "body": draft.words.body });
		if let Some(title) = &draft.milestone {
			text["milestone"] = milestone_number(remote, title).await?.into();
		}
		let path = format!("/repos/{}/issues", remote.owner_repo);
		let made: RawIssue = read_json(remote, server_ask(remote, &path, Ask::Post(&text)).await?.value)?;
		Ok(made.number)
	})
	.await?;
	if draft.labels.is_empty() {
		return Ok((number, None));
	}
	// From here on no failure: trying again would make a second one.
	let labelled = within(DEADLINE, remote, add_labels(remote, number, &draft.labels)).await;
	let problem = labelled.err().map(|err| format!("Made without its labels: {err}"));
	Ok((number, problem))
}

/// Save a new title and description, unless someone changed them since the
/// owner saw `was`. Then nothing is saved, and theirs is returned.
///
/// The server can't check this itself, so a change between our look and our
/// save is still overwritten.
pub async fn edit(
	project: &Project,
	number: u32,
	was: &IssueWords,
	now: &IssueWords,
) -> Result<Option<IssueWords>, String> {
	let remote = project.source.as_ref().map_err(Clone::clone)?;
	within(DEADLINE, remote, async {
		let issue = read_one(remote, number).await?;
		let theirs = IssueWords {
			title: issue.title,
			body: plain_lines(issue.body),
		};
		// A second try of a save whose answer was lost finds its own words.
		if theirs != *was && theirs != *now {
			return Ok(Some(theirs));
		}
		let text = json!({ "title": now.title, "body": now.body });
		server_ask(remote, &issue_path(remote, number), Ask::Patch(&text)).await?;
		Ok(None)
	})
	.await
}

/// Change labels and milestone. Labels one at a time, as in a move.
pub async fn sort(project: &Project, request: &IssueSortRequest) -> Result<(), String> {
	let remote = project.source.as_ref().map_err(Clone::clone)?;
	refuse_column_labels(&request.add_labels)?;
	refuse_column_labels(&request.remove_labels)?;
	within(DEADLINE, remote, async {
		let issue = read_one(remote, request.number).await?;
		if !request.add_labels.is_empty() {
			add_labels(remote, request.number, &request.add_labels).await?;
		}
		for label in issue.labels.unwrap_or_default() {
			if request.remove_labels.contains(&label.name) {
				remove_label(remote, request.number, &label).await?;
			}
		}
		if let Some(title) = &request.milestone {
			let milestone = match (title.as_str(), remote.kind) {
				("", ForgeKind::Forgejo) => 0.into(),
				("", ForgeKind::GitHub) => Value::Null,
				(title, _) => milestone_number(remote, title).await?.into(),
			};
			let text = json!({ "milestone": milestone });
			server_ask(remote, &issue_path(remote, request.number), Ask::Patch(&text)).await?;
		}
		Ok(())
	})
	.await
}

pub async fn comment(project: &Project, number: u32, body: &str) -> Result<(), String> {
	let remote = project.source.as_ref().map_err(Clone::clone)?;
	within(DEADLINE, remote, async {
		read_one(remote, number).await?;
		let path = format!("{}/comments", issue_path(remote, number));
		server_ask(remote, &path, Ask::Post(&json!({ "body": body }))).await?;
		Ok(())
	})
	.await
}

#[cfg(test)]
mod tests;
