//! Which projects' text may go to a model that isn't on a computer of the
//! user's own. Only their yes on a card allows one (ADR 0154).

use std::collections::BTreeSet;
use std::future::Future;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use moon_protocol::workspace::FolderOrigin;
use serde::{Deserialize, Serialize};

use crate::error::CoderError;
use crate::kept_list::KeptList;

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
	shown: Shown,
}

/// The other projects a chat has read from. Its later requests repeat that, so
/// a cloud model needs a yes for each of them as well.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shown(Arc<Mutex<BTreeSet<String>>>);

impl Shown {
	pub(crate) fn list(&self) -> Vec<String> {
		self
			.0
			.lock()
			.unwrap_or_else(PoisonError::into_inner)
			.iter()
			.cloned()
			.collect()
	}

	pub(crate) fn add(&self, project: &str) {
		self
			.0
			.lock()
			.unwrap_or_else(PoisonError::into_inner)
			.insert(project.to_owned());
	}
}

tokio::task_local! {
	static SENDING: Sending;
}

/// Runs `work`, whose requests to a model hold text from `from`. A request made
/// outside of this never reaches a cloud model.
pub(crate) async fn sending<T>(from: Source, cloud: Option<CloudProjects>, work: impl Future<Output = T>) -> T {
	sending_in_chat(from, cloud, Shown::default(), work).await
}

/// The same for a chat, which keeps what it was `shown` from turn to turn.
pub(crate) async fn sending_in_chat<T>(
	from: Source,
	cloud: Option<CloudProjects>,
	shown: Shown,
	work: impl Future<Output = T>,
) -> T {
	SENDING.scope(Sending { from, cloud, shown }, work).await
}

/// Lets the running work read from `project`, and remembers that. Refuses one
/// that its cloud model may not get.
pub(crate) fn ask_to_show(project: &str) -> Result<(), CoderError> {
	if !may_show(project) {
		return Err(CoderError::OtherProjectNotAllowed {
			project: project.to_owned(),
		});
	}
	let _ = SENDING.try_with(|sending| {
		if sending.from != Source::Project(project.to_owned()) {
			sending.shown.add(project);
		}
	});
	Ok(())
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

/// The list of them.
#[derive(Clone)]
pub struct CloudProjects {
	allowed: KeptList,
}

impl CloudProjects {
	pub fn new(file: PathBuf) -> Self {
		Self {
			allowed: KeptList::new(file),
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
		if !matches!(is_allowed, Ok(true)) {
			return Err(CoderError::CloudNotAllowed);
		}
		// What a turn holds was put together for the model it began with.
		let began_local = SENDING.try_with(|sending| sending.cloud.is_none() && sending.from != Source::Elsewhere);
		if matches!(began_local, Ok(true)) {
			return Err(CoderError::ModelBecameCloud);
		}
		let shown = SENDING.try_with(|sending| sending.shown.list()).unwrap_or_default();
		match shown.into_iter().find(|project| !self.allows(project)) {
			Some(project) => Err(CoderError::OtherProjectNotAllowed { project }),
			None => Ok(()),
		}
	}

	/// A list that can't be read allows nothing.
	fn read(&self) -> Vec<Allowed> {
		self.allowed.read()
	}

	fn change(&self, how: impl FnOnce(&mut Vec<Allowed>)) -> Result<(), CoderError> {
		self
			.allowed
			.change(how)
			.map_err(|err| CoderError::Internal(format!("couldn't save which projects may use cloud models: {err}")))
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
			sending(from, Some(self.cloud.clone()), async { self.cloud.check().is_ok() }).await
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
		let file = scene.folder.path().join("data/cloud-projects.json");
		let other_window = CloudProjects::new(file.clone());
		assert!(other_window.allows(&project));
		std::fs::write(&file, "[{").unwrap();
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

	#[tokio::test]
	async fn what_a_local_model_was_shown_needs_a_yes_before_a_cloud_one_gets_it() {
		let scene = Scene::new();
		let (own, other) = (scene.project("own"), scene.project("other"));
		scene.cloud.allow(&own).unwrap();
		let shown = Shown::default();
		let from = Source::Project(own.clone());
		sending_in_chat(from.clone(), None, shown.clone(), async {
			ask_to_show(&own).unwrap();
			ask_to_show(&other).unwrap();
			// The model changed in the middle of the turn.
			assert!(matches!(scene.cloud.check(), Err(CoderError::ModelBecameCloud)));
		})
		.await;
		assert_eq!(shown.list(), std::slice::from_ref(&other));
		let next_turn = || {
			sending_in_chat(from.clone(), Some(scene.cloud.clone()), shown.clone(), async {
				scene.cloud.check()
			})
		};
		assert!(matches!(
			next_turn().await,
			Err(CoderError::OtherProjectNotAllowed { .. })
		));
		scene.cloud.allow(&other).unwrap();
		assert!(next_turn().await.is_ok());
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
