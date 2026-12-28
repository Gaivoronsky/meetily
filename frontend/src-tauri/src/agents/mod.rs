//! Answers to Claude Code by voice. When it finishes, asks something or needs a permission while the user is in
//! another program, a card appears, and what the user says goes back into the same session.
//!
//! Claude Code runs `meetily --agent-hook <data directory>` as a hook and waits for it. The hook talks to the app
//! through a socket and prints what the app answers. Without the app it ends at once, and Claude Code goes on as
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

use std::path::{Path, PathBuf};

/// First argument that starts the hook instead of the app.
pub const HOOK_FLAG: &str = "--agent-hook";

/// Never fails: Claude Code must not suffer from a hook that has a problem.
pub fn run_hook(data_dir: &Path) {
    #[cfg(unix)]
    hook::run(data_dir);
    #[cfg(not(unix))]
    let _ = data_dir;
}

#[cfg(target_os = "macos")]
pub use desk::{answer, begin_answer, set_shortcut, start};

#[cfg(not(target_os = "macos"))]
pub fn start(_app: &tauri::AppHandle) {}

/// With "~" for the home folder
fn short_path(path: &str) -> String {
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
