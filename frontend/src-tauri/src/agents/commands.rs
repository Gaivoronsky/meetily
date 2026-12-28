//! Tauri commands for the answers to coding agents.

use super::{install, Agent};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{command, AppHandle, Manager, Runtime};

#[derive(Serialize)]
pub struct AgentStatus {
    id: Agent,
    name: &'static str,
    /// It is on this computer
    found: bool,
    connected: bool,
    /// The settings that are changed
    file: String,
    /// Why the settings cannot be used
    problem: Option<String>,
}

fn places<R: Runtime>(app: &AppHandle<R>, agent: Agent) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let file = install::settings_file(agent).ok_or("There is no home folder.")?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok((file, program, data_dir))
}

/// Empty where there is no card
#[command]
pub async fn get_agent_status<R: Runtime>(app: AppHandle<R>) -> Result<Vec<AgentStatus>, String> {
    let mut found = Vec::new();
    for agent in Agent::ALL.into_iter().filter(|_| cfg!(target_os = "macos")) {
        let (file, program, data_dir) = places(&app, agent)?;
        let connected = install::is_installed(agent, &file, &program, &data_dir);
        found.push(AgentStatus {
            id: agent,
            name: agent.name(),
            found: match agent {
                Agent::ClaudeCode => crate::summary::claude_code::find_program().is_some(),
                // They make this folder at their first start
                Agent::Codex | Agent::Cursor => file.parent().is_some_and(|folder| folder.is_dir()),
            },
            connected: *connected.as_ref().unwrap_or(&false),
            file: super::short_path(&file.to_string_lossy()),
            problem: connected.err().map(|e| format!("{:#}", e)),
        });
    }
    Ok(found)
}

/// Changes the settings of the agent, only when the user switches it.
#[command]
pub async fn set_agent_connected<R: Runtime>(app: AppHandle<R>, agent: Agent, connected: bool) -> Result<(), String> {
    let (file, program, data_dir) = places(&app, agent)?;
    if connected { install::install(agent, &file, &program, &data_dir) } else { install::uninstall(&file, &data_dir) }
        .map_err(|e| format!("{:#}", e))
}
