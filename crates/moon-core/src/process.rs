//! Whether another process is still there.

/// Whether a process with this number runs. When that can't be told, yes.
#[cfg(unix)]
pub fn is_alive(pid: u32) -> bool {
	let Ok(pid) = i32::try_from(pid) else {
		return false;
	};
	if pid == 0 {
		return false;
	}
	// SAFETY: signal 0 only asks whether the process is there.
	let there = unsafe { libc::kill(pid, 0) } == 0;
	// One of another user can't be signalled, but is there.
	there || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

#[cfg(windows)]
pub fn is_alive(pid: u32) -> bool {
	use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0};
	use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

	// SAFETY: these take numbers, and the handle is closed once, after its use.
	unsafe {
		let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
		if process.is_null() {
			return std::io::Error::last_os_error().raw_os_error() != Some(ERROR_INVALID_PARAMETER as i32);
		}
		let ended = WaitForSingleObject(process, 0) == WAIT_OBJECT_0;
		CloseHandle(process);
		!ended
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn this_process_is_there_and_one_that_ended_is_not() {
		assert!(is_alive(std::process::id()));
		assert!(!is_alive(0) || cfg!(windows));
		let program = if cfg!(windows) { "whoami" } else { "true" };
		let mut child = std::process::Command::new(program)
			.stdout(std::process::Stdio::null())
			.spawn()
			.unwrap();
		let pid = child.id();
		child.wait().unwrap();
		drop(child);
		assert!(!is_alive(pid));
	}
}
