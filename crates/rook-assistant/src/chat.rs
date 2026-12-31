//! Canopy's chat, reached from the Sessions page through the popup's own
//! same-user socket (ADR 0187).
use super::{desktop, socket};
use anyhow::{ensure, Context, Result};
use camino::Utf8Path;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const POPUP: &str = "rook-assistant";
const HISTORY_EVENTS: usize = 80;

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChatRequest {
	Read,
	Send {
		text: String,
	},
	/// The owner's answer to a question of Canopy's own chat.
	Answer {
		call_id: String,
		answers: Value,
	},
}

#[derive(Debug, Default, Serialize)]
pub struct Chat {
	/// False while the popup isn't running.
	pub open: bool,
	pub running: bool,
	pub events: Value,
}

/// `popup_dir` is the popup's own workspaces directory.
pub async fn chat(popup_dir: &Utf8Path, request: ChatRequest) -> Result<Chat> {
	let path = socket(popup_dir, POPUP)?.with_file_name("run").join("instance.sock");
	let active = match desktop(&path, "coder_active_session", json!({})).await {
		Ok(active) => active,
		Err(_) if matches!(request, ChatRequest::Read) => return Ok(Chat::default()),
		Err(err) => return Err(err.context("Canopy is not running")),
	};
	let id = active["id"].as_str().context("Open Canopy to start a chat")?;
	match request {
		ChatRequest::Send { text } => {
			ensure!(!text.trim().is_empty(), "Message is empty");
			desktop(&path, "coder_send", json!({"session_id":id,"text":text})).await?;
		}
		ChatRequest::Answer { call_id, answers } => {
			let params = json!({"call_id":call_id,"response":{"answers":answers}});
			let reply = desktop(&path, "coder_respond_to_prompt", params).await?;
			ensure!(reply["accepted"] == true, "This request is no longer pending.");
		}
		ChatRequest::Read => {}
	}
	let params = json!({"id":id,"max_events":HISTORY_EVENTS});
	let mut view = desktop(&path, "coder_open_session", params).await?;
	Ok(Chat {
		open: true,
		running: view["in_flight"] == true,
		events: view["events"].take(),
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[tokio::test]
	async fn a_popup_that_is_not_running_reads_as_closed_and_takes_no_message() {
		let temp = tempfile::tempdir().unwrap();
		let dir = Utf8Path::from_path(temp.path()).unwrap();
		assert!(!chat(dir, ChatRequest::Read).await.unwrap().open);
		let send = ChatRequest::Send { text: "hi".into() };
		assert!(chat(dir, send).await.is_err());
	}
}
