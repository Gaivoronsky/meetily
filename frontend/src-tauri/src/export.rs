//! Meetings as Markdown files: saved where the user wants, or given to another program.

use std::path::{Path, PathBuf};
use std::time::Duration;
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
    let _awake = crate::audio::awake::Awake::without_nap("Saving a file");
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
    let file = write_shared(&std::env::temp_dir().join("tandem-share"), &title, &text).map_err(|e| e.to_string())?;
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

/// The page has begun a drag, and goes on with this file. Nobody tells when the program that gets it has read it, so it
/// stays for a day.
#[command]
pub async fn drag_meeting(title: String, text: String) -> Result<(), String> {
    // lib/dragOut.ts knows the name of the folder
    let file = write_kept(&std::env::temp_dir().join("tandem-drag"), &title, &text).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn drag_file(path: *const std::ffi::c_char);
        }
        let path = std::ffi::CString::new(file.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        unsafe { drag_file(path.as_ptr()) };
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    Err(format!("It cannot be dragged here. The file is at {}", file.display()))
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

/// Opens it in a program that the user has chosen
#[command]
pub async fn open_meeting_in(title: String, text: String, program: String) -> Result<(), String> {
    let file = write_opened(&std::env::temp_dir().join("tandem-open"), &title, &text).map_err(|e| e.to_string())?;
    let status = tokio::process::Command::new("/usr/bin/open").args(["-b", &program]).arg(file).status().await.map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err("The program did not open.".to_string()) }
}

/// An opened file can be on the screen for so long
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// Each file has a folder of its own, so the ones before stay.
fn write_kept(folder: &Path, title: &str, text: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    for entry in std::fs::read_dir(folder)?.flatten() {
        let age = entry.metadata().and_then(|about| about.modified()).ok().and_then(|time| time.elapsed().ok());
        if age.is_some_and(|age| age > KEPT) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let file = tempfile::Builder::new().prefix("meeting-").tempdir_in(folder)?.keep().join(file_name(title));
    std::fs::write(&file, text)?;
    Ok(file)
}

/// It cannot be changed: otherwise somebody could write into a file that goes away again.
fn write_opened(folder: &Path, title: &str, text: &str) -> std::io::Result<PathBuf> {
    let file = write_kept(folder, title, text)?;
    let mut permissions = std::fs::metadata(&file)?.permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions)?;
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
    fn an_opened_meeting_stays_for_a_day_and_cannot_be_changed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("open");
        let first = write_opened(&folder, "Weekly", "1").unwrap();
        // Another meeting of the same name
        let second = write_opened(&folder, "Weekly", "2").unwrap();
        assert_eq!([&first, &second].map(|file| std::fs::read_to_string(file).unwrap()), ["1", "2"]);
        assert!(second.ends_with("Weekly.md") && std::fs::metadata(&second).unwrap().permissions().readonly());
        let yesterday = std::time::SystemTime::now() - KEPT - Duration::from_secs(1);
        std::fs::File::open(first.parent().unwrap()).unwrap().set_modified(yesterday).unwrap();
        let third = write_opened(&folder, "Retro", "3").unwrap();
        assert!(!first.exists() && second.exists() && third.exists());
    }

    #[test]
    fn a_dragged_meeting_can_be_changed_where_it_is_dropped_and_the_one_before_stays() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("drag");
        let first = write_kept(&folder, "Weekly", "1").unwrap();
        let second = write_kept(&folder, "Weekly", "2").unwrap();
        assert_eq!([&first, &second].map(|file| std::fs::read_to_string(file).unwrap()), ["1", "2"]);
        // The Finder copies the permissions too
        assert!(!std::fs::metadata(&second).unwrap().permissions().readonly());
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
