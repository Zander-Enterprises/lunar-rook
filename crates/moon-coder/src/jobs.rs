//! The background jobs of one chat: what runs, how each one ended, and
//! whether the agent was told ([ADR 0177](../../../specs/decisions/0177-workers-resume-after-jobs.md)).

use std::collections::HashSet;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// How a job stands. All but `Running` are final.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
	Running,
	Done,
	Failed,
	TimedOut,
	/// Stopped on purpose, by the user or the agent. Never wakes the chat.
	Cancelled,
	/// Nobody saw how it ended: the program that ran it is gone.
	Lost,
}

impl JobStatus {
	pub fn is_final(self) -> bool {
		self != JobStatus::Running
	}

	/// The status of a command that ended by itself. 124 is what `timeout`
	/// answers when the time was up.
	pub fn of_exit(command: &str, exit_code: Option<i32>) -> JobStatus {
		match exit_code {
			Some(0) => JobStatus::Done,
			Some(124) if command.split_whitespace().any(|word| word == "timeout") => JobStatus::TimedOut,
			_ => JobStatus::Failed,
		}
	}

	fn name(self) -> &'static str {
		match self {
			JobStatus::Running => "running",
			JobStatus::Done => "done",
			JobStatus::Failed => "error",
			JobStatus::TimedOut => "timed_out",
			JobStatus::Cancelled => "cancelled",
			JobStatus::Lost => "lost",
		}
	}
}

/// Which program holds the job's process, and so sees it end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobRunner {
	Rook,
	Claude,
}

/// One background job. The chat's file gets the whole of it at each change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
	pub id: String,
	/// The tool call that started it.
	pub tool_call_id: String,
	pub command: String,
	pub runner: JobRunner,
	pub status: JobStatus,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub exit_code: Option<i32>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub output_file: Option<String>,
	/// The chat goes on by itself when this ends.
	pub wakes: bool,
	/// The agent was told how it ended.
	#[serde(default)]
	pub reported: bool,
	/// The Rook that started it, as [`this_rook`] names it.
	#[serde(default)]
	pub owner: String,
	#[serde(default)]
	pub started_at_ms: i64,
}

impl Job {
	/// How far along it is. A job only ever moves forward.
	fn progress(&self) -> u8 {
		u8::from(self.status.is_final()) + u8::from(self.reported)
	}

	/// Whether the agent still has to hear how it ended.
	pub fn is_owed(&self) -> bool {
		self.wakes && !self.reported && self.status.is_final() && self.status != JobStatus::Cancelled
	}
}

/// The jobs of a mounted chat.
#[derive(Debug, Default)]
pub struct JobLedger {
	jobs: Mutex<Vec<Job>>,
	/// Those with a message about their end on its way.
	telling: Mutex<HashSet<String>>,
}

impl JobLedger {
	fn with<T>(&self, act: impl FnOnce(&mut Vec<Job>) -> T) -> T {
		act(&mut self.jobs.lock().unwrap_or_else(|err| err.into_inner()))
	}

	/// Takes in a job read from the chat's file or just started. False when it
	/// was known and `job` is no news.
	pub fn add(&self, job: Job) -> bool {
		self.with(|jobs| fold_into(jobs, job))
	}

	/// Ends a running job. `None` for one that is unknown or ended before, so
	/// that a second report of the same end does nothing.
	pub fn settle(&self, id: &str, status: JobStatus, exit_code: Option<i32>) -> Option<Job> {
		self.with(|jobs| {
			let job = jobs.iter_mut().find(|job| job.id == id && !job.status.is_final())?;
			job.status = status;
			job.exit_code = exit_code;
			Some(job.clone())
		})
	}

	/// Notes where a job writes its output.
	pub fn set_output(&self, id: &str, path: &str) -> Option<Job> {
		self.with(|jobs| {
			let job = jobs.iter_mut().find(|job| job.id == id && job.output_file.is_none())?;
			job.output_file = Some(path.to_owned());
			Some(job.clone())
		})
	}

	/// Notes that the agent is about to be told of a job. False when that is
	/// under way: its message may wait behind a running turn.
	pub fn begin_telling(&self, id: &str) -> bool {
		let mut telling = self.telling.lock().unwrap_or_else(|err| err.into_inner());
		telling.insert(id.to_owned())
	}

