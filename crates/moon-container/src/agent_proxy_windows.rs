//! No agent proxy on Windows: its SSH agent listens on a named pipe, which a
//! Linux container can't be given. Containers there have no SSH agent.

use camino::Utf8Path;

pub async fn spawn(_moon_data_dir: &Utf8Path) -> std::io::Result<()> {
	Ok(())
}

pub fn registered_dir() -> Option<&'static Utf8Path> {
	None
}
