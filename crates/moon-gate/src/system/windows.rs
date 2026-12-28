//! Windows' answers.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};

use windows_sys::Win32::Foundation::ERROR_CANT_RESOLVE_FILENAME;
use windows_sys::Win32::Storage::FileSystem::{
	GetFileInformationByHandle, GetFileType, GetFinalPathNameByHandleW, BY_HANDLE_FILE_INFORMATION,
	FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_TYPE_DISK,
};

use super::{Details, Id};

/// The variable with the owner's home folder.
pub const HOME: &str = "USERPROFILE";

/// Without their drive, since the rules compare names: the accounts' password
/// hashes, the system's own keys and sign-ins, and what crashed programs held.
pub const PRIVATE: [&str; 11] = [
	r"\Windows\System32\config",
	r"\Windows\ServiceProfiles",
	r"\Windows\System32\Microsoft\Protect",
	r"\Windows\Minidump",
	r"\Windows\MEMORY.DMP",
	r"\ProgramData\Microsoft\Crypto",
	r"\ProgramData\Microsoft\Protect",
	r"\ProgramData\Microsoft\Vault",
	r"\ProgramData\Microsoft\Windows\WER",
	r"\ProgramData\ssh",
	r"\System Volume Information",
];

/// The system's own folders and the installed programs, which start with the
/// PC or at a login.
pub const STARTS_THE_PC: [&str; 7] = [
	r"\Windows",
	r"\Program Files",
	r"\Program Files (x86)",
	r"\ProgramData",
	r"\Boot",
	r"\EFI",
	r"\Recovery",
];

/// What PowerShell runs when it starts, and the folder of programs that start
/// at a login. OneDrive often takes over the documents folder.
pub const MORE_STARTERS: [&str; 5] = [
	"AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup",
	"Documents/PowerShell",
	"Documents/WindowsPowerShell",
	"OneDrive/Documents/PowerShell",
	"OneDrive/Documents/WindowsPowerShell",
];
/// Every app's own settings and programs.
pub const MORE_CLOSED: [&str; 1] = ["AppData"];
/// Inside a closed folder, where programs put what they throw away.
pub const OPEN: Option<&str> = Some("AppData/Local/Temp");

/// More private places below the home folder. An app's whole folder is closed,
/// also where only some of its files hold a sign-in.
pub const MORE_PRIVATE: [(&str, &[&str]); 2] = [("AppData/Roaming", &IN_ROAMING), ("AppData/Local", &IN_LOCAL)];

const IN_ROAMING: [&str; 62] = [
	// Windows' own store of passwords, and the keys it is locked with.
	"Microsoft/Credentials",
	"Microsoft/Crypto",
	"Microsoft/Protect",
	"Microsoft/Vault",
	"Microsoft/SystemCertificates",
	"Microsoft/UserSecrets",
	"Microsoft/Teams",
	// Git hosts, registries, cloud and deploy tools.
	"GitHub CLI",
	"GitHub Desktop",
	"glab-cli",
	"tea",
	"forgejo",
	"NuGet",
	"Composer",
	"gcloud",
	"rclone",
	"doctl",
	"hcloud",
	"netlify",
	"com.vercel.cli",
	"xdg.data/com.vercel.cli",
	"helm",
	"terraform.rc",
	"terraform.d",
	"pypoetry",
	"Subversion/auth",
	"postgresql/pgpass.conf",
	"MySQL",
	"Docker",
	"Docker Desktop",
	// AI tools and editors.
	"Claude",
	"Codex",
	"anthropic",
	"Code",
	"Code - Insiders",
	"VSCodium",
	"Cursor",
	"Windsurf",
	"JetBrains",
	"Sublime Text",
	// Browsers and mail that keep their profile here.
	"Mozilla",
	"Thunderbird",
	"LibreWolf",
	"Waterfox",
	"zen",
	"Opera Software",
	// Keys and password managers.
	"gnupg",
	"1Password",
	"Bitwarden",
	"Bitwarden CLI",
	"KeePass",
	"KeePassXC",
	// Chat, sync, file transfer, notes and broadcasting.
	"discord",
	"Slack",
	"Signal",
	"Element",
	"Telegram Desktop",
	"Zoom",
	"FileZilla",
	"trilium-data",
	"obsidian",
	"obs-studio",
];

