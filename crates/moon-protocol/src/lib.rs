//! moon-protocol — single source of truth for the JSON-RPC schema between
//! the UI, the local core, and the in-container agent.
//!
//! See [specs/protocol.md](../../specs/protocol.md).

pub mod app_info;
pub mod app_state;
pub mod assistant;
pub mod browser;
pub mod coder_graph;
pub mod coder_hub;
pub mod coder_instructions;
pub mod coder_mcp;
pub mod coder_memory;
pub mod coder_models;
pub mod coder_permissions;
pub mod coder_skills;
pub mod coder_slack;
pub mod container;
pub mod editorconfig;
pub mod error;
pub mod focus_socket;
pub mod fs;
pub mod git;
pub mod inbox;
pub mod issues;
pub mod local_rook;
pub mod logs;
pub mod lsp;
pub mod media;
pub mod ports;
pub mod review;
pub mod search;
pub mod session;
pub mod terminal;
pub mod theme;
pub mod voice;
pub mod work_map;
pub mod workspace;

pub use error::MoonError;

/// Protocol version. Bumped on breaking changes; UI and agent must match.
///
/// v2: `focus_socket::Request` grew an `Rpc` variant + `RpcRequest` /
/// `RpcResponse` types so `moon-bridge` (Phase 13) can reach the
/// workspace process's coder + git surface from outside the webview.
pub const PROTOCOL_VERSION: u32 = 2;

/// Result alias used everywhere the protocol surfaces errors.
pub type MoonResult<T> = std::result::Result<T, MoonError>;
