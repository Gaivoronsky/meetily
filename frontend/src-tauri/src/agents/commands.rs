//! Tauri commands for the answers to coding agents.

use super::install::{self, Installed};
use super::{silence, Agent};
use crate::summary::claude_code;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{command, AppHandle, Manager, Runtime};

#[derive(Serialize)]
pub struct AgentStatus {
    id: Agent,
    name: &'static str,
    /// It is on this computer
    found: bool,
    connected: bool,
    /// The hooks are from another version of Tandem, and something is missing
    outdated: bool,
    /// The settings that are changed
    file: String,
    /// Why the settings cannot be used
    problem: Option<String>,
}

fn data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

/// The settings of the agent, and the program of Tandem
fn places(agent: Agent, data_dir: &Path) -> Result<(PathBuf, PathBuf), String> {
    let file = install::settings_file(agent, data_dir).ok_or("There is no home folder.")?;
    Ok((file, std::env::current_exe().map_err(|e| e.to_string())?))
}

/// In words, for the command line
pub fn states(data_dir: &Path) -> Vec<(&'static str, String)> {
    let state = |agent: Agent| {
        let (file, program) = places(agent, data_dir)?;
        install::installed(agent, &file, &program, data_dir).map_err(|e| format!("{:#}", e))
    };
    let in_words = |agent: Agent| match state(agent) {
        Ok(Installed::Yes) => "is connected".to_string(),
        Ok(Installed::Partly) => "is connected, but some hooks are missing".to_string(),
        Ok(Installed::No) => "is not connected".to_string(),
        Err(e) => format!("! {e}"),
    };
    Agent::ALL.into_iter().map(|agent| (agent.name(), in_words(agent))).collect()
}

/// See `install::repair`. An agent that is not there has no file, and one whose file cannot be read is left alone.
pub fn repair(data_dir: &Path) {
    for agent in Agent::ALL {
        let repaired = places(agent, data_dir).and_then(|(file, program)| install::repair(agent, &file, &program, data_dir).map_err(|e| format!("{:#}", e)));
        match repaired {
            Ok(true) => log::info!("The hooks of {} lead to the app again", agent.name()),
            Ok(false) => {}
            Err(e) => log::warn!("The hooks of {} were not looked after: {e}", agent.name()),
        }
    }
}

/// Empty where there is no card
#[command]
pub async fn get_agent_status<R: Runtime>(app: AppHandle<R>) -> Result<Vec<AgentStatus>, String> {
    let data_dir = data_dir(&app)?;
    let mut found = Vec::new();
    for agent in Agent::ALL.into_iter().filter(|_| cfg!(target_os = "macos")) {
        let (file, program) = places(agent, &data_dir)?;
        let installed = install::installed(agent, &file, &program, &data_dir);
        found.push(AgentStatus {
            id: agent,
            name: agent.name(),
            found: match agent {
                Agent::ClaudeCode => claude_code::find_program().is_some(),
                // The others make their folder at the first start
                _ => install::folder(agent).is_some_and(|folder| folder.is_dir()),
            },
            connected: installed.as_ref().is_ok_and(|installed| *installed != Installed::No),
            outdated: installed.as_ref().is_ok_and(|installed| *installed == Installed::Partly),
            file: super::short_path(&file.to_string_lossy()),
            problem: installed.err().map(|e| format!("{:#}", e)),
        });
    }
    Ok(found)
}

/// Changes the settings of the agent, only when the user switches it.
#[command]
pub async fn set_agent_connected<R: Runtime>(app: AppHandle<R>, agent: Agent, connected: bool) -> Result<(), String> {
    let data_dir = data_dir(&app)?;
    let (file, program) = places(agent, &data_dir)?;
    if !connected {
        return install::uninstall(agent, &file, &data_dir).map_err(|e| format!("{:#}", e));
    }
    let knows_failures = agent != Agent::ClaudeCode || claude_code::version().await.is_some_and(|version| knows_failures(&version));
    install::install(agent, &file, &program, &data_dir, knows_failures).map_err(|e| format!("{:#}", e))
}

/// Claude Code has the hook `StopFailure` since 2.1.78
fn knows_failures(version: &str) -> bool {
    let numbers: Vec<u32> = version.split('.').map_while(|number| number.parse().ok()).collect();
    numbers.len() == 3 && numbers >= vec![2, 1, 78]
}

#[derive(Serialize)]
pub struct SilentProject {
    path: String,
    /// With "~" for the home folder
    name: String,
}

/// The projects whose agents show no card
#[command]
pub async fn get_silent_projects<R: Runtime>(app: AppHandle<R>) -> Result<Vec<SilentProject>, String> {
    let projects = silence::projects(&data_dir(&app)?).map_err(|e| format!("{:#}", e))?;
    Ok(projects.into_iter().map(|path| SilentProject { name: super::short_path(&path), path }).collect())
}

/// Its agents show their cards again.
#[command]
pub async fn end_silence_of_project<R: Runtime>(app: AppHandle<R>, path: String) -> Result<(), String> {
    silence::set(&data_dir(&app)?, &path, false).map_err(|e| format!("{:#}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_claude_code_gets_no_hook_that_it_does_not_know() {
        assert!(knows_failures("2.1.78") && knows_failures("2.2.0") && knows_failures("10.0.1"));
        assert!(!knows_failures("2.1.77") && !knows_failures("1.9.100") && !knows_failures("") && !knows_failures("2.1"));
    }
}
