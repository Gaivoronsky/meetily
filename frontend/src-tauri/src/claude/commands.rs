//! Tauri commands of the Claude settings.

use super::access::Access;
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
    /// Adds the server to Claude Code when run in a terminal.
    claude_code_command: String,
}

fn data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| format!("Application data is unavailable: {}", e))
}

fn server_command(data_dir: &Path) -> Result<Vec<String>, String> {
    let program = std::env::current_exe().map_err(|e| format!("Failed to locate Meetily: {}", e))?;
    Ok(vec![
        program.to_string_lossy().into_owned(),
        SERVER_FLAG.to_string(),
        data_dir.to_string_lossy().into_owned(),
    ])
}

fn quoted(argument: &str) -> String {
    if cfg!(windows) {
        format!("\"{}\"", argument)
    } else {
        format!("'{}'", argument.replace('\'', r"'\''"))
    }
}

fn claude_code_command(server_command: &[String]) -> String {
    let command: Vec<String> = server_command.iter().map(|argument| quoted(argument)).collect();
    format!("claude mcp add --scope user meetily -- {}", command.join(" "))
}

#[command]
pub async fn get_claude_access<R: Runtime>(app: AppHandle<R>) -> Result<ClaudeAccess, String> {
    let data_dir = data_dir(&app)?;
    Ok(ClaudeAccess {
        access: Access::open(&data_dir).map_err(|e| format!("Failed to read the settings: {}", e))?,
        has_dictation: cfg!(target_os = "macos"),
        claude_code_command: claude_code_command(&server_command(&data_dir)?),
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
    let file = data_dir.join("Meetily.mcpb");
    extension::write(&file, &server_command(&data_dir)?)
        .map_err(|e| format!("Failed to prepare the connection: {}", e))?;
    tokio::task::spawn_blocking(move || open::that(&file))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Could not open Claude Desktop. Is it installed? ({})", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(windows))]
    fn the_claude_code_command_survives_spaces_and_quotes() {
        let command = ["/Applications/It's mine.app/meetily".to_string(), "--mcp".into(), "/Application Support/x".into()];
        assert_eq!(
            claude_code_command(&command),
            r"claude mcp add --scope user meetily -- '/Applications/It'\''s mine.app/meetily' '--mcp' '/Application Support/x'"
        );
    }
}
