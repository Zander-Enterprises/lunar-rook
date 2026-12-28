//! The Notes screen's back end (ADR 0138): the Trilium fork's server,
//! run as our own background program, and the gate its view goes through.
//!
//! The server asks for no password, so nothing but the Notes view may
//! reach it. It listens on a socket file in a folder only the user can
//! open, never on a port; [`gate`] is the one way in from a web view.
#![cfg(unix)]

mod engine;
mod gate;

pub use engine::Engine;
pub use gate::Gate;
