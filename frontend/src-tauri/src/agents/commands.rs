//! Tauri commands for the answers to Claude Code.

use super::install;
use serde::Serialize;
use tauri::{command, AppHandle, Manager, Runtime};

#[derive(Serialize)]
pub struct AgentStatus {
    supported: bool,
    /// Claude Code is on this computer
    found: bool,
    connected: bool,
    /// The settings that are changed
    file: String,
    /// Why the settings of Claude Code cannot be used
    problem: Option<String>,
}

fn places<R: Runtime>(app: &AppHandle<R>) -> Result<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf), String> {
    let file = install::settings_file().ok_or("There is no home folder.")?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok((file, program, data_dir))
}

#[command]
pub async fn get_agent_status<R: Runtime>(app: AppHandle<R>) -> Result<AgentStatus, String> {
    let (file, program, data_dir) = places(&app)?;
    let connected = install::is_installed(&file, &program, &data_dir);
    Ok(AgentStatus {
        supported: cfg!(target_os = "macos"),
        found: crate::summary::claude_code::find_program().is_some(),
        connected: *connected.as_ref().unwrap_or(&false),
        file: super::short_path(&file.to_string_lossy()),
        problem: connected.err().map(|e| format!("{:#}", e)),
    })
}

/// Changes the settings of Claude Code, only when the user switches it.
#[command]
pub async fn set_agent_connected<R: Runtime>(app: AppHandle<R>, connected: bool) -> Result<(), String> {
    let (file, program, data_dir) = places(&app)?;
    if connected { install::install(&file, &program, &data_dir) } else { install::uninstall(&file, &data_dir) }
        .map_err(|e| format!("{:#}", e))
}