	pub fn failed_telling(&self, id: &str) {
		let mut telling = self.telling.lock().unwrap_or_else(|err| err.into_inner());
		telling.remove(id);
	}

	/// Notes that the agent was told of `ids`. Gives those it had not been.
	pub fn report(&self, ids: &[String]) -> Vec<Job> {
		self.with(|jobs| {
			let untold = jobs
				.iter_mut()
				.filter(|job| job.status.is_final() && !job.reported && ids.contains(&job.id));
			untold
				.map(|job| {
					job.reported = true;
					job.clone()
				})
				.collect()
		})
	}

	pub fn get(&self, id: &str) -> Option<Job> {
		self.with(|jobs| jobs.iter().find(|job| job.id == id).cloned())
	}

	pub fn matching(&self, wanted: impl Fn(&Job) -> bool) -> Vec<Job> {
		self.with(|jobs| jobs.iter().filter(|job| wanted(job)).cloned().collect())
	}

	pub fn running(&self, runner: JobRunner) -> Vec<Job> {
		self.matching(|job| job.status == JobStatus::Running && job.runner == runner)
	}

	/// The running jobs that wake the chat: what an idle agent waits for.
	pub fn waited_for(&self) -> Vec<Job> {
		self.matching(|job| job.status == JobStatus::Running && job.wakes)
	}
}

/// Merges `job` into `jobs`. Records may be written out of order, so the one
/// that is further along counts.
pub fn fold_into(jobs: &mut Vec<Job>, job: Job) -> bool {
	let Some(known) = jobs.iter_mut().find(|known| known.id == job.id) else {
		jobs.push(job);
		return true;
	};
	let adds_output = known.output_file.is_none() && job.output_file.is_some();
	if job.progress() > known.progress() || (job.progress() == known.progress() && adds_output) {
		*known = job;
		return true;
	}
	false
}

/// What a chat is told of a job that ended. `tail` is the end of its output.
pub fn result_message(job: &Job, tail: &str) -> String {
	let exit_code = job
		.exit_code
		.map_or_else(|| "unknown".to_owned(), |code| code.to_string());
	let mut lines = vec![format!("$ {}", job.command)];
	if job.status == JobStatus::Lost {
		lines.push(
			"Rook lost track of this job, so it is not known whether it finished. Look at its output and at what it left behind before you go on. Do not take it for a success, and do not simply run it again."
				.to_owned(),
		);
		lines.extend(job.output_file.iter().map(|path| format!("Output file: {path}")));
	}
	if !tail.trim().is_empty() {
		lines.push(tail.trim_end().to_owned());
	}
	format!(
		"<background_result kind=\"process\" id=\"{}\" status=\"{}\" exit_code=\"{exit_code}\">\n{}\n</background_result>",
		job.id,
		job.status.name(),
		lines.join("\n")
	)
}

/// Names this running Rook so that no later process can be taken for it: a
/// process id comes back after a restart.
pub fn this_rook() -> String {
	owner_name(std::process::id()).unwrap_or_default()
}

/// Whether the Rook that `owner` names still runs. No where that can't be told.
pub fn is_alive(owner: &str) -> bool {
	let pid = owner.split(':').next().and_then(|pid| pid.parse().ok());
	pid.and_then(owner_name).is_some_and(|name| name == owner)
}

