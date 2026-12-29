//! On Windows, a program for the command line that a windowed app starts opens a
//! black window of its own, unless the app has a console to share.

use std::io;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use windows_sys::Win32::System::Console::{AttachConsole, GetConsoleCP};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const TRIES: u32 = 100;
const PAUSE: Duration = Duration::from_millis(20);

/// Gives this process a console without a window, which all that it starts
/// share. Windows only makes one for a new process, so one is started for it
/// and its console is joined.
pub fn share_hidden() -> io::Result<()> {
	// SAFETY: takes nothing and only reads.
	if unsafe { GetConsoleCP() } != 0 {
		return Ok(());
	}
	let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
	// Waits for input that never comes.
	let mut holder = Command::new(windows.join(r"System32\cmd.exe"))
		.arg("/d")
		.creation_flags(CREATE_NO_WINDOW)
		.stdin(Stdio::piped())
		.stdout(Stdio::null())
		.stderr(Stdio::null())
		.spawn()?;
	let joined = join(holder.id());
	// The console stays as long as someone uses it.
	let _ = holder.kill();
	let _ = holder.wait();
	joined
}

/// It takes a moment until the console of a new process is there.
fn join(process: u32) -> io::Result<()> {
	for _ in 0..TRIES {
		// SAFETY: takes a number.
		if unsafe { AttachConsole(process) } != 0 {
			return Ok(());
		}
		std::thread::sleep(PAUSE);
	}
	Err(io::Error::last_os_error())
}
