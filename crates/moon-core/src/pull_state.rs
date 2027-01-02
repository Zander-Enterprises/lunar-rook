//! Asks the forge whether a pull request a chat printed is still open
//! ([ADR 0211](../../../specs/decisions/0211-pull-requests-in-the-queue.md)).

use std::time::Duration;

use camino::Utf8Path;
use chrono::DateTime;
use serde_json::Value;

use crate::forge::{self, Ask, ForgeKind, ForgeRemote, Origin};

const TIMEOUT: Duration = Duration::from_secs(10);
const TITLE_CHARS: usize = 200;
const WHY_CHARS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullState {
	Open,
	Merged,
	Closed,
}

/// What the forge says of a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullSummary {
	pub state: PullState,
	pub title: String,
	pub opened_at_ms: i64,
}

/// A pull request of a project's own repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPull {
	remote: ForgeRemote,
	number: u64,
}

impl ProjectPull {
	/// The pull request `printed` names, if it is one of the project's `origin`.
	/// An agent printed it, so only its number is used.
	pub fn find(project: &Utf8Path, printed: &str) -> Option<Self> {
		Self::of_origin(forge::origin_of(project)?, printed)
	}

	fn of_origin(origin: Origin, printed: &str) -> Option<Self> {
		let Origin::Known(remote) = origin else {
			return None;
		};
		if !forge::is_plain_path(&remote.owner_repo) {
			return None;
		}
		let number = number_in(&remote, printed)?;
		Some(Self { remote, number })
	}

	/// Built from the project's own remote.
	pub fn url(&self) -> String {
		let pages = pages_of(self.remote.kind);
		format!("{}/{pages}/{}", self.remote.web_base, self.number)
	}

	/// The error is short, to be shown.
	pub async fn look_up(&self) -> Result<PullSummary, String> {
		self.look_up_within(TIMEOUT).await
	}

	async fn look_up_within(&self, limit: Duration) -> Result<PullSummary, String> {
		let path = format!("/repos/{}/pulls/{}", self.remote.owner_repo, self.number);
		let asked = forge::server_ask(&self.remote, &path, Ask::Get);
		let answer = tokio::time::timeout(limit, asked)
			.await
			.map_err(|_| format!("{} did not answer in time", self.remote.host))?
			.map_err(|why| why.chars().take(WHY_CHARS).collect::<String>())?;
		summary_of(&answer.value).ok_or_else(|| format!("{} gave no readable answer", self.remote.host))
	}
}

fn pages_of(kind: ForgeKind) -> &'static str {
	match kind {
		ForgeKind::GitHub => "pull",
		ForgeKind::Forgejo => "pulls",
	}
}

/// The number, if `printed` is exactly a pull request page of `remote`.
fn number_in(remote: &ForgeRemote, printed: &str) -> Option<u64> {
	let base = printed.get(..remote.web_base.len())?;
	if !base.eq_ignore_ascii_case(&remote.web_base) {
		return None;
	}
	let digits = printed[remote.web_base.len()..]
		.strip_prefix('/')?
		.strip_prefix(pages_of(remote.kind))?
		.strip_prefix('/')?;
	// `parse` alone would take a sign.
	if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
		return None;
	}
	digits.parse().ok()
}

/// An answer with anything missing is none.
fn summary_of(answer: &Value) -> Option<PullSummary> {
	let state = match (answer["state"].as_str()?, answer["merged"].as_bool()?) {
		(_, true) => PullState::Merged,
		("open", false) => PullState::Open,
		("closed", false) => PullState::Closed,
		_ => return None,
	};
	let title = answer["title"].as_str()?.chars().take(TITLE_CHARS).collect();
	let opened = DateTime::parse_from_rfc3339(answer["created_at"].as_str()?).ok()?;
	Some(PullSummary {
		state,
		title,
		opened_at_ms: opened.timestamp_millis(),
	})
}

#[cfg(test)]
mod tests {
	use serde_json::json;

	use super::*;
	use crate::forge::testing::{answer, remote_on, serve};

