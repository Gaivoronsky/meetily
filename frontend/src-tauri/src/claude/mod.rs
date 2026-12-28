//! Lets Claude read the recorded meetings.
//!
//! `meetily --mcp <data directory>` runs a Model Context Protocol server on stdin and stdout
//! instead of the app. Claude starts it when it needs it; the app does not have to be open.
//! The server only reads, and only while the user allows it in the settings.

pub mod access;
pub mod commands;
mod extension;
pub(crate) mod meetings;
mod search;
mod server;

use std::path::Path;

/// First argument that starts the server instead of the app.
pub const SERVER_FLAG: &str = "--mcp";

/// Serve until Claude closes the connection. Nothing else may be written to stdout.
pub fn serve(data_dir: &Path) -> anyhow::Result<()> {
    tokio::runtime::Runtime::new()?.block_on(server::serve(data_dir))
}
