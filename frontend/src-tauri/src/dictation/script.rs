//! A script of the user that gets each finished dictation. There is none until the user has chosen it in a dialog of the
//! settings: no link, no command and no agent can do that. See docs/DICTATION.md#a-script-after-each-dictation

use super::cli::Line;
use super::history::Dictation;
use super::store;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{command, AppHandle, Manager, Runtime};
use tokio::io::AsyncWriteExt;

const FILE: &str = "dictation-script.json";
const LIMIT: Duration = Duration::from_secs(30);

/// Not a part of the settings, which the page saves as a whole: an old state of it would bring back what was removed.
#[derive(Serialize, Deserialize)]
struct Choice {
    path: PathBuf,
}

/// Why the last run has failed
static FAILURE: Mutex<Option<String>> = Mutex::new(None);

fn set_failure(failure: Option<String>) {
    *FAILURE.lock().unwrap_or_else(|e| e.into_inner()) = failure;
}

fn chosen(data_dir: &Path) -> Result<Option<PathBuf>> {
    Ok(store::load::<Choice>(&data_dir.join(FILE))?.map(|choice| choice.path))
}

fn choose(data_dir: &Path, path: &Path) -> Result<()> {
    // Without links, so that the settings show what really runs
    let path = std::fs::canonicalize(path)?;
    check(&path)?;
    store::save(&data_dir.join(FILE), &Choice { path })
}

