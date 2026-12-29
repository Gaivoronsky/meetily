//! Answers to coding agents by voice. When one finishes, asks something or needs a permission while the user is in
//! another program, a card appears, and what the user says goes back into the same session.
//!
//! The agent runs `meetily --agent-hook <data directory> <agent>` as a hook and waits for it. The hook talks to the
//! app through a socket and prints what the app answers. Without the app it ends at once, and the agent goes on as
//! if there was no hook. Design: docs/AGENTS_BY_VOICE.md

#[cfg(target_os = "macos")]
mod card;
pub mod commands;
#[cfg(target_os = "macos")]
mod desk;
#[cfg(unix)]
mod hook;
mod install;
mod request;
pub(crate) mod silence;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// First argument that starts the hook instead of the app.
pub const HOOK_FLAG: &str = "--agent-hook";

/// The programs that can be answered, and one that only tells something
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Agent {
    #[default]
    ClaudeCode,
    Codex,
    Cursor,
    Grok,
    #[serde(rename = "opencode")]
    OpenCode,
    Pi,
    #[serde(rename = "deepseek")]
    DeepSeek,
}

impl Agent {
    pub const ALL: [Self; 7] = [Self::ClaudeCode, Self::Codex, Self::Cursor, Self::Grok, Self::OpenCode, Self::Pi, Self::DeepSeek];

    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::Grok => "Grok",
            Self::OpenCode => "OpenCode",
            Self::Pi => "Pi",
            Self::DeepSeek => "DeepSeek Harness",
        }
    }

    /// As in the arguments of the hook
    pub fn id(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::Grok => "grok",
            Self::OpenCode => "opencode",
            Self::Pi => "pi",
            Self::DeepSeek => "deepseek",
        }
    }

    pub fn find(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|agent| agent.id() == id)
    }
}

/// Never fails: an agent must not suffer from a hook that has a problem. The first hooks had no name of an agent.
pub fn run_hook(data_dir: &Path, agent: Option<&str>) {
    let Some(agent) = agent.map_or(Some(Agent::ClaudeCode), Agent::find) else { return };
    #[cfg(unix)]
    hook::run(data_dir, agent);
    #[cfg(not(unix))]
    let _ = (data_dir, agent);
}

#[cfg(target_os = "macos")]
pub use desk::{answer, begin_answer, set_shortcut, start};

#[cfg(not(target_os = "macos"))]
pub fn start(_app: &tauri::AppHandle) {}

/// With "~" for the home folder
pub(crate) fn short_path(path: &str) -> String {
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned()).filter(|home| home.len() > 1);
    match home.and_then(|home| path.strip_prefix(&home).filter(|rest| rest.is_empty() || rest.starts_with('/')).map(str::to_string)) {
        Some(rest) => format!("~{rest}"),
        None => path.to_string(),
    }
}

/// In the folder for temporary files of this user, which nobody else can open. The path of a socket must be short.
fn socket_path(data_dir: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(data_dir.to_string_lossy().as_bytes());
    let name = format!("meetily-agents-{:02x}{:02x}{:02x}{:02x}.sock", hash[0], hash[1], hash[2], hash[3]);
    user_temp_dir().join(name)
}

/// The same for the app and for a hook, whose environment comes from a terminal
fn user_temp_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        let mut buffer = [0u8; 1024];
        // Returns the length with the zero at the end
        let length = unsafe { libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, buffer.as_mut_ptr().cast(), buffer.len()) };
        if length > 1 && length <= buffer.len() {
            use std::os::unix::ffi::OsStrExt;
            return PathBuf::from(std::ffi::OsStr::from_bytes(&buffer[..length - 1]));
        }
    }
    std::env::temp_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_has_one_name_for_programs() {
        for agent in Agent::ALL {
            assert_eq!(serde_json::to_value(agent).unwrap(), agent.id());
            assert_eq!(Agent::find(agent.id()), Some(agent));
        }
        assert_eq!(Agent::find("somebody"), None);
    }
}
