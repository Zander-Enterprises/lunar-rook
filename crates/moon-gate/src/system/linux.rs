//! Linux's answers.

use std::ffi::CString;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use super::{Details, Id};

/// The variable with the owner's home folder.
pub const HOME: &str = "HOME";

/// Kernel and runtime folders: other programs' memory, environment and open
/// files, and the sockets of the keyring and of the SSH and GPG agents. Then
/// the memory of crashed programs, and what programs wrote to the log.
pub const PRIVATE: [&str; 6] = [
	"/proc",
	"/sys",
	"/dev",
	"/run",
	"/var/lib/systemd/coredump",
	"/var/log/journal",
];

/// The system's own folders, which hold SDDM, PAM, the kernel, what starts it
/// and the graphics driver.
pub const STARTS_THE_PC: [&str; 4] = ["/boot", "/efi", "/etc", "/usr"];

/// More places in the home folder that start programs at a login, and more
/// folders in it that are closed to changes. The usual ones are in `login`.
pub const MORE_STARTERS: [&str; 0] = [];
pub const MORE_CLOSED: [&str; 0] = [];
/// Inside a closed folder, where programs put what they throw away.
pub const OPEN: Option<&str> = None;

/// More private places below the home folder.
pub const MORE_PRIVATE: [(&str, &[&str]); 0] = [];

/// Git's settings for everyone on this PC.
pub fn shared_git_settings() -> Vec<PathBuf> {
	vec![PathBuf::from("/etc/gitconfig")]
}

pub fn details(_path: &Path, about: Metadata, _follow: bool) -> io::Result<Details> {
	Ok(Details {
		id: Id {
			drive: about.dev(),
			file: about.ino(),
		},
		links: about.nlink(),
		about,
	})
}

pub fn details_of(file: &File) -> io::Result<Details> {
	details(Path::new(""), file.metadata()?, true)
}

/// Opens a path only to look at it. The kernel refuses the special links in
/// /proc (`self/root`, `<pid>/cwd`, `self/fd/N`): they would lead Rook
/// somewhere else than the engine.
pub fn open_to_look(path: &Path) -> io::Result<File> {
	open_how(path, libc::O_PATH, libc::RESOLVE_NO_MAGICLINKS)
}

/// Opens a file to read it, following no link. A pipe put there meanwhile must
/// not keep Rook waiting.
pub fn open_unlinked(real: &Path) -> io::Result<File> {
	let flags = libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOCTTY;
	open_how(real, flags, libc::RESOLVE_NO_SYMLINKS)
}

/// Opens a folder only to hold it, following no link.
pub fn open_folder(real: &Path) -> io::Result<File> {
	let flags = libc::O_PATH | libc::O_DIRECTORY;
	open_how(real, flags, libc::RESOLVE_NO_SYMLINKS)
}

/// Opens a file to read it without waiting on a pipe in its place.
pub fn open_at_once(path: &Path) -> io::Result<File> {
	let flags = libc::O_NONBLOCK | libc::O_CLOEXEC;
	OpenOptions::new().read(true).custom_flags(flags).open(path)
}

fn open_how(path: &Path, flags: i32, resolve: u64) -> io::Result<File> {
	let name = CString::new(path.as_os_str().as_bytes())?;
	// SAFETY: open_how holds only integers, for which zero is valid.
	let mut how: libc::open_how = unsafe { std::mem::zeroed() };
	how.flags = (flags | libc::O_CLOEXEC) as u64;
	how.resolve = resolve;
	// SAFETY: name and how outlive the call, and the size is how's own.
	let fd = unsafe {
		libc::syscall(
			libc::SYS_openat2,
			libc::AT_FDCWD,
			name.as_ptr(),
			&raw const how,
			size_of::<libc::open_how>(),
		)
	};
	if fd < 0 {
		return Err(io::Error::last_os_error());
	}
	// SAFETY: the kernel just gave Rook this descriptor, and nothing else owns it.
	Ok(unsafe { File::from_raw_fd(fd as i32) })
}

/// Where an open file really is.
pub fn real_path(file: &File) -> io::Result<PathBuf> {
	fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

/// Whether a file shows other programs' memory: it belongs to a procfs,
/// wherever that is mounted.
pub fn shows_memory(file: &File) -> io::Result<bool> {
	// SAFETY: statfs holds only integers, for which zero is valid.
	let mut info: libc::statfs = unsafe { std::mem::zeroed() };
	// SAFETY: the descriptor is open, and info outlives the call.
	if unsafe { libc::fstatfs(file.as_raw_fd(), &raw mut info) } != 0 {
		return Err(io::Error::last_os_error());
	}
	Ok(info.f_type == libc::PROC_SUPER_MAGIC)
}

/// The full name of a file or folder, with every link followed.
pub fn canonical(path: &Path) -> io::Result<PathBuf> {
	fs::canonicalize(path)
}

pub fn read_link(path: &Path) -> io::Result<PathBuf> {
	fs::read_link(path)
}

/// Whether opening a link failed because it leads in a circle.
pub fn is_circle(error: &io::Error) -> bool {
	error.raw_os_error() == Some(libc::ELOOP)
}

/// Whether `path` leads to the null device. By identity, not by name: a link
/// to it is it too.
pub fn is_null_device(path: &Path) -> bool {
	let id = |path: &Path| Details::followed(path).ok().map(|details| details.id);
	id(path).is_some_and(|found| id(Path::new("/dev/null")) == Some(found))
}

/// Whether the file belongs to whoever runs Rook.
pub fn is_own(details: &Details) -> bool {
	// SAFETY: geteuid only reads.
	details.uid() == unsafe { libc::geteuid() }
}

/// Why programs here could read `text` as another path than it looks.
pub fn misread(_text: &str) -> Option<&'static str> {
	None
}