/// The process id, when it started, and the boot that is counted from.
#[cfg(target_os = "linux")]
pub(crate) fn owner_name(pid: u32) -> Option<String> {
	let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
	let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
	// The name before it may hold spaces and brackets.
	let (_, fields) = stat.rsplit_once(") ")?;
	let started = fields.split(' ').nth(19)?;
	Some(format!("{pid}:{started}:{}", boot.trim()))
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn owner_name(_pid: u32) -> Option<String> {
	None
}

#[cfg(test)]
pub(crate) mod tests {
	use super::*;

	pub(crate) fn job(id: &str) -> Job {
		Job {
			id: id.into(),
			tool_call_id: format!("call-{id}"),
			command: "cargo test".into(),
			runner: JobRunner::Claude,
			status: JobStatus::Running,
			exit_code: None,
			output_file: None,
			wakes: true,
			reported: false,
			owner: this_rook(),
			started_at_ms: 1,
		}
	}

	#[test]
	fn a_job_ends_once() {
		let ledger = JobLedger::default();
		assert!(ledger.add(job("a")));
		assert!(!ledger.add(job("a")), "the same start again is no news");
		let ended = ledger.settle("a", JobStatus::Failed, Some(3)).unwrap();
		assert_eq!((ended.status, ended.exit_code), (JobStatus::Failed, Some(3)));
		assert!(ledger.settle("a", JobStatus::Done, Some(0)).is_none());
		assert_eq!(ledger.get("a").unwrap().status, JobStatus::Failed);
		assert!(ledger.settle("unknown", JobStatus::Done, None).is_none());
	}

	#[test]
	fn an_end_is_reported_once() {
		let ledger = JobLedger::default();
		ledger.add(job("a"));
		let ids = ["a".to_owned()];
		assert!(ledger.report(&ids).is_empty(), "it still runs");
		ledger.settle("a", JobStatus::Done, Some(0));
		assert!(ledger.get("a").unwrap().is_owed());
		assert_eq!(ledger.report(&ids).len(), 1);
		assert!(ledger.report(&ids).is_empty());
		assert!(!ledger.get("a").unwrap().is_owed());
	}

	#[test]
	fn jobs_that_run_side_by_side_end_on_their_own() {
		let ledger = JobLedger::default();
		for id in ["a", "b", "c"] {
			ledger.add(job(id));
		}
		ledger.settle("b", JobStatus::Done, Some(0));
		let running: Vec<String> = ledger.waited_for().into_iter().map(|job| job.id).collect();
		assert_eq!(running, ["a", "c"]);
	}

	#[test]
	fn a_cancelled_job_and_one_that_wakes_nobody_are_not_owed() {
		let mut quiet = job("quiet");
		quiet.wakes = false;
		quiet.status = JobStatus::Done;
		assert!(!quiet.is_owed());
		let mut cancelled = job("cancelled");
		cancelled.status = JobStatus::Cancelled;
		assert!(!cancelled.is_owed());
	}

	#[test]
	fn records_out_of_order_give_the_same_end() {
		let mut done = job("a");
		done.status = JobStatus::Done;
		let mut told = done.clone();
		told.reported = true;
		for order in [[&told, &done], [&done, &told]] {
			let mut jobs = vec![];
			for record in order {
				fold_into(&mut jobs, record.clone());
			}
			fold_into(&mut jobs, job("a"));
			assert_eq!(jobs, [told.clone()]);
		}
	}

	#[test]
	fn an_exit_code_says_how_it_ended() {
		assert_eq!(JobStatus::of_exit("make", Some(0)), JobStatus::Done);
		assert_eq!(JobStatus::of_exit("make", Some(2)), JobStatus::Failed);
		assert_eq!(JobStatus::of_exit("make", None), JobStatus::Failed);
		assert_eq!(JobStatus::of_exit("timeout 2h make", Some(124)), JobStatus::TimedOut);
		assert_eq!(JobStatus::of_exit("make", Some(124)), JobStatus::Failed);
	}

	#[test]
	fn a_lost_job_is_never_told_as_a_success() {
		let mut lost = job("a");
		lost.status = JobStatus::Lost;
		lost.output_file = Some("/tmp/a.log".into());
		let text = result_message(&lost, "");
		assert!(text.contains("status=\"lost\" exit_code=\"unknown\""), "{text}");
		assert!(text.contains("do not simply run it again") && text.contains("/tmp/a.log"));
	}

	#[cfg(target_os = "linux")]
	#[test]
	fn only_the_very_same_process_counts_as_alive() {
		let me = this_rook();
		assert!(is_alive(&me));
		let (pid, rest) = me.split_once(':').unwrap();
		let (_, boot) = rest.split_once(':').unwrap();
		assert!(
			!is_alive(&format!("{pid}:1:{boot}")),
			"the same id, started at another time"
		);
		assert!(!is_alive(&format!("{me}x")), "another boot");
		assert!(!is_alive(""));
	}
}
