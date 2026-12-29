//! The lock has one owner at a time, also in a container.

use std::sync::atomic::{AtomicUsize, Ordering};

use camino::Utf8Path;

use super::super::ShellTarget;
use super::*;

#[test]
fn the_next_lock_is_left_alone() {
	let folder = tempfile::tempdir().unwrap();
	let root = Utf8Path::from_path(folder.path()).unwrap();
	let made = Command::new("git").current_dir(root).args(["init", "-q"]).output();
	assert!(made.unwrap().status.success());
	let repository = Repository::of(root, &ShellTarget::Host).unwrap();
	let mut shared = SharedIndex::lock(&repository).unwrap();
	let lock = shared.lock.clone();
	shared.hand_over().unwrap();
	std::fs::write(&lock, "theirs").unwrap();
	drop(shared);
	assert_eq!(std::fs::read_to_string(&lock).unwrap(), "theirs");
}

/// The script as a container runs it, by many at once.
#[test]
fn a_claim_in_a_container_is_never_taken_twice_or_forgotten() {
	let folder = tempfile::tempdir().unwrap();
	let lock = folder.path().join("lock");
	let (owners, taken) = (AtomicUsize::new(0), AtomicUsize::new(0));
	let claim = || {
		for _ in 0..100 {
			let mut shell = Command::new("sh");
			let said = shell.args(["-c", CLAIM, "sh"]).arg(&lock).output().unwrap();
			if !said.stdout.starts_with(b"made") {
				continue;
			}
			assert_eq!(owners.fetch_add(1, Ordering::SeqCst), 0, "two have it");
			taken.fetch_add(1, Ordering::SeqCst);
			owners.fetch_sub(1, Ordering::SeqCst);
			std::fs::remove_file(&lock).unwrap();
		}
	};
	std::thread::scope(|scope| {
		for _ in 0..6 {
			scope.spawn(claim);
		}
	});
	assert!(taken.into_inner() > 0);
	assert!(!lock.exists(), "nobody owns it");
}
