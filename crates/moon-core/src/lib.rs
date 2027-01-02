//! moon-core — workspace brain.
//!
//! Hosts the `WorkspaceHost` trait + implementations and the workspace registry.
//! Linked into both the Tauri app (local mode) and `moon-remote` (the future
//! remote-host runtime). The in-process AI agent (`moon-coder`) drives this
//! same trait via the host of the active folder.
//!
//! See [specs/architecture.md](../../../specs/architecture.md).

/// The full name of a file or folder. The permission rules name it the same way.
pub use moon_gate::canonical;

pub mod app_state;
pub mod bash;
pub mod board;
#[cfg(windows)]
pub mod console;
pub mod editorconfig;
pub mod forge;
mod forgejo_login;
pub mod format;
pub mod git;
pub mod github_assets;
pub mod host;
pub mod inbox;
pub mod issue;
pub mod issues;
pub mod lint_staged;
pub mod local_socket;
pub mod logs;
pub mod lsp;
pub mod pre_save;
pub mod process;
pub mod pull_request;
pub mod pull_state;
pub mod removed_branches;
pub mod review_merge;
pub mod search;
pub mod secrets;
pub mod session;
pub mod shell;
pub mod slashes;
pub mod trashed;
pub mod workspace;
pub mod worktree;

#[cfg(test)]
pub mod test_util;

pub use host::{read_host_bytes, read_host_file, write_host_file, LocalHost, WorkspaceHost};
pub use logs::LogSink;
pub use shell::{AlwaysHostResolver, ShellResolver, ShellResolverHandle, ShellTarget};
pub use workspace::{WorkspaceFolderEntry, WorkspaceRegistry};
pub use worktree::{worktree_container_path, WORKTREES_DIR_NAME};

pub use moon_protocol as protocol;
