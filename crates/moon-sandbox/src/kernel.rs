//! What `bwrap` itself leaves open: the app's open files, the login's kernel
//! keyring, and abstract sockets, which X11 listens on and no mount hides.

use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

use libc::{c_long, c_ulong};

// linux/landlock.h and linux/keyctl.h; the libc crate doesn't have them.
const SCOPE_ABSTRACT_SOCKETS: u64 = 1 << 0;
const JOIN_SESSION_KEYRING: c_long = 1;
/// The first descriptor after standard input, output and error.
const FIRST_OTHER: c_long = 3;
/// System calls take whole registers, so a plain `0` would be too short.
const NONE: c_long = 0;

/// `struct landlock_ruleset_attr`.
#[repr(C)]
struct Handled {
	files: u64,
	net: u64,
	scoped: u64,
}

/// Makes `command` give these up just before it runs.
pub fn close_off(command: &mut Command) {
	// SAFETY: the closure only makes system calls, which are safe between fork
	// and exec, and allocates nothing.
	unsafe {
		command.pre_exec(|| {
			// Closed by the exec, not now: Rust still reports an error through one.
			check(libc::syscall(
				libc::SYS_close_range,
				FIRST_OTHER,
				c_long::from(u32::MAX),
				c_long::from(libc::CLOSE_RANGE_CLOEXEC),
			))?;
			// A new, empty keyring instead of the login's.
			check(libc::syscall(libc::SYS_keyctl, JOIN_SESSION_KEYRING, NONE))?;
			leave_abstract_sockets();
			Ok(())
		});
	}
}

/// Best effort: a kernel before 6.12 doesn't know this limit, and the sandbox
/// is still worth having there.
fn leave_abstract_sockets() {
	// No file rule in it, because that would forbid `bwrap` to mount.
	let handled = Handled {
		files: 0,
		net: 0,
		scoped: SCOPE_ABSTRACT_SOCKETS,
	};
	// SAFETY: `handled` outlives the call, and the size is its own. The other
	// two calls take numbers only.
	unsafe {
		let rules = libc::syscall(
			libc::SYS_landlock_create_ruleset,
			&raw const handled,
			std::mem::size_of::<Handled>(),
			NONE,
		);
		if rules < 0 {
			return;
		}
		// The kernel wants this before a normal user limits itself.
		let (on, none): (c_ulong, c_ulong) = (1, 0);
		libc::prctl(libc::PR_SET_NO_NEW_PRIVS, on, none, none, none);
		libc::syscall(libc::SYS_landlock_restrict_self, rules, NONE);
	}
}

fn check(result: c_long) -> io::Result<()> {
	if result == -1 {
		return Err(io::Error::last_os_error());
	}
	Ok(())
}