	const OPENED_MS: i64 = 1_798_711_200_000;

	fn body(state: &str, merged: bool) -> String {
		json!({ "state": state, "merged": merged, "title": "Keep it", "created_at": "2026-12-31T10:00:00Z" }).to_string()
	}

	fn pull(root: &str, printed: &str) -> Option<ProjectPull> {
		ProjectPull::of_origin(Origin::Known(remote_on(root)), printed)
	}

	/// Addresses that are not a pull request page under `base`, a `web_base`.
	fn not_the_projects(base: &str) -> Vec<String> {
		let (scheme, rest) = base.split_once("://").unwrap();
		let (host, path) = rest.split_once('/').unwrap();
		let root = format!("{scheme}://{host}");
		let mut wrong = vec![
			format!("ftp://{host}/{path}/pulls/7"),
			format!("{scheme}://evil.example/{path}/pulls/7"),
			format!("{scheme}://{host}.evil.com/{path}/pulls/7"),
			format!("{scheme}://user@{host}/{path}/pulls/7"),
			format!("{scheme}://{host}@evil.com/{path}/pulls/7"),
			format!("{scheme}://{host}1/{path}/pulls/7"),
			format!("{scheme}://{host}:443/{path}/pulls/7"),
			format!("{root}/elsewhere/{path}/pulls/7"),
			format!("{root}//{path}/pulls/7"),
			format!(" {base}/pulls/7"),
		];
		let owner_and_repo = path.rsplit_once("team/app").unwrap().0;
		for other in ["other/app", "team/other", "team/app2", "team/appx", "team%2Fapp"] {
			wrong.push(format!("{root}/{owner_and_repo}{other}/pulls/7"));
		}
		for end in [
			"",
			"/pulls",
			"/pulls/",
			"/pull/7",
			"/issues/7",
			"/pulls/7?x=1",
			"/pulls/7#a",
			"/pulls/7/",
			"/pulls/7/files",
			"/pulls/7/..",
			"/pulls/7 x",
			"/pulls/7.",
			"/pulls/7x",
			"/pulls/x",
			"/pulls/-7",
			"/pulls/+7",
			"/pulls/%37",
			"/pulls/٧",
			"/pulls/99999999999999999999",
			"/../app/pulls/7",
			"x/pulls/7",
		] {
			wrong.push(format!("{base}{end}"));
		}
		wrong
	}

	#[test]
	fn only_a_page_of_the_projects_own_repository_is_taken() {
		let root = "https://git.example.com/git";
		let base = format!("{root}/team/app");
		for printed in not_the_projects(&base) {
			assert_eq!(pull(root, &printed), None, "{printed}");
		}
		for printed in [
			"http://git.example.com/git/team/app/pulls/7",
			"https://git.example.com/team/app/pulls/7",
		] {
			assert_eq!(pull(root, printed), None, "{printed}");
		}
		for printed in [
			"https://git.example.com/git/team/app/pulls/7",
			"https://GIT.example.com/git/Team/APP/pulls/007",
		] {
			let found = pull(root, printed).unwrap();
			assert_eq!(found.url(), format!("{base}/pulls/7"));
		}
		assert_eq!(pull(root, "é"), None);
	}

	#[tokio::test]
	async fn no_other_address_is_asked_and_the_login_goes_to_the_origin() {
		let (root, asked) = serve(vec![answer("200 OK", "", &body("open", false))]).await;
		let other = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
		let elsewhere = format!("http://{}", other.local_addr().unwrap());
		let mut wrong = not_the_projects(&format!("{root}/team/app"));
		wrong.push(format!("{elsewhere}/team/app/pulls/7"));
		for printed in wrong {
			if let Some(found) = pull(&root, &printed) {
				panic!("{printed} would be asked about as {}", found.url());
			}
		}

		let found = pull(&root, &format!("{root}/team/app/pulls/7")).unwrap();
		let summary = found.look_up().await.unwrap();

		let expected = PullSummary {
			state: PullState::Open,
			title: "Keep it".into(),
			opened_at_ms: OPENED_MS,
		};
		assert_eq!(summary, expected);
		let asked = asked.await.unwrap();
		assert!(asked[0].starts_with("GET /api/v1/repos/team/app/pulls/7 "), "{asked:?}");
		assert!(asked[0].to_lowercase().contains("authorization: token test"));
		let reached = tokio::time::timeout(Duration::from_millis(100), other.accept()).await;
		assert!(reached.is_err(), "the other server was asked");
	}