const IN_LOCAL: [&str; 32] = [
	"Microsoft/Credentials",
	"Microsoft/Vault",
	"Microsoft/Protect",
	"Microsoft/TokenBroker",
	"Microsoft/IdentityCache",
	"Microsoft/OneAuth",
	"Microsoft/Outlook",
	"Microsoft/Edge",
	".IdentityService",
	// Apps from the Store, each with its settings, and Linux systems.
	"Packages",
	"wsl",
	// Memory of programs that crashed.
	"CrashDumps",
	"Google",
	"Chromium",
	"BraveSoftware",
	"Vivaldi",
	"Mozilla",
	"1Password",
	"Bitwarden",
	"KeePassXC",
	"gopass",
	"Syncthing",
	"ngrok",
	"opencode",
	"claude-cli-nodejs",
	"AnthropicClaude",
	"Postman",
	"JetBrains",
	"Docker",
	"Dropbox",
	"Slack",
	"Spotify",
];

/// Git's settings for everyone on this PC.
pub fn shared_git_settings() -> Vec<PathBuf> {
	let below = |variable: &str, file: &str| Some(PathBuf::from(std::env::var_os(variable)?).join(file));
	[
		below("ProgramFiles", r"Git\etc\gitconfig"),
		below("ProgramData", r"Git\config"),
	]
	.into_iter()
	.flatten()
	.collect()
}

pub fn details(path: &Path, about: Metadata, follow: bool) -> io::Result<Details> {
	let flags = match follow {
		true => FILE_FLAG_BACKUP_SEMANTICS,
		false => FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
	};
	let (id, links) = identity_of(&open_with(path, flags)?)?;
	Ok(Details { about, id, links })
}

pub fn details_of(file: &File) -> io::Result<Details> {
	let (id, links) = identity_of(file)?;
	Ok(Details {
		about: file.metadata()?,
		id,
		links,
	})
}

fn identity_of(file: &File) -> io::Result<(Id, u64)> {
	// SAFETY: the structure holds only integers, for which zero is valid.
	let mut about: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
	// SAFETY: the handle is open, and `about` outlives the call.
	if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut about) } == 0 {
		return Err(io::Error::last_os_error());
	}
	let id = Id {
		drive: about.dwVolumeSerialNumber.into(),
		file: u64::from(about.nFileIndexHigh) << 32 | u64::from(about.nFileIndexLow),
	};
	Ok((id, about.nNumberOfLinks.into()))
}

/// Opens a file or folder only to ask about it. Others may go on using it.
fn open_with(path: &Path, flags: u32) -> io::Result<File> {
	OpenOptions::new()
		.access_mode(FILE_READ_ATTRIBUTES)
		.custom_flags(flags)
		.open(path)
}

/// Opens a path only to look at it.
pub fn open_to_look(path: &Path) -> io::Result<File> {
	open_with(path, FILE_FLAG_BACKUP_SEMANTICS)
}

/// Opens a file to read it, following no link. Windows can only be told that of
/// the last name, so where it ended up is compared.
pub fn open_unlinked(real: &Path) -> io::Result<File> {
	let file = OpenOptions::new()
		.read(true)
		.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
		.open(real)?;
	is_at(file, real)
}

/// Opens a folder only to hold it, following no link.
pub fn open_folder(real: &Path) -> io::Result<File> {
	let folder = open_with(real, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)?;
	if !folder.metadata()?.is_dir() {
		return Err(io::ErrorKind::NotADirectory.into());
	}
	is_at(folder, real)
}

fn is_at(file: File, real: &Path) -> io::Result<File> {
	if super::super::paths::is_under(&real_path(&file)?, real) {
		return Ok(file);
	}
	Err(io::Error::other("a link leads somewhere else"))
}

/// Opens a file to read it. A pipe can't be in a folder here, but a name can
/// stand for a device.
pub fn open_at_once(path: &Path) -> io::Result<File> {
	let file = File::open(path)?;
	// SAFETY: the handle is open.
	if unsafe { GetFileType(file.as_raw_handle()) } != FILE_TYPE_DISK {
		return Err(io::Error::other("it is a device"));
	}
	Ok(file)
}

/// Where an open file really is, with every name in full.
pub fn real_path(file: &File) -> io::Result<PathBuf> {
	let mut name = vec![0u16; 512];
	loop {
		let room = u32::try_from(name.len()).map_err(io::Error::other)?;
		// SAFETY: the handle is open, and the buffer has the room it is said to.
		let length = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), name.as_mut_ptr(), room, 0) };
		let length = length as usize;
		if length == 0 {
			return Err(io::Error::last_os_error());
		}
		if length < name.len() {
			name.truncate(length);
			return Ok(usual(std::ffi::OsString::from_wide(&name).into()));
		}
		name.resize(length + 1, 0);
	}
}

