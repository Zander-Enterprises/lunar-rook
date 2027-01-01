//! Merges a reviewed pull request, and only at the commit that was reviewed
//! ([ADR 0201](../../../specs/decisions/0201-review-and-merge.md)). The URL
//! comes from an agent's output, so nothing in it is trusted.

use std::process::Stdio;
use std::time::Duration;

use camino::Utf8Path;
use moon_protocol::review::{PrAction, PrMergeMethod};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;

const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Forge {
	Forgejo,
	GitHub,
}

#[derive(Debug, PartialEq, Eq)]
struct PullRequest {
	forge: Forge,
	host: String,
	owner: String,
	repo: String,
	number: u64,
}

/// Squashes the pull request at `url` into its base, if it is one of the project's
/// own repository and its head is still `head`. `forgejo_api` is the command that
/// holds the Forgejo sign-in. The error says why nothing was merged.
pub async fn merge(project: &Utf8Path, url: &str, head: &str, forgejo_api: &str) -> Result<(), String> {
	let pull_request = parse(url)?;
	if !is_commit(head) {
		return Err("the reviewed commit is not a commit id".to_owned());
	}
	check_is_the_projects(project, &pull_request)
		.await
		.map_err(LookUpError::why)?;
	match pull_request.forge {
		Forge::Forgejo => merge_on_forgejo(&pull_request, head, forgejo_api).await,
		Forge::GitHub => {
			let action = PrAction::Merge {
				method: PrMergeMethod::Squash,
				head_sha: head.to_owned(),
			};
			crate::pull_request::act(url, &action)
				.await
				.map_err(|err| err.to_string())
		}
	}
}

/// What the forge says of a pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PullRequestState {
	pub is_open: bool,
	/// The branch it is of, and the commit it is at.
	pub branch: String,
	pub head: String,
	pub is_default_branch: bool,
}

/// Why there is no state. Only the first means the address is not worth asking about again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookUpError {
	NotTheProjects(String),
	Unreachable(String),
}

impl LookUpError {
	fn why(self) -> String {
		match self {
			Self::NotTheProjects(why) | Self::Unreachable(why) => why,
		}
	}
}

/// Asks the forge about the pull request at `url`, if it is one of the project's
/// own repository. Each call to the forge has a time limit.
pub async fn look_up(project: &Utf8Path, url: &str, forgejo_api: &str) -> Result<PullRequestState, LookUpError> {
	let gh = moon_container::resolve_host_gh().unwrap_or_else(|| "gh".into());
	look_up_with(project, url, forgejo_api, &gh.to_string_lossy()).await
}

async fn look_up_with(
	project: &Utf8Path,
	url: &str,
	forgejo_api: &str,
	gh: &str,
) -> Result<PullRequestState, LookUpError> {
	let pull_request = parse(url).map_err(LookUpError::NotTheProjects)?;
	check_is_the_projects(project, &pull_request).await?;
	let found = match pull_request.forge {
		Forge::Forgejo => look_up_on_forgejo(&pull_request, forgejo_api).await,
		Forge::GitHub => look_up_on_github(&pull_request, url, gh).await,
	};
	found.map_err(LookUpError::Unreachable)
}

async fn look_up_on_forgejo(pull_request: &PullRequest, forgejo_api: &str) -> Result<PullRequestState, String> {
	let found = read_from_forgejo(pull_request, forgejo_api).await?;
	let named = found["head"]["ref"].as_str().unwrap_or_default();
	// Once the branch is deleted, `ref` names the pull request and `label` keeps the branch.
	let branch = match named.starts_with("refs/pull/") {
		true => found["head"]["label"]
			.as_str()
			.and_then(|label| label.rsplit(':').next()),
		false => Some(named),
	};
	state_of(
		found["state"] == "open",
		branch,
		found["head"]["sha"].as_str(),
		found["base"]["repo"]["default_branch"].as_str(),
	)
}

