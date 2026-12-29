//! Tauri commands of the Claude settings.

use super::access::Access;
use super::connection::Connections;
use super::{extension, SERVER_FLAG};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{command, AppHandle, Manager, Runtime};

#[derive(Serialize)]
pub struct ClaudeAccess {
    #[serde(flatten)]
    access: Access,
    /// There is dictation only on macOS
    has_dictation: bool,
    #[serde(flatten)]
    connections: Connections,
}

fn data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| format!("Application data is unavailable: {}", e))
}

fn server_command(data_dir: &Path) -> Result<Vec<String>, String> {
    let program = std::env::current_exe().map_err(|e| format!("Failed to locate Tandem: {}", e))?;
    Ok(vec![
        program.to_string_lossy().into_owned(),
        SERVER_FLAG.to_string(),
        data_dir.to_string_lossy().into_owned(),
    ])
}

#[command]
pub async fn get_claude_access<R: Runtime>(app: AppHandle<R>) -> Result<ClaudeAccess, String> {
    let data_dir = data_dir(&app)?;
    Ok(ClaudeAccess {
        access: Access::open(&data_dir).map_err(|e| format!("Failed to read the settings: {}", e))?,
        has_dictation: cfg!(target_os = "macos"),
        connections: Connections::look(&data_dir, &server_command(&data_dir)?),
    })
}

#[command]
pub async fn set_claude_access<R: Runtime>(app: AppHandle<R>, access: Access) -> Result<(), String> {
    access.save(&data_dir(&app)?).map_err(|e| format!("Failed to save the setting: {}", e))
}

/// Open the connection file with Claude Desktop, which asks the user to install it.
#[command]
pub async fn connect_claude_desktop<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let data_dir = data_dir(&app)?;
    let file = extension::prepare(&data_dir, &server_command(&data_dir)?)
        .map_err(|e| format!("Failed to prepare the connection: {}", e))?;
    tokio::task::spawn_blocking(move || open::that(&file))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Could not open Claude Desktop. Is it installed? ({})", e))
}
