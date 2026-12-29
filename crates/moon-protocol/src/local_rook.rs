use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum LocalRookRequest {
	Ask { query: String },
	Search { query: String },
	Graph { query: String },
	Repair { query: String, tests: Vec<String> },
	Apply { ticket: String },
}

#[derive(Debug, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LocalRookReply {
	pub text: String,
	pub diff: Option<String>,
	pub ticket: Option<String>,
}