fn forget(data_dir: &Path) -> Result<()> {
    match std::fs::remove_file(data_dir.join(FILE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Whoever can change the script gets every dictation and acts as this user. So nobody else may be able to, neither
/// the file nor a folder above it.
#[cfg(unix)]
fn check(path: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    if std::fs::canonicalize(path).context("The script is gone")? != path {
        bail!("There is a link at the place of the script now. Choose it again.");
    }
    let about = std::fs::metadata(path)?;
    if !about.is_file() || about.mode() & 0o111 == 0 {
        bail!("This file is not a program. If it is a script, allow it to run: chmod +x");
    }
    match changeable_by_others(path)? {
        Some(place) => bail!(refusal(place)),
        None => Ok(()),
    }
}

/// The file itself, or the first folder above it, in which other users can put something else in its place
#[cfg(unix)]
pub(crate) fn changeable_by_others(path: &Path) -> std::io::Result<Option<&Path>> {
    use std::os::unix::fs::MetadataExt;
    let user = unsafe { libc::getuid() };
    for place in path.ancestors() {
        let about = std::fs::symlink_metadata(place)?;
        // In a folder such as /tmp everybody can add files, but not replace those of others
        let is_shared = about.is_dir() && about.mode() & 0o1000 != 0;
        let is_open = about.mode() & 0o022 != 0 && !is_shared;
        if is_open || ![0, user].contains(&about.uid()) || lets_others(place, user, &CHANGES) || ignores_owners(place) {
            return Ok(Some(place));
        }
    }
    Ok(None)
}

/// `meetily doctor` says it too, which can be shown to others. So the name of the user is not in it.
#[cfg(unix)]
fn refusal(place: &Path) -> String {
    let place = crate::agents::short_path(&place.to_string_lossy());
    format!("Other users of this Mac can change {place}. Put the script into a folder of your own.")
}

/// Disks from outside usually do. There macOS tells every user that all files are their own.
#[cfg(target_os = "macos")]
pub(crate) fn ignores_owners(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return true };
    let mut disk: libc::statfs = unsafe { std::mem::zeroed() };
    let is_known = unsafe { libc::statfs(path.as_ptr(), &mut disk) } == 0;
    !is_known || disk.f_flags & libc::MNT_IGNORE_OWNERSHIP as u32 != 0
}

#[cfg(all(unix, not(target_os = "macos")))]
fn ignores_owners(_path: &Path) -> bool {
    false
}

#[cfg(not(unix))]
fn check(_path: &Path) -> Result<()> {
    bail!("This needs macOS")
}

/// The rights of an access list that change something
const CHANGES: [&str; 6] = ["write", "append", "delete", "delete_child", "writesecurity", "chown"];

/// By the access list, which macOS has besides the usual permissions
#[cfg(target_os = "macos")]
pub(crate) fn lets_others(path: &Path, user: u32, rights: &[&str]) -> bool {
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::os::unix::ffi::OsStrExt;
    extern "C" {
        fn acl_get_file(path: *const c_char, kind: c_int) -> *mut c_void;
        fn acl_to_text(list: *mut c_void, length: *mut libc::ssize_t) -> *mut c_char;
        fn acl_free(object: *mut c_void) -> c_int;
    }
    const EXTENDED: c_int = 0x100;
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else { return true };
    let list = unsafe { acl_get_file(path.as_ptr(), EXTENDED) };
    if list.is_null() {
        return false;
    }
    let text = unsafe { acl_to_text(list, std::ptr::null_mut()) };
    let is_open = text.is_null() || gives_access(&unsafe { CStr::from_ptr(text) }.to_string_lossy(), user, rights);
    unsafe {
        if !text.is_null() {
            acl_free(text.cast());
        }
        acl_free(list);
    }
    is_open
}

#[cfg(all(unix, not(target_os = "macos")))]
fn lets_others(_path: &Path, _user: u32, _rights: &[&str]) -> bool {
    false
}

/// Of lines such as "group:ABCDEFAB-CDEF-ABCD-EFAB-CDEF0000000C:everyone:12:allow,file_inherit:read,write"
fn gives_access(list: &str, user: u32, wanted: &[&str]) -> bool {
    let own = user.to_string();
    list.lines().any(|line| {
        let mut parts = line.rsplitn(4, ':');
        let (Some(rights), Some(tag), Some(id), Some(who)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return false };
        let is_own = who.starts_with("user:") && id == own;
        !is_own && tag.split(',').any(|word| word == "allow") && rights.split(',').any(|right| wanted.contains(&right))
    })
}

/// Call it when the text is where it belongs. Nothing waits for the script.
pub fn start(app: &AppHandle, dictation: Dictation) {
    /// One after another, so that a script can add them to a file
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let Ok(data_dir) = app.path().app_data_dir() else { return };
    tauri::async_runtime::spawn(async move {
        let _one = ONE.lock().await;
        let ended = match chosen(&data_dir) {
            Ok(None) => return,
            Ok(Some(path)) => run(&path, dictation, LIMIT).await,
            Err(e) => Err(e),
        };
        if let Err(e) = &ended {
            log::error!("The script after a dictation has failed: {:#}", e);
        }
        set_failure(ended.err().map(|e| format!("{e:#}")));
    });
}

/// The dictation goes to the input, as from `meetily read --json`: arguments can be seen by every program, and a shell
/// would read them.
async fn run(path: &Path, dictation: Dictation, limit: Duration) -> Result<()> {
    check(path)?;
    let mut input = serde_json::to_vec(&Line::new(dictation))?;
    input.push(b'\n');
    let mut command = tokio::process::Command::new(path);
    command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).current_dir(dirs::home_dir().context("There is no home folder")?);
    // What it starts ends with it
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().context("It did not start")?;
    let group = child.id();
    let mut stdin = child.stdin.take().context("It has no input")?;
    let ended = tokio::time::timeout(limit, async {
        // It may not want to read all of it
        let _ = stdin.write_all(&input).await;
        drop(stdin);
        child.wait().await
    });
    let Ok(ended) = ended.await else {
        #[cfg(unix)]
        if let Some(group) = group {
            unsafe { libc::killpg(group as i32, libc::SIGKILL) };
        }
        let _ = child.kill().await;
        bail!("It was stopped after {} seconds", limit.as_secs());
    };
    let ended = ended?;
    if !ended.success() {
        bail!("It ended with an error ({ended})");
    }
    Ok(())
}

#[derive(Serialize)]
pub struct Status {
    /// As a whole. `None`: nothing runs
    path: Option<String>,
    /// Why it cannot run, or why its last run has failed
    problem: Option<String>,
}

fn status(data_dir: &Path) -> Status {
    let path = match chosen(data_dir) {
        Ok(path) => path,
        Err(e) => return Status { path: None, problem: Some(format!("{e:#}")) },
    };
    let failure = || FAILURE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let problem = path.as_deref().and_then(|path| check(path).err().map(|e| format!("{e:#}")).or_else(failure));
    Status { path: path.map(|path| path.to_string_lossy().into_owned()), problem }
}

/// In words, for the command line
pub fn describe(data_dir: &Path) -> String {
    match status(data_dir) {
        Status { problem: Some(problem), .. } => format!("! {problem}"),
        Status { path: Some(_), .. } => "gets each dictation".into(),
        _ => "none".into(),
    }
}

fn data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

#[command]
pub async fn get_dictation_script<R: Runtime>(app: AppHandle<R>) -> Result<Status, String> {
    Ok(status(&data_dir(&app)?))
}

/// Asks for the file. No command takes its path.
#[command]
pub async fn choose_dictation_script<R: Runtime>(app: AppHandle<R>) -> Result<Status, String> {
    use tauri_plugin_dialog::DialogExt;
    let data_dir = data_dir(&app)?;
    let (sender, chosen) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_file(move |path| {
        let _ = sender.send(path);
    });
    if let Some(path) = chosen.await.ok().flatten() {
        choose(&data_dir, &path.into_path().map_err(|e| e.to_string())?).map_err(|e| format!("{e:#}"))?;
        set_failure(None);
    }
    Ok(status(&data_dir))
}

#[command]
pub async fn forget_dictation_script<R: Runtime>(app: AppHandle<R>) -> Result<Status, String> {
    let data_dir = data_dir(&app)?;
    forget(&data_dir).map_err(|e| format!("{e:#}"))?;
    set_failure(None);
    Ok(status(&data_dir))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    /// A script in a folder without links in its path
    fn script(text: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = fs::canonicalize(dir.path()).unwrap().join("it's; $(mine).sh");
        fs::write(&path, format!("#!/bin/sh\ncd \"$(dirname \"$0\")\"\n{text}\n")).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o700)).unwrap();
        (dir, path)
    }

    fn dictation() -> Dictation {
        Dictation {
            id: "one".into(),
            raw_text: "uh \"hello\" $(touch bad); `touch bad`\nthere".into(),
            result: Some("Hello there.".into()),
            prompt: Some("Copied text: a password".into()),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn the_script_gets_the_dictation_on_its_input() {
        let (dir, path) = script("cat > got.json; echo $# > count");
        run(&path, dictation(), LIMIT).await.unwrap();
        let got = fs::read_to_string(dir.path().join("got.json")).unwrap();
        let json: serde_json::Value = serde_json::from_str(&got).unwrap();
        assert_eq!((json["result"].as_str(), json["raw_text"].as_str()), (Some("Hello there."), Some(dictation().raw_text.as_str())));
        // One line, nothing in the arguments, and not what was copied
        assert!(got.ends_with('\n') && got.lines().count() == 1 && !got.contains("password"), "{got}");
        assert_eq!(fs::read_to_string(dir.path().join("count")).unwrap().trim(), "0");
        assert!(!dir.path().join("bad").exists());
    }

    #[tokio::test]
    async fn a_script_that_does_not_end_is_stopped_with_what_it_started() {
        let (dir, path) = script("(sleep 2; touch late) & sleep 60");
        let begun = Instant::now();
        // It reads nothing either, and this is more than a pipe holds
        let long = Dictation { raw_text: "a".repeat(1_000_000), ..dictation() };
        let error = run(&path, long, Duration::from_millis(500)).await.unwrap_err().to_string();
        assert!(error.contains("stopped") && begun.elapsed() < Duration::from_secs(2), "{error}");
        tokio::time::sleep(Duration::from_millis(2200)).await;
        assert!(!dir.path().join("late").exists());
    }

    #[tokio::test]
    async fn a_failure_is_told() {
        let (_dir, path) = script("exit 3");
        assert!(run(&path, dictation(), LIMIT).await.unwrap_err().to_string().contains('3'));
        // It wants no input, which is no failure
        let (_dir, path) = script("exit 0");
        run(&path, Dictation { raw_text: "a".repeat(1_000_000), ..dictation() }, LIMIT).await.unwrap();
    }

    #[test]
    fn a_script_that_others_can_change_is_refused() {
        let (dir, path) = script("true");
        let data = tempfile::tempdir().unwrap();
        choose(data.path(), &path).unwrap();
        assert_eq!(chosen(data.path()).unwrap(), Some(path.clone()));
        let folder = path.parent().unwrap();
        for (place, mode, usual) in [(path.as_path(), 0o720, 0o700), (&path, 0o702, 0o700), (folder, 0o770, 0o700), (folder, 0o777, 0o700)] {
            fs::set_permissions(place, Permissions::from_mode(mode)).unwrap();
            assert!(check(&path).unwrap_err().to_string().contains("Other users"), "{mode:o}");
            assert!(choose(data.path(), &path).is_err() && status(data.path()).problem.is_some());
            fs::set_permissions(place, Permissions::from_mode(usual)).unwrap();
        }
        // Everybody can add files there, but only the owner can change this one
        fs::set_permissions(folder, Permissions::from_mode(0o1777)).unwrap();
        check(&path).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o600)).unwrap();
        assert!(check(&path).unwrap_err().to_string().contains("chmod +x"));
        assert!(check(folder).is_err() && check(&dir.path().join("none")).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn access_lists_count_too() {
        let (_dir, path) = script("true");
        let change = |rule: &str| {
            assert!(std::process::Command::new("/bin/chmod").args(["-N"]).arg(&path).status().unwrap().success());
            assert!(std::process::Command::new("/bin/chmod").args(["+a", rule]).arg(&path).status().unwrap().success());
            check(&path).is_ok()
        };
        assert!(change("everyone deny delete") && change("everyone allow read,execute"));
        assert!(!change("everyone allow write") && !change("group:staff allow append") && !change("everyone allow writesecurity"));
        // As file sharing gives it to the owner of a folder
        let own = |id: u32| gives_access("!#acl 1\nuser:A-B:me:501:allow,file_inherit:read,write\n", id, &CHANGES);
        assert!(!own(501) && own(502));
    }

    #[test]
    fn a_refusal_does_not_name_the_user() {
        let home = dirs::home_dir().unwrap();
        assert!(refusal(&home.join("Scripts")).contains("can change ~/Scripts."));
        assert!(refusal(Path::new("/opt/homebrew/bin")).contains("can change /opt/homebrew/bin."));
    }

    /// One that does ignore them has to be tried by hand: a test cannot mount it unseen.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_own_disk_knows_its_owners() {
        let (dir, _path) = script("true");
        assert!(!ignores_owners(dir.path()) && !ignores_owners(Path::new("/")));
        assert!(ignores_owners(&dir.path().join("none")));
    }

    #[test]
    fn a_link_in_its_place_is_not_followed() {
        let (_dir, path) = script("true");
        let (_other_dir, other) = script("true");
        let data = tempfile::tempdir().unwrap();
        let link = path.with_file_name("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        // The settings show what is behind it
        choose(data.path(), &link).unwrap();
        assert_eq!(status(data.path()).path.as_deref(), path.to_str());
        fs::remove_file(&path).unwrap();
        assert!(describe(data.path()).starts_with("! The script is gone"));
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(status(data.path()).problem.unwrap().contains("link"));
    }

    #[test]
    fn nothing_runs_until_it_is_chosen() {
        let data = tempfile::tempdir().unwrap();
        assert!(chosen(data.path()).unwrap().is_none());
        assert_eq!(describe(data.path()), "none");
        // The page sends all settings at once. A path among them is not taken.
        let settings: super::super::settings::Settings = serde_json::from_str(r#"{ "script": "/bin/sh", "path": "/bin/sh" }"#).unwrap();
        settings.save(data.path()).unwrap();
        assert!(chosen(data.path()).unwrap().is_none());
        let (_dir, path) = script("true");
        choose(data.path(), &path).unwrap();
        forget(data.path()).unwrap();
        forget(data.path()).unwrap();
        assert!(chosen(data.path()).unwrap().is_none());
    }
}
