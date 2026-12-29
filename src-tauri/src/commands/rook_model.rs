//! A machine-local model choice shared by the IDE and the standalone assistant.
use crate::state::AppState;
use camino::Utf8Path;
use moon_protocol::{coder_models::SubagentModelPick, MoonError};
use tauri::State;
use tokio::fs;

const FILE: &str = "rook-assistant-model.json";

pub async fn read(config_dir: &Utf8Path) -> Result<Option<SubagentModelPick>, MoonError> {
	match fs::read(config_dir.join(FILE)).await {
		Ok(bytes) => serde_json::from_slice(&bytes).map_err(MoonError::io),
		Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
		Err(err) => Err(MoonError::io(err)),
	}
}

async fn write(config_dir: &Utf8Path, pick: Option<SubagentModelPick>) -> Result<(), MoonError> {
	let bytes = serde_json::to_vec(&pick).map_err(MoonError::io)?;
	fs::create_dir_all(config_dir).await.map_err(MoonError::io)?;
	// A second settings window may be saving at the same time.
	let temp = config_dir.join(format!(".{FILE}.{}", uuid::Uuid::new_v4()));
	let save = async {
		fs::write(&temp, bytes).await?;
		fs::rename(&temp, config_dir.join(FILE)).await
	};
	if let Err(err) = save.await {
		let _ = fs::remove_file(&temp).await;
		return Err(MoonError::io(err));
	}
	Ok(())
}

#[tauri::command]
pub async fn rook_model_get(state: State<'_, AppState>) -> Result<Option<SubagentModelPick>, MoonError> {
	read(&state.config_dir).await
}

#[tauri::command]
pub async fn rook_model_set(state: State<'_, AppState>, pick: Option<SubagentModelPick>) -> Result<(), MoonError> {
	write(&state.config_dir, pick).await
}

#[cfg(test)]
mod tests {
	use super::*;
	use moon_protocol::coder_models::CoderProviderLock;

	#[tokio::test]
	async fn selection_preserves_account_and_can_return_to_default() {
		let temp = tempfile::tempdir().unwrap();
		let dir = Utf8Path::from_path(temp.path()).unwrap();
		assert_eq!(read(dir).await.unwrap(), None);
		for provider in [CoderProviderLock::Hf, CoderProviderLock::User { id: "local".into() }] {
			let pick = Some(SubagentModelPick {
				provider,
				model: "example".into(),
			});
			write(dir, pick.clone()).await.unwrap();
			assert_eq!(read(dir).await.unwrap(), pick);
		}
		write(dir, None).await.unwrap();
		assert_eq!(read(dir).await.unwrap(), None);
		fs::write(dir.join(FILE), b"{").await.unwrap();
		assert!(read(dir).await.is_err());
	}
}
