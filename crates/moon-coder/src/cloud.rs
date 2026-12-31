//! Whose text may go to a model that isn't on a computer of the user's own:
//! that of the folders they added to the workspace, and after a yes on a card
//! that of chats without a project (ADR 0154, 0184).

use std::collections::BTreeSet;
use std::future::Future;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use camino::Utf8PathBuf;
use moon_core::WorkspaceRegistry;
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
	/// Set while the model is a cloud one: what it may not get is held back.
	cloud: Option<CloudWorkspaces>,
	shown: Shown,
}

/// The other projects a chat has read from. Its later requests repeat that, so
/// a cloud model gets them only while each is still allowed.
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
pub(crate) async fn sending<T>(from: Source, cloud: Option<CloudWorkspaces>, work: impl Future<Output = T>) -> T {
	sending_in_chat(from, cloud, Shown::default(), work).await
}

/// The same for a chat, which keeps what it was `shown` from turn to turn.
pub(crate) async fn sending_in_chat<T>(
	from: Source,
	cloud: Option<CloudWorkspaces>,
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

/// Whether a note said in `project` of `workspace` may go along: to a cloud
/// model, only one of this workspace, said in one of its folders or in a chat
/// without a project. The user typed it to be told to other chats.
pub(crate) fn may_show_note(workspace: &str, project: &str) -> bool {
	let is_here = SENDING
		.try_with(|sending| {
			sending
				.cloud
				.as_ref()
				.is_none_or(|cloud| cloud.current.id() == workspace)
		})
		.unwrap_or(true);
	is_here && (may_show(project) || is_home(project))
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

/// A workspace whose chats without a project the user said yes to.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Allowed {
	workspace: String,
	/// When its own folder was made, so that a new workspace with the name of
	/// a deleted one is asked about again. Some file systems don't know it.
	made: Option<u64>,
}

/// The list of them.
#[derive(Clone)]
pub struct CloudWorkspaces {
	allowed: KeptList,
	/// Where each workspace has its own folder.
	workspaces_dir: Utf8PathBuf,
	/// The workspace of this process.
	current: Arc<WorkspaceRegistry>,
}

impl CloudWorkspaces {
	pub fn new(file: PathBuf, workspaces_dir: Utf8PathBuf, current: Arc<WorkspaceRegistry>) -> Self {
		Self {
			allowed: KeptList::new(file),
			workspaces_dir,
			current,
		}
	}

	/// The name of every workspace allowed.
	pub fn list(&self) -> Vec<String> {
		self.read().into_iter().map(|allowed| allowed.workspace).collect()
	}

	/// Whether the user said yes for chats without a project in the workspace
	/// of this process.
	pub(crate) fn allows_workspace(&self) -> bool {
		self.read().iter().any(|allowed| self.is_current(allowed))
	}

	/// A folder is allowed while it is in the workspace: the user added it.
	/// The home folder, where a chat without a project works, takes a yes.
	pub(crate) fn allows(&self, project: &str) -> bool {
		self.current.is_bound(project) || (is_home(project) && self.allows_workspace())
	}

	/// Whether `project` is allowed, or would be after a yes.
	pub(crate) fn is_in_workspace(&self, project: &str) -> bool {
		self.current.is_bound(project) || is_home(project)
	}

	/// Keeps the user's yes for this workspace. Only for their own answer.
	pub(crate) fn allow(&self) -> Result<(), CoderError> {
		if self.allows_workspace() {
			return Ok(());
		}
		let workspace = self.current.id().to_owned();
		// Made now if it wasn't yet: its age is part of the yes.
		std::fs::create_dir_all(self.workspaces_dir.join(&workspace)).map_err(not_saved)?;
		let made = self.made(&workspace);
		self.change(|list| {
			list.retain(|allowed| allowed.workspace != workspace);
			list.push(Allowed { workspace, made });
		})
	}

	/// Takes the yes back.
	pub fn forget(&self, workspace: &str) -> Result<(), CoderError> {
		self.change(|list| list.retain(|allowed| allowed.workspace != workspace))
	}

	fn is_current(&self, allowed: &Allowed) -> bool {
		allowed.workspace == self.current.id()
	}

	/// Refuses a request to a cloud model unless its text may go there.
	pub(crate) fn check(&self) -> Result<(), CoderError> {
		let Ok(from) = SENDING.try_with(|sending| sending.from.clone()) else {
			return Err(CoderError::CloudNotAllowed);
		};
		match from {
			Source::Project(project) if !self.is_in_workspace(&project) => {
				return Err(CoderError::OtherProjectNotAllowed { project });
			}
			Source::Project(project) if !self.allows(&project) => return Err(CoderError::CloudNotAllowed),
			Source::Project(_) | Source::Elsewhere => {}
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

	/// The workspaces allowed that still exist. A list that can't be read
	/// allows nothing.
	fn read(&self) -> Vec<Allowed> {
		let mut list: Vec<Allowed> = self.allowed.read();
		list.retain(|allowed| self.exists(allowed));
		list
	}

	/// Whether it is still the workspace the user was asked about.
	fn exists(&self, allowed: &Allowed) -> bool {
		self.workspaces_dir.join(&allowed.workspace).is_dir() && self.made(&allowed.workspace) == allowed.made
	}

	fn made(&self, workspace: &str) -> Option<u64> {
		let folder = std::fs::metadata(self.workspaces_dir.join(workspace)).ok()?;
		let since = folder.created().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
		u64::try_from(since.as_nanos()).ok()
	}

	fn change(&self, how: impl FnOnce(&mut Vec<Allowed>)) -> Result<(), CoderError> {
		self.allowed.change(how).map_err(not_saved)
	}
}

/// The home folder: where a chat without a project works. Canonical, so it
/// compares equal to the path a chat reports.
pub(crate) fn home_folder() -> Result<Utf8PathBuf, CoderError> {
	let home = std::env::var("HOME")
		.or_else(|_| std::env::var("USERPROFILE"))
		.map_err(|_| CoderError::Internal("no folder bound and HOME is not set — can't anchor a scratch session".into()))?;
	let path = moon_gate::canonical(std::path::Path::new(&home))?;
	Utf8PathBuf::from_path_buf(path).map_err(|path| CoderError::Internal(format!("non-utf8 path: {}", path.display())))
}

fn is_home(project: &str) -> bool {
	home_folder().is_ok_and(|home| home == project)
}

fn not_saved(err: std::io::Error) -> CoderError {
	CoderError::Internal(format!("couldn't save which workspaces may use cloud models: {err}"))
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A workspace called `work` with one project in it.
	struct Scene {
		folder: tempfile::TempDir,
		registry: Arc<WorkspaceRegistry>,
		cloud: CloudWorkspaces,
		own: String,
	}

	impl Scene {
		async fn new() -> Self {
			let folder = tempfile::tempdir().unwrap();
			let registry = Arc::new(WorkspaceRegistry::new("work".into()));
			let cloud = window(&folder, registry.clone());
			let mut scene = Self {
				folder,
				registry,
				cloud,
				own: String::new(),
			};
			scene.own = scene.add("own").await;
			scene
		}

		/// Adds a folder to the workspace, as the user does.
		async fn add(&self, name: &str) -> String {
			let path = Utf8PathBuf::from_path_buf(self.folder.path().join(name)).unwrap();
			std::fs::create_dir_all(&path).unwrap();
			self.registry.add_folder(path).await.unwrap().folder.path.clone()
		}

		fn say_yes(&self) {
			self.cloud.allow().unwrap();
		}

		async fn check_from(&self, from: Source) -> bool {
			sending(from, Some(self.cloud.clone()), async { self.cloud.check().is_ok() }).await
		}
	}

	/// The list as a window of the app with that workspace has it.
	fn window(folder: &tempfile::TempDir, registry: Arc<WorkspaceRegistry>) -> CloudWorkspaces {
		let data = Utf8PathBuf::from_path_buf(folder.path().join("data")).unwrap();
		CloudWorkspaces::new(
			data.join("cloud-projects.json").into(),
			data.join("workspaces"),
			registry,
		)
	}

	#[tokio::test]
	async fn every_folder_of_the_workspace_is_allowed_without_a_yes() {
		let scene = Scene::new().await;
		let project = |path: &str| Source::Project(path.to_owned());
		let added_later = scene.add("later").await;
		for path in [&scene.own, &added_later] {
			assert!(scene.check_from(project(path)).await, "{path}");
		}
		let outside = scene.folder.path().join("outside");
		assert!(!scene.check_from(project(outside.to_str().unwrap())).await);
		assert!(scene.cloud.list().is_empty());
	}

	#[tokio::test]
	async fn a_folder_taken_out_is_refused_until_it_is_added_again() {
		let scene = Scene::new().await;
		let leaving = scene.add("leaving").await;
		let project = Source::Project(leaving.clone());
		assert!(scene.check_from(project.clone()).await);
		scene.registry.remove_folder(&leaving).await.unwrap();
		assert!(!scene.check_from(project.clone()).await, "taken out");
		assert!(!scene.cloud.allows(&leaving));
		scene.registry.add_folder(leaving.clone().into()).await.unwrap();
		assert!(scene.check_from(project).await, "added again");
	}

	#[tokio::test]
	async fn a_chat_without_a_project_takes_a_yes_until_it_is_taken_back() {
		let scene = Scene::new().await;
		let home = home_folder().unwrap();
		assert!(!scene.check_from(Source::Project(home.to_string())).await);
		scene.say_yes();
		scene.say_yes();
		assert_eq!(scene.cloud.list(), ["work"]);
		assert!(scene.check_from(Source::Project(home.to_string())).await);
		scene.cloud.forget("work").unwrap();
		assert!(!scene.check_from(Source::Project(home.to_string())).await);
	}

	#[tokio::test]
	async fn a_request_that_names_no_source_is_refused() {
		let scene = Scene::new().await;
		assert!(matches!(scene.cloud.check(), Err(CoderError::CloudNotAllowed)));
		assert!(scene.check_from(Source::Elsewhere).await);
	}

	#[tokio::test]
	async fn a_workspaces_yes_never_covers_another_workspaces_text() {
		let scene = Scene::new().await;
		scene.say_yes();
		let home = home_folder().unwrap();
		let same = window(&scene.folder, scene.registry.clone());
		assert!(same.allows(home.as_str()), "another window of it");

		let registry = Arc::new(WorkspaceRegistry::new("play".into()));
		let other = window(&scene.folder, registry.clone());
		assert!(!other.allows(&scene.own), "not in that workspace");
		assert!(!other.allows(home.as_str()), "its home goes by its own yes");
		registry.add_folder(scene.own.clone().into()).await.unwrap();
		assert!(other.allows(&scene.own), "added there too");
		other.allow().unwrap();
		assert!(other.allows(home.as_str()));
		assert!(!scene.cloud.allows("/elsewhere"));
	}

	#[tokio::test]
	async fn a_broken_or_older_list_allows_nothing() {
		let scene = Scene::new().await;
		let home = home_folder().unwrap();
		scene.say_yes();
		let file = scene.folder.path().join("data/cloud-projects.json");
		let older = serde_json::json!([{ "path": home.as_str(), "made": null }]).to_string();
		for text in ["[{", &older] {
			std::fs::write(&file, text).unwrap();
			assert!(!scene.cloud.allows(home.as_str()), "{text}");
		}
		scene.say_yes();
		assert!(scene.cloud.allows(home.as_str()));
	}

	#[tokio::test]
	async fn a_new_workspace_with_a_deleted_ones_name_is_asked_about_again() {
		let scene = Scene::new().await;
		let home = home_folder().unwrap();
		scene.say_yes();
		let folder = scene.folder.path().join("data/workspaces/work");
		if std::fs::metadata(&folder).unwrap().created().is_err() {
			return eprintln!("skipped: this file system doesn't know when a folder was made");
		}
		std::fs::remove_dir(&folder).unwrap();
		assert!(!scene.cloud.allows(home.as_str()), "deleted");
		std::thread::sleep(std::time::Duration::from_millis(20));
		std::fs::create_dir(&folder).unwrap();
		assert!(!scene.cloud.allows(home.as_str()), "made again");
		assert!(scene.cloud.list().is_empty());
	}

	#[tokio::test]
	async fn a_cloud_model_is_shown_only_what_is_in_the_workspace() {
		let scene = Scene::new().await;
		let other = scene.add("other").await;
		let home = home_folder().unwrap();
		let shown = || [scene.own.as_str(), &other, home.as_str(), "/elsewhere"].map(may_show);
		let from = Source::Project(scene.own.clone());
		let to_cloud = || sending(from.clone(), Some(scene.cloud.clone()), async { shown() });
		assert_eq!(to_cloud().await, [true, true, false, false]);
		scene.say_yes();
		assert_eq!(to_cloud().await, [true, true, true, false]);
		assert_eq!(sending(from.clone(), None, async { shown() }).await, [true; 4]);
	}

	#[tokio::test]
	async fn what_a_local_model_was_shown_outside_the_workspace_is_never_sent_to_a_cloud_one() {
		let scene = Scene::new().await;
		let shown = Shown::default();
		let from = Source::Project(scene.own.clone());
		sending_in_chat(from.clone(), None, shown.clone(), async {
			ask_to_show(&scene.own).unwrap();
			ask_to_show("/elsewhere").unwrap();
			// The model changed in the middle of the turn.
			assert!(matches!(scene.cloud.check(), Err(CoderError::ModelBecameCloud)));
		})
		.await;
		assert_eq!(shown.list(), ["/elsewhere"]);
		let next_turn = || {
			sending_in_chat(from.clone(), Some(scene.cloud.clone()), shown.clone(), async {
				scene.cloud.check()
			})
		};
		assert!(matches!(
			next_turn().await,
			Err(CoderError::OtherProjectNotAllowed { .. })
		));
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
