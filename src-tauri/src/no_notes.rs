//! The Notes screen where there is no view for it yet: everywhere but on Linux.

use moon_protocol::MoonError;

#[tauri::command]
pub async fn notes_show(_top: i32, _bottom: i32) -> Result<(), MoonError> {
	Err(MoonError::invalid("Notes are only in the Linux version so far."))
}

#[tauri::command]
pub fn notes_hide() -> Result<(), MoonError> {
	Ok(())
}
