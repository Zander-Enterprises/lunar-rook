//! Tells the desktop that the PC isn't idle while a job runs that an agent
//! waits for ([ADR 0177](../../../specs/decisions/0177-workers-resume-after-jobs.md)).

use std::collections::HashMap;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use crate::jobs::{Job, JobStatus};

/// How long one job holds off sleep. A server started in the background never
/// ends, and must not keep the PC on for good.
const LONGEST: Duration = Duration::from_secs(4 * 60 * 60);

#[derive(Default)]
pub(crate) struct Awake {
	held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
	/// The hold of each running job.
	jobs: HashMap<(String, String), Hold>,
}

/// One `systemd-inhibit`. It holds while its input is open, so it also lets go
/// when Rook itself is gone.
struct Hold(Option<Child>);

impl Drop for Hold {
	fn drop(&mut self) {
		if let Some(child) = &mut self.0 {
			drop(child.stdin.take());
			let _ = child.wait();
		}
	}
}

impl Awake {
	/// Holds off idling while `job` runs, and lets go when it ended.
	pub(crate) fn follow(&self, session_id: &str, job: &Job) {
		let key = (session_id.to_owned(), job.id.clone());
		let mut held = self.held.lock().unwrap_or_else(|err| err.into_inner());
		if job.status == JobStatus::Running && job.wakes {
			held.jobs.entry(key).or_insert_with(|| Hold(hold(LONGEST)));
			return;
		}
		held.jobs.remove(&key);
	}

	#[cfg(test)]
	pub(crate) fn holds(&self) -> usize {
		self.held.lock().unwrap().jobs.len()
	}
}

/// Only against idling: a user who puts the PC to sleep still can.
#[cfg(target_os = "linux")]
fn hold(longest: Duration) -> Option<Child> {
	if cfg!(test) {
		return None;
	}
	Command::new("systemd-inhibit")
		.args([
			"--what=idle",
			"--who=Rook IDE",
			"--why=An agent waits for a background job",
		])
		.args(["timeout", &longest.as_secs().to_string(), "cat"])
		.stdin(Stdio::piped())
		.stdout(Stdio::null())
		.stderr(Stdio::null())
		.spawn()
		.inspect_err(|err| tracing::warn!(%err, "the PC may go to sleep under a background job"))
		.ok()
}

#[cfg(not(target_os = "linux"))]
fn hold(_longest: Duration) -> Option<Child> {
	None
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::jobs::tests::job;

	#[test]
	fn each_waited_for_job_holds_until_it_ends() {
		let awake = Awake::default();
		let (mut tests, build) = (job("tests"), job("build"));
		awake.follow("chat", &tests);
		awake.follow("chat", &tests);
		awake.follow("chat", &build);
		assert_eq!(awake.holds(), 2);
		tests.status = JobStatus::Failed;
		awake.follow("chat", &tests);
		assert_eq!(awake.holds(), 1);
	}

	#[test]
	fn a_job_nobody_waits_for_holds_nothing() {
		let awake = Awake::default();
		let mut server = job("server");
		server.wakes = false;
		awake.follow("chat", &server);
		assert_eq!(awake.holds(), 0);
	}
}