async fn look_up_on_github(pull_request: &PullRequest, url: &str, gh: &str) -> Result<PullRequestState, String> {
	let read = |printed: String| {
		serde_json::from_str::<Value>(&printed).map_err(|_| "the forge gave no readable answer".to_owned())
	};
	let fields = "state,headRefName,headRefOid";
	let found = read(call(gh, &["pr", "view", url, "--json", fields], None).await?)?;
	let repository = format!("{}/{}", pull_request.owner, pull_request.repo);
	let args = ["repo", "view", &repository, "--json", "defaultBranchRef"];
	let home = read(call(gh, &args, None).await?)?;
	state_of(
		found["state"] == "OPEN",
		found["headRefName"].as_str(),
		found["headRefOid"].as_str(),
		home["defaultBranchRef"]["name"].as_str(),
	)
}

/// A state with anything missing is no answer.
fn state_of(
	is_open: bool,
	branch: Option<&str>,
	head: Option<&str>,
	default_branch: Option<&str>,
) -> Result<PullRequestState, String> {
	let (Some(branch), Some(head), Some(default_branch)) = (branch, head, default_branch) else {
		return Err("the forge gave no readable answer".to_owned());
	};
	if branch.is_empty() || !is_commit(head) {
		return Err("the forge gave no readable answer".to_owned());
	}
	Ok(PullRequestState {
		is_open,
		branch: branch.to_owned(),
		head: head.to_owned(),
		is_default_branch: branch == default_branch,
	})
}

/// Owner, repository and number are read from the end: a forge may be served under a path.
fn parse(url: &str) -> Result<PullRequest, String> {
	let refused = || format!("`{url}` is not a pull request address");
	let rest = url.strip_prefix("https://").ok_or_else(refused)?;
	let mut parts: Vec<&str> = rest.split('/').collect();
	let (Some(number), Some(kind), Some(repo), Some(owner)) = (parts.pop(), parts.pop(), parts.pop(), parts.pop()) else {
		return Err(refused());
	};
	let host = parts.first().copied().unwrap_or_default();
	let forge = match (kind, host) {
		("pulls", _) => Forge::Forgejo,
		("pull", "github.com") if parts.len() == 1 => Forge::GitHub,
		_ => return Err(refused()),
	};
	let is_number = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
	if !is_number || !is_name(owner) || !is_name(repo) || !is_name(host) {
		return Err(refused());
	}
	Ok(PullRequest {
		forge,
		host: host.to_ascii_lowercase(),
		owner: owner.to_owned(),
		repo: repo.to_owned(),
		number: number.parse().map_err(|_| refused())?,
	})
}

/// Safe as one part of an address or an argument.
fn is_name(part: &str) -> bool {
	let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
	!part.is_empty() && !part.starts_with(['-', '.']) && part.bytes().all(is_plain)
}

