//! Which projects' text may go to a model that isn't on a computer of the
//! user's own. Only their yes on a card allows one (ADR 0154).

use std::future::Future;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use moon_protocol::workspace::FolderOrigin;
use serde::{Deserialize, Serialize};

use crate::error::CoderError;

/// Where the text of a request comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
	/// A project's folder, or the home folder for a chat without a project.
	Project(String),
	/// No project: what the user just typed, or a list from a website.
	Elsewhere,
}

#[derive(Clone)]
struct Sending {
	from: Source,
	/// Set while the model is a cloud one: other projects are held back too.
	cloud: Option<CloudProjects>,
}

tokio::task_local! {
	static SENDING: Sending;
}

/// Runs `work`, whose requests to a model hold text from `from`. A request made
/// outside of this never reaches a cloud model.
pub(crate) async fn sending<T>(from: Source, cloud: Option<CloudProjects>, work: impl Future<Output = T>) -> T {
	SENDING.scope(Sending { from, cloud }, work).await
}

/// Whether the running work may show `project` to its model: always to one on
/// the user's own computers.
pub(crate) fn may_show(project: &str) -> bool {
	SENDING
		.try_with(|sending| match &sending.cloud {
			Some(cloud) => sending.from == Source::Project(project.to_owned()) || cloud.allows(project),
			None => true,
		})
		.unwrap_or(true)
}

/// The project a folder belongs to: a worktree is its project's.
pub(crate) fn project_of(folder: &moon_protocol::workspace::WorkspaceFolder) -> &str {
	match &folder.origin {
		FolderOrigin::Worktree { parent_path, .. } => parent_path,
		_ => &folder.path,
	}
}

/// Whether a model at this address runs on a computer of the user's own: this
/// one, one at home, or one in their Tailscale network. What can't be read is
/// not.
pub(crate) fn is_own_computer(address: &str) -> bool {
	let Ok(url) = reqwest::Url::parse(address) else {
		return false;
	};
	let Some(host) = url.host_str() else {
		return false;
	};
	match host.trim_matches(['[', ']']).parse() {
		Ok(IpAddr::V4(ip)) => {
			let is_tailscale = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
			ip.is_loopback() || ip.is_private() || is_tailscale
		}
		Ok(IpAddr::V6(ip)) => ip.is_loopback() || ip.segments()[0] & 0xfe00 == 0xfc00,
		Err(_) => {
			host == "localhost"
				|| [".localhost", ".local", ".ts.net"]
					.iter()
					.any(|end| host.ends_with(end))
		}
	}
}

/// A project the user said yes to.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Allowed {
	path: String,
	/// When its folder was made, so that another folder put at the same path is
	/// asked about again. Some file systems don't know it.
	made: Option<u64>,
}

/// The list of them. Every window of the app reads the same file.
#[derive(Clone)]
pub struct CloudProjects {
	file: PathBuf,
	/// One change at a time.
	changing: Arc<Mutex<()>>,
}

impl CloudProjects {
	pub fn new(file: PathBuf) -> Self {
		Self {
			file,
			changing: Arc::default(),
		}
	}

	/// Every project allowed, by its path.
	pub fn list(&self) -> Vec<String> {
		self.read().into_iter().map(|allowed| allowed.path).collect()
	}

	pub fn allows(&self, project: &str) -> bool {
		let made = made(project);
		let is_it = |allowed: Allowed| allowed.path == project && allowed.made == made;
		self.read().into_iter().any(is_it)
	}

	/// Keeps the user's yes. Only for their own answer.
	pub(crate) fn allow(&self, project: &str) -> Result<(), CoderError> {
		self.change(|list| {
			list.retain(|allowed| allowed.path != project);
			list.push(Allowed {
				path: project.to_owned(),
				made: made(project),
			});
		})
	}

	/// Takes the yes back.
	pub fn forget(&self, project: &str) -> Result<(), CoderError> {
		self.change(|list| list.retain(|allowed| allowed.path != project))
	}

	/// Refuses a request to a cloud model unless its text may go there.
	pub(crate) fn check(&self) -> Result<(), CoderError> {
		let is_allowed = SENDING.try_with(|sending| match &sending.from {
			Source::Project(project) => self.allows(project),
			Source::Elsewhere => true,
		});
		match is_allowed {
			Ok(true) => Ok(()),
			_ => Err(CoderError::CloudNotAllowed),
		}
	}

	/// A list that can't be read allows nothing.
	fn read(&self) -> Vec<Allowed> {
		let text = std::fs::read(&self.file).unwrap_or_default();
		serde_json::from_slice(&text).unwrap_or_default()
	}

	fn change(&self, how: impl FnOnce(&mut Vec<Allowed>)) -> Result<(), CoderError> {
		let _one_at_a_time = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
		let mut list = self.read();
		how(&mut list);
		self
			.write(&list)
			.map_err(|err| CoderError::Internal(format!("couldn't save which projects may use cloud models: {err}")))
	}