	#[test]
	fn an_answer_says_open_merged_or_closed() {
		let read = |body: String| summary_of(&serde_json::from_str(&body).unwrap()).map(|found| found.state);
		assert_eq!(read(body("open", false)), Some(PullState::Open));
		assert_eq!(read(body("closed", false)), Some(PullState::Closed));
		assert_eq!(read(body("closed", true)), Some(PullState::Merged));
		assert_eq!(read(body("locked", false)), None);
		let full: Value = serde_json::from_str(&body("open", false)).unwrap();
		for field in ["state", "merged", "title", "created_at"] {
			let mut missing = full.clone();
			missing.as_object_mut().unwrap().remove(field);
			assert_eq!(summary_of(&missing), None, "{field}");
		}
		let mut undated = full.clone();
		undated["created_at"] = json!("yesterday");
		assert_eq!(summary_of(&undated), None);
		let mut long = full;
		long["title"] = json!("é".repeat(TITLE_CHARS + 1));
		assert_eq!(summary_of(&long).unwrap().title.chars().count(), TITLE_CHARS);
	}

	#[tokio::test]
	async fn an_answer_that_is_no_use_says_why() {
		for (status, sent, why) in [
			("200 OK", "{}", "no readable answer"),
			("200 OK", "<p>", "bad JSON"),
			("401 Unauthorized", "{}", "401"),
			("404 Not Found", r#"{"message":"gone"}"#, "404: gone"),
		] {
			let (root, _asked) = serve(vec![answer(status, "", sent)]).await;
			let found = pull(&root, &format!("{root}/team/app/pulls/7")).unwrap();
			let err = found.look_up().await.unwrap_err();
			assert!(err.contains(why), "{err}");
			assert!(!err.contains("token test"), "{err}");
		}
		let down = "http://127.0.0.1:1";
		let found = pull(down, &format!("{down}/team/app/pulls/7")).unwrap();
		assert!(found.look_up().await.is_err());
		// Accepted by the system, and never answered.
		let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
		let slow = format!("http://{}", silent.local_addr().unwrap());
		let found = pull(&slow, &format!("{slow}/team/app/pulls/7")).unwrap();
		let limit = Duration::from_millis(200);
		let err = found.look_up_within(limit).await.unwrap_err();
		assert!(err.contains("did not answer in time"), "{err}");
	}

	#[test]
	fn the_projects_folder_says_which_server() {
		let dir = tempfile::TempDir::new().unwrap();
		let project = Utf8Path::from_path(dir.path()).unwrap();
		let printed = "https://github.com/team/app/pull/7";
		assert_eq!(ProjectPull::find(project, printed), None, "no origin");
		std::fs::create_dir(project.join(".git")).unwrap();
		let origin = |url: &str| {
			let config = format!("[remote \"origin\"]\n\turl = {url}\n");
			std::fs::write(project.join(".git/config"), config).unwrap();
		};

		origin("git@github.com:team/app.git");
		let found = ProjectPull::find(project, printed).unwrap();
		assert_eq!(found.url(), printed);
		assert_eq!(ProjectPull::find(project, "https://github.com/team/app/pulls/7"), None);

		for url in [
			"git@unknown.invalid:team/app.git",
			"ftp://github.com/team/app",
			"/srv/team/app",
		] {
			origin(url);
			assert_eq!(ProjectPull::find(project, printed), None, "{url}");
		}
		origin("git@github.com:team/../app.git");
		let climbing = "https://github.com/team/../app/pull/7";
		assert_eq!(ProjectPull::find(project, climbing), None);
	}
}
