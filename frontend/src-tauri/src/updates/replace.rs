//! Puts the new app into the place of the old one.
//!
//! The updater of Tauri could do that too, but not safely: it moves the old app into a temporary folder, and then the new
//! one into its place. In between there is no app, and if the second step fails, the old one is deleted with that folder.
//! Here both change their places in one step. So there is always a whole app, whatever ends Tandem or the Mac.

use crate::data_place::{commands::in_own_group, files};
use crate::moved::{bundle, Place};
use anyhow::{bail, Context, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::TempDir;

const DRAG: &str = "Tandem cannot be replaced where it is now. Quit it, drag it into the folder Applications, and open it there. Then it can update itself.";

const NO_RIGHT: &str = "Your account may not replace Tandem. Download the new version from GitHub, and let an administrator of this Mac put it into the folder Applications.";

/// The app with this program, if it can be replaced where it is. Not on the disk image that it was downloaded in, nor where
/// macOS runs an app that was never moved out of its download. And only with the rights of the user: whoever asks for an
/// administrator gives his rights to files that any other program of this user can change until he has found the password.
pub fn place(program: &Path) -> Result<PathBuf, &'static str> {
    let app = Place::of(program).and_then(|place| bundle(place.program)).ok_or(DRAG)?;
    if is_read_only(app).unwrap_or(false) {
        return Err(DRAG);
    }
    // To move a folder, one has to be allowed to write into it too
    if app.parent().is_some_and(may_write) && may_write(app) { Ok(app.to_path_buf()) } else { Err(NO_RIGHT) }
}

fn may_write(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes()).is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0)
}