/// A path as people write it: Windows puts `\\?\` before one it was asked for.
fn usual(path: PathBuf) -> PathBuf {
	let mut parts = path.components();
	let Some(Component::Prefix(prefix)) = parts.next() else {
		return path;
	};
	let mut out = match prefix.kind() {
		Prefix::VerbatimDisk(drive) => PathBuf::from(format!(r"{}:\", char::from(drive))),
		Prefix::VerbatimUNC(server, share) => {
			let mut out = std::ffi::OsString::from(r"\\");
			out.push(server);
			out.push(r"\");
			out.push(share);
			out.push(r"\");
			PathBuf::from(out)
		}
		_ => return path,
	};
	out.extend(parts.filter(|part| *part != Component::RootDir));
	out
}

/// Nothing here shows other programs' memory as files.
pub fn shows_memory(_file: &File) -> io::Result<bool> {
	Ok(false)
}

/// The full name of a file or folder, with every link followed, as people write
/// it. The standard library's starts with `\\?\`, which other programs and the
/// rules don't take for the same place.
pub fn canonical(path: &Path) -> io::Result<PathBuf> {
	fs::canonicalize(path).map(usual)
}

pub fn read_link(path: &Path) -> io::Result<PathBuf> {
	fs::read_link(path).map(usual)
}

/// Whether opening a link failed because it leads in a circle.
pub fn is_circle(error: &io::Error) -> bool {
	error.raw_os_error() == Some(ERROR_CANT_RESOLVE_FILENAME as i32)
}

/// Whether `path` is the null device, which has a name in every folder.
pub fn is_null_device(path: &Path) -> bool {
	path.file_name().is_some_and(|name| name.eq_ignore_ascii_case("nul"))
}

/// Whether the file belongs to whoever runs Rook. Not asked here: yes is the
/// answer that keeps more closed.
pub fn is_own(_details: &Details) -> bool {
	true
}

/// Why programs here could read `text` as another path than it looks. Windows
/// has several ways to write one file's name.
pub fn misread(text: &str) -> Option<&'static str> {
	for part in Path::new(text).components() {
		let name = match part {
			Component::Prefix(prefix) => match prefix.kind() {
				Prefix::Disk(_) if Path::new(text).has_root() => continue,
				Prefix::Disk(_) => return Some("names a drive without a folder on it"),
				_ => return Some("starts with \\\\, which reaches devices and other computers"),
			},
			Component::Normal(name) => name.to_string_lossy(),
			_ => continue,
		};
		if name.contains(':') {
			return Some("has a colon in a name, which leads to a hidden part of a file");
		}
		if name.ends_with(['.', ' ']) {
			return Some("has a name that ends with a dot or a space, which Windows leaves out");
		}
		if name.contains(['<', '>', '"', '|', '?', '*']) {
			return Some("has a character that no file name can have");
		}
		if is_device(&name) {
			return Some("names a device, not a file");
		}
	}
	None
}

/// Whether Windows takes a name for a device, whatever its ending.
fn is_device(name: &str) -> bool {
	let name = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
	let numbered = ["COM", "LPT"].iter().any(|kind| {
		let number = name.strip_prefix(kind);
		number.is_some_and(|number| {
			let mut digits = number.chars();
			let is_one = digits
				.next()
				.is_some_and(|digit| digit.is_ascii_digit() || matches!(digit, '¹' | '²' | '³'));
			is_one && digits.next().is_none()
		})
	});
	numbered || ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&name.as_str())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn names_that_windows_reads_another_way_are_told() {
		for text in [
			"C:notes.txt",
			r"\\server\share\a",
			r"\\?\C:\a",
			r"\\.\PhysicalDrive0",
			"notes.txt:hidden",
			".ssh./id",
			".ssh /id",
			"NUL",
			"a/con.txt",
			"com1",
			"LPT¹.log",
			"a*b",
		] {
			assert!(misread(text).is_some(), "{text}");
		}
		for text in [
			r"C:\a\b.txt",
			"a/b.txt",
			r"..\a",
			"console.txt",
			"com10",
			"common",
			".env",
		] {
			assert_eq!(misread(text), None, "{text}");
		}
	}

	#[test]
	fn a_path_loses_what_windows_puts_before_it() {
		assert_eq!(usual(r"\\?\C:\a\b".into()), PathBuf::from(r"C:\a\b"));
		assert_eq!(
			usual(r"\\?\UNC\server\share\a".into()),
			PathBuf::from(r"\\server\share\a")
		);
		assert_eq!(usual(r"C:\a".into()), PathBuf::from(r"C:\a"));
	}
}