fn is_commit(id: &str) -> bool {
	id.len() >= 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Host, owner and repository of a remote's address, in either of git's forms.
fn place_of(remote: &str) -> Option<(String, String, String)> {
	let (authority, path) = match remote.split_once("://") {
		Some((_, rest)) => rest.split_once('/')?,
		None => remote.split_once(':')?,
	};
	let host = authority.rsplit('@').next()?.split(':').next()?;
	let path = path.trim_end_matches('/');
	let mut parts = path.strip_suffix(".git").unwrap_or(path).rsplit('/');
	let (repo, owner) = (parts.next()?, parts.next()?);
	Some((host.to_ascii_lowercase(), owner.to_owned(), repo.to_owned()))
}

async fn check_is_the_projects(project: &Utf8Path, pull_request: &PullRequest) -> Result<(), LookUpError> {
	let mut git = tokio::process::Command::from(crate::git::command());
	git
		.arg("-C")
		.arg(project.as_std_path())
		.args(["remote", "get-url", "origin"]);
	let out = git
		.output()
		.await
		.map_err(|err| LookUpError::Unreachable(format!("git failed to launch: {err}")))?;
	// A git that failed has not said whose it is.
	if !out.status.success() {
		let said = String::from_utf8_lossy(&out.stderr).trim().to_owned();
		return Err(LookUpError::Unreachable(format!("git could not read `origin`: {said}")));
	}
	let remote = String::from_utf8_lossy(&out.stdout).trim().to_owned();
	let same = |one: &str, other: &str| one.eq_ignore_ascii_case(other);
	let is_own = place_of(&remote).is_some_and(|(host, owner, repo)| {
		host == pull_request.host && same(&owner, &pull_request.owner) && same(&repo, &pull_request.repo)
	});
	match is_own {
		true => Ok(()),
		false => Err(LookUpError::NotTheProjects(
			"the pull request is not of this project's own remote".to_owned(),
		)),
	}
}

async fn read_from_forgejo(pull_request: &PullRequest, forgejo_api: &str) -> Result<Value, String> {
	let PullRequest {
		owner, repo, number, ..
	} = pull_request;
	let path = format!("repos/{owner}/{repo}/pulls/{number}");
	let found = call(forgejo_api, &["GET", &path], None).await?;
	let found: Value = serde_json::from_str(&found).map_err(|_| "the forge gave no readable answer".to_owned())?;
	match found["state"].is_string() {
		true => Ok(found),
		false => Err("the forge gave no readable answer".to_owned()),
	}
}

async fn merge_on_forgejo(pull_request: &PullRequest, head: &str, forgejo_api: &str) -> Result<(), String> {
	let PullRequest {
		owner, repo, number, ..
	} = pull_request;
	let path = format!("repos/{owner}/{repo}/pulls/{number}");
	let found = read_from_forgejo(pull_request, forgejo_api).await?;
	if found["state"] != "open" {
		return Err("the pull request is not open".to_owned());
	}
	if found["head"]["sha"] != head {
		return Err("the branch has moved since the review".to_owned());
	}
	let body = json!({ "Do": "squash", "head_commit_id": head, "delete_branch_after_merge": true });
	let path = format!("{path}/merge");
	call(forgejo_api, &["POST", &path, "-"], Some(body.to_string())).await?;
	Ok(())
}

/// Runs the command with an argument list, never through a shell.
async fn call(program: &str, args: &[&str], input: Option<String>) -> Result<String, String> {
	let mut command = tokio::process::Command::new(program);
	command
		.args(args)
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.kill_on_drop(true);
	let mut child = command
		.spawn()
		.map_err(|err| format!("{program} could not be run: {err}"))?;
	if let Some(mut stdin) = child.stdin.take() {
		let input = input.unwrap_or_default();
		stdin
			.write_all(input.as_bytes())
			.await
			.map_err(|err| format!("{program} took no input: {err}"))?;
	}
	let out = tokio::time::timeout(TIMEOUT, child.wait_with_output())
		.await
		.map_err(|_| format!("{program} did not answer in time"))?
		.map_err(|err| err.to_string())?;
	let printed = String::from_utf8_lossy(&out.stdout).into_owned();
	if out.status.success() {
		return Ok(printed);
	}
	Err(refusal(&printed, &String::from_utf8_lossy(&out.stderr)))
}

/// What the forge said, in its own words where it has them.
fn refusal(printed: &str, errors: &str) -> String {
	let message = serde_json::from_str::<Value>(printed)
		.ok()
		.and_then(|body| body["message"].as_str().map(str::to_owned));
	let said = [message.unwrap_or_default(), errors.trim().to_owned()];
	let said: Vec<String> = said.into_iter().filter(|part| !part.is_empty()).collect();
	match said.is_empty() {
		true => "the forge refused".to_owned(),
		false => said.join("; ").chars().take(300).collect(),
	}
}

#[cfg(all(test, unix))]
mod tests {
	use std::os::unix::fs::PermissionsExt;

	use camino::Utf8PathBuf;

	use super::*;

	const HEAD: &str = "0123456789012345678901234567890123456789";
	const URL: &str = "https://forge.example/git/Team/thing/pulls/7";

	/// A project whose origin is `remote`, and a stand-in `forgejo-api` that
	/// notes its calls and reports the pull request's head as `head`.
	struct Fake {
		_dir: tempfile::TempDir,
		project: Utf8PathBuf,
		api: Utf8PathBuf,
		calls: Utf8PathBuf,
	}

	impl Fake {
		fn new(remote: &str, state: &str, head: &str, on_post: &str) -> Fake {
			let dir = tempfile::TempDir::new().unwrap();
			let root = Utf8Path::from_path(dir.path()).unwrap();
			let (project, api, calls) = (root.join("project"), root.join("forgejo-api"), root.join("calls"));
			std::fs::create_dir(&project).unwrap();
			for args in [vec!["init", "-q"], vec!["remote", "add", "origin", remote]] {
				let git = crate::git::command().arg("-C").arg(&project).args(args).status();
				assert!(git.unwrap().success());
			}
			let script = format!(
				"#!/bin/sh\necho \"$@\" >> {calls}\ncase $1 in\nGET) echo '{{\"state\":\"{state}\",\"head\":{{\"sha\":\"{head}\"}}}}';;\nPOST) cat >> {calls}; echo >> {calls}; {on_post};;\nesac\n"
			);
			std::fs::write(&api, script).unwrap();
			std::fs::set_permissions(&api, std::fs::Permissions::from_mode(0o755)).unwrap();
			Fake {
				_dir: dir,
				project,
				api,
				calls,
			}
		}

		fn open() -> Fake {
			Fake::new("ssh://git@forge.example:2222/team/thing.git", "open", HEAD, "exit 0")
		}

		async fn merge(&self, url: &str) -> Result<(), String> {
			merge(&self.project, url, HEAD, self.api.as_str()).await
		}

		fn calls(&self) -> String {
			std::fs::read_to_string(&self.calls).unwrap_or_default()
		}
	}

	#[tokio::test]
	async fn an_open_pull_request_at_the_reviewed_commit_is_squashed() {
		let fake = Fake::open();
		fake.merge(URL).await.unwrap();
		let calls = fake.calls();
		assert!(calls.starts_with("GET repos/Team/thing/pulls/7\nPOST repos/Team/thing/pulls/7/merge -\n"));
		let body: Value = serde_json::from_str(calls.lines().nth(2).unwrap()).unwrap();
		assert_eq!(
			body,
			json!({ "Do": "squash", "head_commit_id": HEAD, "delete_branch_after_merge": true })
		);
	}

	#[tokio::test]
	async fn a_moved_or_closed_pull_request_is_not_merged() {
		let remote = "git@forge.example:team/thing.git";
		let moved = "9".repeat(40);
		for (state, head, why) in [("open", moved.as_str(), "moved"), ("closed", HEAD, "not open")] {
			let fake = Fake::new(remote, state, head, "exit 0");
			let refused = fake.merge(URL).await.unwrap_err();
			assert!(refused.contains(why), "{refused}");
			assert!(!fake.calls().contains("POST"));
		}
	}

	#[tokio::test]
	async fn the_forges_refusal_is_passed_on() {
		let on_post = "echo '{\"message\":\"has conflicts\"}'; echo 'HTTP 409' >&2; exit 1";
		let fake = Fake::new("https://forge.example/git/team/thing.git", "open", HEAD, on_post);
		assert_eq!(fake.merge(URL).await.unwrap_err(), "has conflicts; HTTP 409");
		let fake = Fake::new("https://forge.example/team/thing", "open", HEAD, "exit 1");
		assert_eq!(fake.merge(URL).await.unwrap_err(), "the forge refused");
	}

	#[tokio::test]
	async fn an_address_that_is_not_the_projects_own_reaches_no_forge() {
		let fake = Fake::open();
		for url in [
			"https://evil.example/git/team/thing/pulls/7",
			"https://forge.example/git/other/thing/pulls/7",
			"https://forge.example/git/team/other/pulls/7",
		] {
			let refused = fake.merge(url).await.unwrap_err();
			assert!(refused.contains("own remote"), "{url}: {refused}");
		}
		for url in [
			"http://forge.example/team/thing/pulls/7",
			"https://forge.example/team/thing/pulls/7x",
			"https://forge.example/team/thing/pulls/",
			"https://forge.example/team/thing/issues/7",
			"https://forge.example/team/../pulls/7",
			"https://forge.example/-x/thing/pulls/7",
			"https://forge.example/team/thing;rm/pulls/7",
			"https://forge.example/thing/pulls/7",
			"https://forge.example/team/thing/pull/7",
			"https://github.com/x/team/thing/pull/7",
		] {
			let refused = fake.merge(url).await.unwrap_err();
			assert!(refused.contains("not a pull request address"), "{url}: {refused}");
		}
		assert!(merge(&fake.project, URL, "HEAD", fake.api.as_str()).await.is_err());
		assert_eq!(fake.calls(), "");
	}

	/// A forge command that prints `printed` whatever it is asked.
	fn says(fake: &Fake, printed: &str) {
		let script = format!("#!/bin/sh\ncat <<'END'\n{printed}\nEND\n");
		std::fs::write(&fake.api, script).unwrap();
	}

	fn state(is_open: bool, branch: &str, is_default_branch: bool) -> PullRequestState {
		PullRequestState {
			is_open,
			branch: branch.to_owned(),
			head: HEAD.to_owned(),
			is_default_branch,
		}
	}

	#[tokio::test]
	async fn forgejo_says_the_state_the_branch_and_the_commit() {
		let fake = Fake::open();
		let api = fake.api.as_str();
		let reply = |state: &str, named: &str| {
			format!(
				r#"{{"state":"{state}","head":{{"sha":"{HEAD}","ref":"{named}","label":"moon/x"}},"base":{{"repo":{{"default_branch":"main"}}}}}}"#
			)
		};
		for (printed, found) in [
			(reply("open", "moon/x"), state(true, "moon/x", false)),
			(reply("closed", "refs/pull/7/head"), state(false, "moon/x", false)),
			(reply("open", "main"), state(true, "main", true)),
		] {
			says(&fake, &printed);
			assert_eq!(look_up_with(&fake.project, URL, api, "gh").await, Ok(found));
		}
		says(&fake, "{}");
		let unread = look_up_with(&fake.project, URL, api, "gh").await;
		assert!(matches!(unread, Err(LookUpError::Unreachable(_))), "{unread:?}");
		let gone = look_up_with(&fake.project, URL, "/nonexistent/forgejo-api", "gh").await;
		assert!(matches!(gone, Err(LookUpError::Unreachable(_))), "{gone:?}");
		let theirs = "https://forge.example/other/thing/pulls/7";
		let refused = look_up_with(&fake.project, theirs, api, "gh").await;
		assert!(matches!(refused, Err(LookUpError::NotTheProjects(_))), "{refused:?}");
	}

	#[tokio::test]
	async fn a_git_that_fails_is_worth_asking_again() {
		let fake = Fake::open();
		// A repository git refuses to read.
		std::fs::write(fake.project.join(".git/config"), "[broken").unwrap();
		let found = look_up_with(&fake.project, URL, fake.api.as_str(), "gh").await;
		assert!(matches!(found, Err(LookUpError::Unreachable(_))), "{found:?}");
		assert_eq!(fake.calls(), "");
	}

	#[tokio::test]
	async fn github_says_the_state_the_branch_and_the_commit() {
		let fake = Fake::new("git@github.com:team/thing.git", "open", HEAD, "exit 0");
		let script = format!(
			"#!/bin/sh\ncase $1 in\npr) echo '{{\"state\":\"MERGED\",\"headRefName\":\"moon/x\",\"headRefOid\":\"{HEAD}\"}}';;\nrepo) echo '{{\"defaultBranchRef\":{{\"name\":\"main\"}}}}';;\nesac\n"
		);
		std::fs::write(&fake.api, script).unwrap();
		let url = "https://github.com/team/thing/pull/7";
		let found = look_up_with(&fake.project, url, "unused", fake.api.as_str()).await;
		assert_eq!(found, Ok(state(false, "moon/x", false)));
	}

	#[test]
	fn a_github_address_is_read_as_githubs() {
		let found = parse("https://github.com/team/thing/pull/7").unwrap();
		assert_eq!((found.forge, found.number), (Forge::GitHub, 7));
	}
}
