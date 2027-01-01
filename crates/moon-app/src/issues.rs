//! The Issues board's commands (ADR 0193).

use moon_protocol::issues::IssueList;
use moon_protocol::MoonError;

use crate::inbox::project_folders;
use crate::AppCore;

pub async fn issues_list(app: &AppCore) -> Result<IssueList, MoonError> {
	moon_core::issues::list(project_folders(app).await)
		.await
		.map_err(MoonError::Internal)
}

crate::commands! {
	issues_list([app]),
}
