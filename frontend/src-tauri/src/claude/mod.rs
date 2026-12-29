//! Lets Claude read the recorded meetings and, if the user wants it, the dictations and the vocabulary.
//!
//! `meetily --mcp <data directory>` runs a Model Context Protocol server on stdin and stdout
//! instead of the app. Claude starts it when it needs it; the app does not have to be open.
//! The server does only what the user allows in the settings, and changes nothing but the vocabulary. What Claude
//! writes instead of a word has a permission of its own, see dictation/by_claude.rs.

pub mod access;
pub mod commands;
mod connection;
pub mod discuss;
mod extension;
pub(crate) mod meetings;
pub(crate) mod search;
mod server;

use std::path::Path;

/// First argument that starts the server instead of the app.
pub const SERVER_FLAG: &str = "--mcp";

/// Serve until Claude closes the connection. Nothing else may be written to stdout.
pub fn serve(data_dir: &Path) -> anyhow::Result<()> {
    tokio::runtime::Runtime::new()?.block_on(server::serve(data_dir))
}