	/// Replaces the file whole, so that no one reads half of it.
	fn write(&self, list: &[Allowed]) -> std::io::Result<()> {
		let folder = self.file.parent().unwrap_or(Path::new("."));
		std::fs::create_dir_all(folder)?;
		let next = self.file.with_extension(format!("{}.tmp", std::process::id()));
		std::fs::write(&next, serde_json::to_vec_pretty(list)?)?;
		std::fs::rename(&next, &self.file)
	}
}

fn made(project: &str) -> Option<u64> {
	let made = std::fs::metadata(project).ok()?.created().ok()?;
	let since = made.duration_since(std::time::UNIX_EPOCH).ok()?;
	u64::try_from(since.as_nanos()).ok()
}

#[cfg(test)]
mod tests {
	use super::*;

	struct Scene {
		folder: tempfile::TempDir,
		cloud: CloudProjects,
	}

	impl Scene {
		fn new() -> Self {
			let folder = tempfile::tempdir().unwrap();
			let cloud = CloudProjects::new(folder.path().join("data/cloud-projects.json"));
			Self { folder, cloud }
		}

		fn project(&self, name: &str) -> String {
			let path = self.folder.path().join(name);
			std::fs::create_dir_all(&path).unwrap();
			path.to_str().unwrap().to_owned()
		}

		async fn check_from(&self, from: Source) -> bool {
			sending(from, None, async { self.cloud.check().is_ok() }).await
		}
	}

	#[tokio::test]
	async fn only_the_project_allowed_may_be_sent_until_the_yes_is_taken_back() {
		let scene = Scene::new();
		let (one, other) = (scene.project("one"), scene.project("other"));
		assert!(!scene.check_from(Source::Project(one.clone())).await);
		scene.cloud.allow(&one).unwrap();
		scene.cloud.allow(&one).unwrap();
		assert_eq!(scene.cloud.list(), std::slice::from_ref(&one));
		assert!(scene.check_from(Source::Project(one.clone())).await);
		assert!(!scene.check_from(Source::Project(other)).await);
		assert!(!scene.check_from(Source::Project(format!("{one}/below"))).await);
		scene.cloud.forget(&one).unwrap();
		assert!(!scene.check_from(Source::Project(one)).await);
	}

	#[tokio::test]
	async fn a_request_that_names_no_source_is_refused() {
		let scene = Scene::new();
		assert!(matches!(scene.cloud.check(), Err(CoderError::CloudNotAllowed)));
		assert!(scene.check_from(Source::Elsewhere).await);
	}

	#[test]
	fn another_window_sees_the_yes_and_a_broken_list_allows_nothing() {
		let scene = Scene::new();
		let project = scene.project("one");
		scene.cloud.allow(&project).unwrap();
		let other_window = CloudProjects::new(scene.cloud.file.clone());
		assert!(other_window.allows(&project));
		std::fs::write(&scene.cloud.file, "[{").unwrap();
		assert!(!other_window.allows(&project));
	}

	#[test]
	fn another_folder_at_the_same_path_is_asked_about_again() {
		let scene = Scene::new();
		let project = scene.project("one");
		if made(&project).is_none() {
			return eprintln!("skipped: this file system doesn't know when a folder was made");
		}
		scene.cloud.allow(&project).unwrap();
		std::fs::remove_dir(&project).unwrap();
		assert!(!scene.cloud.allows(&project), "gone");
		std::thread::sleep(std::time::Duration::from_millis(20));
		scene.project("one");
		assert!(!scene.cloud.allows(&project), "made again");
	}

	#[tokio::test]
	async fn a_cloud_model_is_shown_only_its_own_project_and_allowed_ones() {
		let scene = Scene::new();
		let (own, allowed, other) = (scene.project("own"), scene.project("allowed"), scene.project("other"));
		scene.cloud.allow(&allowed).unwrap();
		let shown = || [&own, &allowed, &other].map(|project| may_show(project));
		let from = Source::Project(own.clone());
		let to_cloud = sending(from.clone(), Some(scene.cloud.clone()), async { shown() }).await;
		assert_eq!(to_cloud, [true, true, false]);
		assert_eq!(sending(from, None, async { shown() }).await, [true, true, true]);
	}

	#[test]
	fn only_the_users_own_computers_are_no_cloud() {
		for address in [
			"http://localhost:11434/v1",
			"http://127.0.0.1:8080",
			"http://[::1]:8080/v1",
			"http://192.168.1.20:11434",
			"http://10.0.0.5/v1",
			"http://172.16.4.2/v1",
			"http://100.64.0.1:11434",
			"http://100.127.255.1",
			"http://[fd7a:115c:a1e0::1]:11434",
			"http://mini.example.ts.net:11434/v1",
			"http://mini.local/v1",
		] {
			assert!(is_own_computer(address), "{address}");
		}
		for address in [
			"https://openrouter.ai/api/v1",
			"https://api.anthropic.com",
			// The name before an `@` is a user's, not the computer's.
			"http://localhost:x@example.com/v1",
			"http://localhost.example.com",
			"http://notlocalhost",
			"http://ts.net.example.com",
			"http://100.63.0.1",
			"http://100.128.0.1",
			"http://172.32.0.1",
			"http://0.0.0.0:8080",
			"http://[2001:db8::1]",
			"localhost:8080/v1",
			"",
		] {
			assert!(!is_own_computer(address), "{address}");
		}
	}
}