/// Whether nobody can write to the disk
fn is_read_only(path: &Path) -> Result<bool> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    let mut about = std::mem::MaybeUninit::<libc::statfs>::zeroed();
    if unsafe { libc::statfs(path.as_ptr(), about.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(unsafe { about.assume_init() }.f_flags & libc::MNT_RDONLY as u32 != 0)
}

/// What lies beside the app during an update. The name is hidden, and that of this app alone.
fn prefix(id: &str) -> String {
    format!(".{id}-update-")
}

/// What is left of earlier updates: the old app, or a new one that was not used
pub fn tidy_up(app: &Path, id: &str) {
    let Some(files) = app.parent().and_then(|folder| std::fs::read_dir(folder).ok()) else { return };
    for file in files.flatten().filter(|file| file.file_name().to_string_lossy().starts_with(&prefix(id))) {
        if let Err(e) = std::fs::remove_dir_all(file.path()) {
            log::warn!("The app from before the update is not deleted: {e}");
        }
    }
}

/// The version of macOS. Another program asks: an app that was made for an older macOS can get an older one as the answer
fn system() -> String {
    Command::new("/usr/bin/sw_vers").arg("-productVersion").output().map(|output| String::from_utf8_lossy(&output.stdout).into_owned()).unwrap_or_default()
}

/// To compare versions. "15.0" is the same as "15"
fn numbers(version: &str) -> Vec<u32> {
    let mut numbers: Vec<u32> = version.trim().split('.').map(|number| number.parse().unwrap_or(0)).collect();
    numbers.truncate(numbers.iter().rposition(|number| *number > 0).map_or(0, |last| last + 1));
    numbers
}

/// The new app, whole and on the disk
#[derive(Debug)]
pub struct New {
    folder: TempDir,
    app: PathBuf,
}

impl New {
    /// `archive` is what was signed. But the signature does not tell which version it is: an older one has a good one too.
    /// So the app itself is asked for its version, and whether it is this one at all.
    pub fn unpack(archive: &[u8], old: &Path, id: &str, version: &str) -> Result<Self> {
        // On the disk of the old app
        let folder = tempfile::Builder::new().prefix(&prefix(id)).tempdir_in(old.parent().context(DRAG)?)?;
        let mut tar = Command::new("/usr/bin/tar").args(["-xzf", "-", "-C"]).arg(folder.path()).stdin(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        // It ends early if the disk is full, and says so
        let written = tar.stdin.take().context("The archive was not read")?.write_all(archive);
        let output = tar.wait_with_output()?;
        if !output.status.success() {
            bail!("The new version was not unpacked. {}", String::from_utf8_lossy(&output.stderr).lines().next().unwrap_or_default());
        }
        written?;

        let names = std::fs::read_dir(folder.path())?.collect::<std::io::Result<Vec<_>>>()?;
        let app = names.iter().map(|file| file.path()).find(|path| path.extension().is_some_and(|extension| extension == "app")).context("There is no app in the file")?;
        let about = |key| crate::cli::text_in(&app.join("Contents/Info.plist"), key);
        if about("CFBundleIdentifier").as_deref() != Some(id) || about("CFBundleShortVersionString").as_deref() != Some(version) {
            bail!("The file is not version {version} of this app.");
        }
        // It would take the place of this one, and then macOS would not open it
        let system = numbers(&system());
        if let Some(wanted) = about("LSMinimumSystemVersion").filter(|wanted| !system.is_empty() && numbers(wanted) > system) {
            bail!("Version {version} needs macOS {wanted} or newer.");
        }
        // macOS would not open an app that is damaged
        let check = Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&app).output()?;
        if !check.status.success() {
            bail!("The new version is damaged. {}", String::from_utf8_lossy(&check.stderr).lines().next().unwrap_or_default());
        }
        files::sync_all(&app)?;
        Ok(Self { folder, app })
    }

    /// The old app stays beside the new one until the next start: it still runs. An error means that it is where it was.
    pub fn take_place(self, old: &Path) -> Result<()> {
        match files::swap(&self.app, old) {
            Ok(()) => {
                let _ = self.folder.keep();
                let _ = old.parent().map(files::sync_folder);
                Ok(())
            }
            Err(e) => match e.raw_os_error() {
                Some(libc::EACCES) => bail!(NO_RIGHT),
                Some(libc::EPERM) => bail!("macOS does not allow Tandem to replace itself. Allow it in System Settings > Privacy & Security > App Management, and try again."),
                Some(libc::ENOTSUP) => bail!("The disk with Tandem cannot do this. It needs the format APFS."),
                _ => Err(e).context("The new version did not get its place"),
            },
        }
    }
}

/// Waits for the end of the program $1, but not for ever, and then lets macOS open the app $2 with $3. It can take a moment
/// until macOS knows that the old one has ended.
const OPEN_AGAIN: &str = r#"
tries=300
while [ $tries -gt 0 ] && /bin/kill -0 "$1" 2>/dev/null; do /bin/sleep 0.2; tries=$((tries - 1)); done
"$3" "$2" || { /bin/sleep 2; "$3" "$2"; }
"#;

fn opener(pid: u32, app: &Path, open: &Path) -> Command {
    let mut command = in_own_group(Path::new("/bin/sh"));
    command.args(["-c", OPEN_AGAIN, "sh"]).arg(pid.to_string()).args([app, open]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

/// Opens the app again when this one has ended. Not with `request_restart` of Tauri: that starts the program as a part of
/// this one, which macOS would ask for the permissions then, and with the same arguments, so that after a start at login
/// nobody would see it. See also `in_own_group`.
pub fn open_again(app: &Path) {
    if let Err(e) = opener(std::process::id(), app, Path::new("/usr/bin/open")).spawn() {
        log::error!("Tandem does not open again by itself: {e}");
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::cli::text_in;
    use std::os::unix::fs::PermissionsExt;

    pub const ID: &str = "org.example.app";

    /// A signed app that does nothing. macOS has a program for that.
    pub fn app(folder: &Path, id: &str, version: &str) -> PathBuf {
        app_for("14.2", folder, id, version)
    }

    /// An app that needs this macOS
    fn app_for(system: &str, folder: &Path, id: &str, version: &str) -> PathBuf {
        let app = folder.join("Tandem.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::create_dir(app.join("Contents/Resources")).unwrap();
        std::fs::write(app.join("Contents/Resources/text.txt"), "signed").unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>meetily</string><key>CFBundleIdentifier</key><string>{id}</string>\
                 <key>CFBundlePackageType</key><string>APPL</string><key>CFBundleShortVersionString</key><string>{version}</string>\
                 <key>LSMinimumSystemVersion</key><string>{system}</string></dict></plist>"
            ),
        )
        .unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/meetily")).unwrap();
        let signed = Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(&app).output().unwrap();
        assert!(signed.status.success(), "{signed:?}");
        app
    }

    pub fn archive(app: &Path) -> Vec<u8> {
        let output = Command::new("/usr/bin/tar").args(["-czf", "-", "-C"]).arg(app.parent().unwrap()).arg(app.file_name().unwrap()).env("COPYFILE_DISABLE", "1").output().unwrap();
        assert!(output.status.success());
        output.stdout
    }

    /// The archive of an app like this
    fn packed(id: &str, version: &str) -> Vec<u8> {
        archive(&app(tempfile::tempdir().unwrap().path(), id, version))
    }

    pub fn version(app: &Path) -> Option<String> {
        text_in(&app.join("Contents/Info.plist"), "CFBundleShortVersionString")
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn the_new_app_takes_the_place_and_the_old_one_goes_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let old = app(dir.path(), ID, "0.8.0");
        let new = New::unpack(&packed(ID, "0.8.1"), &old, ID, "0.8.1").unwrap();
        assert_eq!(version(&old).as_deref(), Some("0.8.0"), "only the next step changes it");
        new.take_place(&old).unwrap();
        assert_eq!(version(&old).as_deref(), Some("0.8.1"));
        assert!(Command::new(old.join("Contents/MacOS/meetily")).status().unwrap().success());
        assert_eq!(std::fs::metadata(&old).unwrap().permissions().mode() & 0o777, 0o755);

        // The old one still runs, and something of another app is beside it
        let before = names(dir.path());
        assert!(before.len() == 2 && before[0].starts_with(".org.example.app-update-"), "{before:?}");
        std::fs::create_dir(dir.path().join(".org.example.other-update-1")).unwrap();
        tidy_up(&old, ID);
        assert_eq!(names(dir.path()), [".org.example.other-update-1", "Tandem.app"]);
    }

    #[test]
    fn what_does_not_fit_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let old = app(dir.path(), ID, "0.8.0");
        let good = packed(ID, "0.8.1");
        // A file of the new app was changed after it was signed
        let damaged = {
            let place = tempfile::tempdir().unwrap();
            let app = app(place.path(), ID, "0.8.1");
            std::fs::write(app.join("Contents/Resources/text.txt"), "changed").unwrap();
            archive(&app)
        };
        let for_later = archive(&app_for("99.0", tempfile::tempdir().unwrap().path(), ID, "0.8.1"));
        for (archive, says) in [
            (&for_later, "Version 0.8.1 needs macOS 99.0 or newer."),
            (&packed(ID, "0.7.0"), "not version 0.8.1"),
            (&packed("org.example.other", "0.8.1"), "not version 0.8.1 of this app"),
            (&damaged, "damaged"),
            (&good[..1000].to_vec(), "not unpacked"),
            (&b"nothing".to_vec(), "not unpacked"),
        ] {
            let error = New::unpack(archive, &old, ID, "0.8.1").err().unwrap_or_else(|| panic!("nobody says: {says}")).to_string();
            assert!(error.contains(says), "{error}");
            assert_eq!(names(dir.path()), ["Tandem.app"]);
        }
        // The old one is gone at the last moment
        let new = New::unpack(&good, &old, ID, "0.8.1").unwrap();
        let elsewhere = dir.path().join("Renamed.app");
        std::fs::rename(&old, &elsewhere).unwrap();
        assert!(new.take_place(&old).is_err());
        assert_eq!(names(dir.path()), ["Renamed.app"]);
        assert_eq!(version(&elsewhere).as_deref(), Some("0.8.0"));
    }

    #[test]
    fn an_app_is_not_replaced_where_the_user_may_not_write() {
        let dir = tempfile::tempdir().unwrap();
        let old = app(dir.path(), ID, "0.8.0");
        let program = old.join("Contents/MacOS/meetily");
        let new = New::unpack(&packed(ID, "0.8.1"), &old, ID, "0.8.1").unwrap();
        // The folder, or an app that belongs to somebody else
        for closed in [dir.path(), &old] {
            let allow = |mode| std::fs::set_permissions(closed, std::fs::Permissions::from_mode(mode)).unwrap();
            allow(0o555);
            let place = place(&program);
            allow(0o755);
            assert_eq!(place, Err(NO_RIGHT), "{}", closed.display());
        }
        assert_eq!(place(&program).as_deref(), Ok(old.as_path()));
        // It was closed after that
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
        let error = new.take_place(&old).unwrap_err().to_string();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!((error.as_str(), version(&old).as_deref()), (NO_RIGHT, Some("0.8.0")));
    }

    #[test]
    fn versions_of_macos_are_compared_as_numbers() {
        assert!(numbers(&system()) >= numbers("14.2"));
        assert!(numbers("15.0") == numbers("15") && numbers("15.10\n") > numbers("15.9") && numbers("26") > numbers("15.7.1"));
    }

    #[test]
    fn an_app_on_a_disk_image_is_not_replaced() {
        for program in ["/private/var/folders/x/AppTranslocation/1/d/Tandem.app/Contents/MacOS/meetily", "/Users/me/code/target/debug/meetily"] {
            assert_eq!(place(Path::new(program)), Err(DRAG));
        }
        // The disk with macOS itself is not one to write to either
        assert_eq!(place(Path::new("/System/Applications/Calculator.app/Contents/MacOS/Calculator")), Err(DRAG));
        let dir = tempfile::tempdir().unwrap();
        let app = app(dir.path(), ID, "0.8.0");
        assert_eq!(place(&app.join("Contents/MacOS/meetily")), Ok(app));
    }

    #[test]
    fn the_app_opens_again_when_the_old_one_has_ended() {
        let dir = tempfile::tempdir().unwrap();
        let (app, open, opened) = (dir.path().join("It's Tandem.app"), dir.path().join("open"), dir.path().join("opened"));
        // macOS does not open it the first time
        std::fs::write(&open, format!("#!/bin/sh\necho \"$1\" >> '{}'\n[ $(wc -l < '{0}') -gt 1 ]\n", opened.display())).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Runs until its input is closed
        let mut old = Command::new("/bin/cat").stdin(Stdio::piped()).spawn().unwrap();
        let mut opener = opener(old.id(), &app, &open).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!opened.exists() && opener.try_wait().unwrap().is_none());
        drop(old.stdin.take());
        old.wait().unwrap();
        assert!(opener.wait().unwrap().success());
        assert_eq!(std::fs::read_to_string(&opened).unwrap(), format!("{0}\n{0}\n", app.display()));
    }
}
