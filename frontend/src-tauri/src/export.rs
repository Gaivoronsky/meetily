//! Meetings as Markdown files: saved where the user wants, or given to another program.

use std::path::{Path, PathBuf};
use tauri::{command, AppHandle, Runtime};

/// A name that every file system takes
pub(crate) fn file_name(title: &str) -> String {
    let clean: String = title.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = clean.trim_start_matches(['.', ' ']).chars().take(80).collect();
    format!("{}.md", if short.trim().is_empty() { "Meeting" } else { short.trim() })
}

/// Returns where it is, or nothing if the user has changed their mind.
#[command]
pub async fn save_meeting_file<R: Runtime>(app: AppHandle<R>, title: String, text: String) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (sender, chosen) = tokio::sync::oneshot::channel();
    app.dialog().file().set_file_name(file_name(&title)).add_filter("Markdown", &["md"]).save_file(move |path| {
        let _ = sender.send(path);
    });
    let Some(path) = chosen.await.ok().flatten() else { return Ok(None) };
    let path = path.into_path().map_err(|e| e.to_string())?;
    tokio::fs::write(&path, text).await.map_err(|e| e.to_string())?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Opens the sharing menu of macOS. The programs read the file later, so it stays until the next one or a restart.
#[command]
pub async fn share_meeting(title: String, text: String) -> Result<(), String> {
    let file = write_shared(&std::env::temp_dir().join("meetily-share"), &title, &text).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn share_file(path: *const std::ffi::c_char);
        }
        let path = std::ffi::CString::new(file.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        unsafe { share_file(path.as_ptr()) };
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    Err(format!("There is no sharing menu here. The file is at {}", file.display()))
}

fn write_shared(folder: &Path, title: &str, text: &str) -> std::io::Result<PathBuf> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    std::fs::create_dir_all(folder)?;
    let file = folder.join(file_name(title));
    std::fs::write(&file, text)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_becomes_a_file_name() {
        assert_eq!(file_name("Plan: Q1/Q2 \"draft\"\n"), "Plan Q1 Q2 draft.md");
        assert_eq!(file_name("../../etc/passwd"), "etc passwd.md");
        assert_eq!(file_name(" / "), "Meeting.md");
        assert_eq!(file_name(&"я".repeat(200)).chars().count(), 83);
    }

    #[test]
    fn only_the_last_shared_file_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("share");
        write_shared(&folder, "One", "1").unwrap();
        let file = write_shared(&folder, "Two", "2").unwrap();
        assert_eq!(std::fs::read_to_string(file).unwrap(), "2");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    }
}
