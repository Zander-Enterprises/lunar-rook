//! The Issues board's commands (ADR 0193, 0197, 0198). The coder runs the
//! board, since it starts and watches the chats.

use moon_protocol::issues::{
	IssueDraft, IssueEdit, IssueEditRequest, IssueList, IssueMade, IssueMove, IssueMoveRequest, IssueOptions,
	IssueSortRequest, IssueStartRequest, IssueText,
};
use moon_protocol::MoonError;

use crate::AppCore;

pub async fn issues_list(app: &AppCore, whole: bool) -> Result<IssueList, MoonError> {
	Ok(app.coder.board_list(whole).await?)
}

pub async fn issue_move(app: &AppCore, request: IssueMoveRequest) -> Result<IssueMove, MoonError> {
	Ok(app.coder.board_move(request).await?)
}

pub async fn issue_start(app: &AppCore, request: IssueStartRequest) -> Result<IssueMove, MoonError> {
	Ok(app.coder.board_start(request).await?)
}

pub async fn issues_starts(app: &AppCore, is_on: bool, limit: u8) -> Result<IssueList, MoonError> {
	Ok(app.coder.board_starts(is_on, limit).await)
}

pub async fn issue_read(app: &AppCore, repo: String, number: u32) -> Result<IssueText, MoonError> {
	Ok(app.coder.board_issue(&repo, number).await?)
}

pub async fn issue_options(app: &AppCore, repo: String) -> Result<IssueOptions, MoonError> {
	Ok(app.coder.board_options(&repo).await?)
}

pub async fn issue_create(app: &AppCore, draft: IssueDraft) -> Result<IssueMade, MoonError> {
	Ok(app.coder.board_create(draft).await?)
}

pub async fn issue_edit(app: &AppCore, request: IssueEditRequest) -> Result<IssueEdit, MoonError> {
	Ok(app.coder.board_edit(request).await?)
}

pub async fn issue_sort(app: &AppCore, request: IssueSortRequest) -> Result<(), MoonError> {
	Ok(app.coder.board_sort(request).await?)
}

pub async fn issue_comment(app: &AppCore, repo: String, number: u32, body: String) -> Result<(), MoonError> {
	Ok(app.coder.board_comment(&repo, number, &body).await?)
}

crate::commands! {
	issues_list([app] whole: bool),
	issue_move([app] request: IssueMoveRequest),
	issue_start([app] request: IssueStartRequest),
	issues_starts([app] is_on: bool, limit: u8),
	issue_read([app] repo: String, number: u32),
	issue_options([app] repo: String),
	issue_create([app] draft: IssueDraft),
	issue_edit([app] request: IssueEditRequest),
	issue_sort([app] request: IssueSortRequest),
	issue_comment([app] repo: String, number: u32, body: String),
}
