//! Which folders can have the data, and why not the others

use super::database::{self, Rows};
use super::files::{in_words, is_free};
use super::{Usual, DATABASE};
use crate::dictation::script;
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// The folder of the data in the one that the user chooses
const NAME: &str = "Tandem";
/// The same from before the app was called Tandem. It is only used if it has data already.
const OLD_NAME: &str = "Meetily";
/// The disk must have room for new meetings too
const RESERVE: u64 = 500_000_000;

#[derive(Debug, PartialEq)]
pub struct Target {
    pub folder: PathBuf,
    /// There are data of Tandem already
    pub found: Option<Rows>,
}

/// What it means if the user chooses this folder. An error is the reason why it cannot be.
pub fn find(usual: &Usual, chosen: &Path, home: &Path) -> Result<Target> {
    let chosen = std::fs::canonicalize(chosen).context("The folder is not there")?;
    let current = std::fs::canonicalize(&usual.0).context("The data is not there")?;
    // The user can also choose the folder of the data itself
    let is_it = chosen.join(DATABASE).exists() || ([NAME, OLD_NAME].iter().any(|name| chosen.ends_with(name)) && is_free(&chosen));
    let folder = if is_it { chosen.clone() } else { folder_in(&chosen) };
    // It can be a link itself, also one to the data
    let folder = std::fs::canonicalize(&folder).unwrap_or(folder);
    if folder == current {
        bail!("The data is in this folder already.");
    }
    // Where the data would really be
    let place = if folder.is_dir() { &folder } else { &chosen };
    if place.starts_with(&current) {
        bail!("This folder is a part of the data itself. Choose one outside of it.");
    }
    if let Some(name) = synchronised_by(place, home) {
        bail!("This folder is synchronised by {name}. That copies the database while Tandem writes into it, and damages it. Choose a folder that stays on this Mac.");
    }
    if place.components().any(|part| part.as_os_str() == ".Trash" || part.as_os_str() == ".Trashes") {
        bail!("This folder is in the Trash.");
    }
    check_disk(place)?;
    tempfile::tempfile_in(&chosen).context("Tandem cannot write to this folder")?;

    let found = if folder.join(DATABASE).exists() && !is_free(&folder) {
        if is_of_other_app(usual, &folder) {
            bail!("This is the data of another app on this Mac, which could not read it any more after that. Quit that app, copy the folder in the Finder, and choose the copy.");
        }
        Some(database::read_known(&folder).with_context(|| format!("There are data of Tandem in {}, but they cannot be used", folder.display()))?)
    } else if std::fs::symlink_metadata(&folder).is_ok() && !is_free(&folder) {
        bail!("There is already a folder “{NAME}” with other files in it. Choose another place.");
    } else if folder.parent() == usual.0.parent().and_then(|folder| std::fs::canonicalize(folder).ok()).as_deref() {
        bail!("macOS keeps the data of all programs in this folder. Choose another place.");
    } else {
        None
    };
    Ok(Target { folder, found })
}

/// A Tandem with another identifier, or the app that it was made from. Tandem changes the database when it opens it, and two
/// apps must not write into one folder. The folder of an app has its identifier as the name, and can be a link as here. A
/// copy by the Finder has a space in its name.
fn is_of_other_app(usual: &Usual, folder: &Path) -> bool {
    let is_identifier = |name: &str| name.contains('.') && name.chars().all(|letter| letter.is_ascii_alphanumeric() || ".-".contains(letter));
    let Some(all) = usual.0.parent().and_then(|parent| std::fs::read_dir(parent).ok()) else { return false };
    let others = all.filter_map(|entry| Some(entry.ok()?.path())).filter(|path| {
        *path != usual.0 && path.file_name().is_some_and(|name| name.to_str().is_some_and(is_identifier))
    });
    others.filter(|path| path.is_symlink() || path.file_name() == folder.file_name()).any(|path| std::fs::canonicalize(path).is_ok_and(|path| path == folder))
}

fn folder_in(chosen: &Path) -> PathBuf {
    let has_data = |folder: &Path| folder.join(DATABASE).exists() && !is_free(folder);
    let (new, old) = (chosen.join(NAME), chosen.join(OLD_NAME));
    if !has_data(&new) && has_data(&old) { old } else { new }
}

pub struct Disk {
    /// "apfs", "exfat" and so on
    format: String,
    is_local: bool,
    free: u64,
    id: (i32, i32),
}

impl Disk {
    /// With this folder
    pub fn of(folder: &Path) -> Result<Self> {
        let path = CString::new(folder.as_os_str().as_bytes())?;
        let mut about = std::mem::MaybeUninit::<libc::statfs>::zeroed();
        if unsafe { libc::statfs(path.as_ptr(), about.as_mut_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error()).with_context(|| folder.display().to_string());
        }
        let about = unsafe { about.assume_init() };
        Ok(Self {
            format: unsafe { CStr::from_ptr(about.f_fstypename.as_ptr()) }.to_string_lossy().into_owned(),
            is_local: about.f_flags & libc::MNT_LOCAL as u32 != 0,
            free: about.f_bavail * u64::from(about.f_bsize),
            // Two numbers that libc does not show
            id: unsafe { std::mem::transmute::<libc::fsid_t, (i32, i32)>(about.f_fsid) },
        })
    }

    /// The copy of a file takes no room then
    fn clones_from(&self, other: &Self) -> bool {
        self.id == other.id && self.format == "apfs"
    }
}

/// What is there of a folder that can be new. The folder of the data can be a whole disk itself, and what is around it is on
/// another one then.
pub fn place_of(folder: &Path) -> &Path {
    if folder.is_dir() { folder } else { folder.parent().unwrap_or(folder) }
}

/// Why other users of this Mac can read the data in a place
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenBy {
    /// It ignores the owners of files, as most disks from outside do
    Disk,
    /// Its permissions let them in, or those of a folder around it
    Folder,
}

/// `has_data`: it keeps its permissions. A new folder is for this user only, see `files::make`, but whoever can change a
/// folder around it can put another one in its place.
pub fn open_by(place: &Path, has_data: bool) -> Option<OpenBy> {
    if script::ignores_owners(place) {
        return Some(OpenBy::Disk);
    }
    let user = unsafe { libc::getuid() };
    let can_change = script::changeable_by_others(place).map_or(true, |found| found.is_some());
    let can_read = || script::lets_others(place, user, &["read", "execute"]) || is_open(place, user);
    (can_change || has_data && can_read()).then_some(OpenBy::Folder)
}

/// One folder on the way that others cannot enter is enough, such as the Library in the home folder.
fn is_open(folder: &Path, user: u32) -> bool {
    let lets_in = |folder: &Path| std::fs::metadata(folder).map_or(true, |about| about.mode() & 0o011 != 0);
    std::fs::metadata(folder).map_or(true, |about| about.uid() != user) || folder.ancestors().all(lets_in)
}

/// Whether a copy between these folders takes no room and no time
pub fn is_clone(from: &Path, to: &Path) -> Result<bool> {
    Ok(Disk::of(to)?.clones_from(&Disk::of(from)?))
}

/// `size` is that of the data.
pub fn check_room(from: &Path, to: &Path, size: u64) -> Result<()> {
    let disk = Disk::of(to)?;
    is_enough(size, disk.free, disk.clones_from(&Disk::of(from)?))
}

fn is_enough(size: u64, free: u64, is_clone: bool) -> Result<()> {
    let needed = if is_clone { RESERVE } else { size + RESERVE };
    if free < needed {
        bail!("There is not enough room on this disk: Tandem needs {}, and {} are free.", in_words(needed), in_words(free));
    }
    Ok(())
}

fn check_disk(folder: &Path) -> Result<()> {
    let disk = Disk::of(folder)?;
    is_good(&disk.format, disk.is_local)
}

/// SQLite needs memory that all its processes share, which no network gives: <https://www.sqlite.org/wal.html>. The formats
/// for all systems, FAT and exFAT, have no journal and no owners of files.
fn is_good(format: &str, is_local: bool) -> Result<()> {
    if !is_local {
        bail!("This folder is on another computer. A database that is open would be damaged there. Choose a disk of this Mac.");
    }
    if !["apfs", "hfs"].contains(&format) {
        bail!("This disk has the format “{format}”. Without power, or if it is unplugged, files are damaged there easily, and everybody can read them. Choose a disk with the format APFS or Mac OS Extended.");
    }
    Ok(())
}

/// The service that keeps this folder the same on several computers, as far as one can know
fn synchronised_by(folder: &Path, home: &Path) -> Option<&'static str> {
    let home = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let is_in = |path: PathBuf| std::fs::canonicalize(path).is_ok_and(|path| folder.starts_with(path));
    let cloud = home.join("Library/Mobile Documents");
    // macOS puts Documents and Desktop there too if the user wants it
    let is_in_icloud = || ["Documents", "Desktop"].iter().any(|name| folder.starts_with(home.join(name)) && is_in(cloud.join("com~apple~CloudDocs").join(name)));
    if folder.starts_with(&cloud) || is_in_icloud() || is_for_icloud(folder) {
        return Some("iCloud Drive");
    }
    if dropbox_folders(&home).into_iter().any(is_in) {
        return Some("Dropbox");
    }
    // The names that the services give their folders. Dropbox and OneDrive add an account to it.
    let by_name = |name: &str| {
        let names = [("Dropbox", "Dropbox"), ("OneDrive", "OneDrive"), ("Google Drive", "Google Drive"), ("GoogleDrive", "Google Drive")];
        let is_account = |rest: &str| rest.is_empty() || [" (", " -", "-"].iter().any(|start| rest.starts_with(start));
        names.iter().find(|(start, _)| name.strip_prefix(start).is_some_and(is_account)).map(|(_, service)| *service)
    };
    if let Some(service) = folder.iter().filter_map(|part| by_name(&part.to_string_lossy())).next() {
        return Some(service);
    }
    // The services that use macOS for it
    if folder.starts_with(home.join("Library/CloudStorage")) {
        return Some("a cloud service");
    }
    // https://docs.syncthing.net/users/config.html#config-option-folder.markername
    folder.ancestors().any(|folder| folder.join(".stfolder").exists()).then_some("Syncthing")
}

/// <https://developer.apple.com/documentation/foundation/filemanager/isubiquitousitem(at:)>
fn is_for_icloud(folder: &Path) -> bool {
    use objc2_foundation::{NSFileManager, NSURL};
    objc2::rc::autoreleasepool(|_| NSURL::from_directory_path(folder).is_some_and(|url| NSFileManager::defaultManager().isUbiquitousItemAtURL(&url)))
}

/// Where the user has put them: <https://help.dropbox.com/installs/locate-dropbox-folder>
fn dropbox_folders(home: &Path) -> Vec<PathBuf> {
    let accounts = std::fs::read(home.join(".dropbox/info.json")).ok().and_then(|text| serde_json::from_slice::<serde_json::Value>(&text).ok());
    let accounts = accounts.as_ref().and_then(serde_json::Value::as_object).into_iter().flat_map(|accounts| accounts.values());
    accounts.filter_map(|account| account["path"].as_str()).map(PathBuf::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_disk_of_this_mac_that_keeps_files_whole_will_do() {
        assert!(is_good("apfs", true).is_ok() && is_good("hfs", true).is_ok());
        assert!(is_good("smbfs", false).unwrap_err().to_string().contains("another computer"));
        assert!(is_good("apfs", false).is_err());
        for format in ["exfat", "msdos", "ntfs", "macfuse"] {
            assert!(is_good(format, true).unwrap_err().to_string().contains(format));
        }
        // What macOS says about real ones
        assert!(check_disk(&std::env::temp_dir()).is_ok());
        assert!(check_disk(Path::new("/dev")).unwrap_err().to_string().contains("devfs"));
    }

    #[test]
    fn a_place_that_others_can_read_is_known() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Tandem");
        assert_eq!(place_of(&folder), dir.path());
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(place_of(&folder), folder);
        // A disk of its own: what is around it would say nothing about it
        assert!(!is_clone(place_of(Path::new("/dev")), Path::new("/")).unwrap());

        // The permissions of the folder say yes, but the temporary folder around it lets nobody in
        std::fs::set_permissions(&folder, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert_eq!([open_by(&folder, true), open_by(&folder, false)], [None, None]);
        let user = unsafe { libc::getuid() };
        // Everybody can enter this one
        let shared = Path::new("/usr/share");
        assert!(is_open(shared, 0) && is_open(shared, user) && !is_open(&folder, user));
        assert_eq!([open_by(shared, true), open_by(shared, false)], [Some(OpenBy::Folder), None]);
        let allow = |rights: &str| assert!(std::process::Command::new("/bin/chmod").args(["+a", &format!("everyone allow {rights}")]).arg(&folder).status().unwrap().success());
        allow("list,search,file_inherit,directory_inherit");
        assert_eq!([open_by(&folder, true), open_by(&folder, false)], [Some(OpenBy::Folder), None]);
        // Without this, others could read what is new in the folder
        let user_can_read = |name: &str| script::lets_others(&folder.join(name), user, &["read", "execute"]);
        std::fs::create_dir(folder.join("any")).unwrap();
        super::super::files::make(&folder.join("Tandem")).unwrap();
        assert_eq!([user_can_read("any"), user_can_read("Tandem")], [true, false]);
        allow("add_subdirectory,delete_child");
        assert_eq!([open_by(&folder, true), open_by(&folder.join("Tandem"), false)], [Some(OpenBy::Folder); 2]);
        let mode = |mode| std::fs::set_permissions(&folder, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
        assert!(std::process::Command::new("/bin/chmod").arg("-N").arg(&folder).status().unwrap().success());
        mode(0o777);
        assert_eq!(open_by(&folder, false), Some(OpenBy::Folder));
        mode(0o1777);
        assert_eq!(open_by(&folder, false), None);
    }

    #[test]
    fn the_size_counts_unless_the_disk_stays_the_same() {
        let (size, free) = (4_000_000_000, 4_200_000_000);
        assert_eq!(is_enough(size, free, false).unwrap_err().to_string(), "There is not enough room on this disk: Tandem needs 4.5 GB, and 4.2 GB are free.");
        assert!(is_enough(size, size + RESERVE, false).is_ok());
        assert!(is_enough(size, free, true).is_ok() && is_enough(size, 1_000_000, true).is_err());
        let dir = tempfile::tempdir().unwrap();
        assert!(is_clone(dir.path(), &std::env::temp_dir()).unwrap());
        assert!(!is_clone(Path::new("/dev"), dir.path()).unwrap());
        assert!(check_room(Path::new("/dev"), dir.path(), u64::MAX / 2).is_err());
    }

    #[test]
    fn folders_that_are_synchronised_are_known() {
        let home = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(home.path()).unwrap();
        let folder = |path: &str| {
            std::fs::create_dir_all(home.join(path)).unwrap();
            home.join(path)
        };
        let service = |path: &str| synchronised_by(&folder(path), &home);
        for path in ["Documents/Work", "Desktop", "Movies", "Dropboxes", "OneDrive backup"] {
            assert_eq!(service(path), None, "{path}");
        }
        assert_eq!(service("Library/Mobile Documents/com~apple~CloudDocs/Work"), Some("iCloud Drive"));
        assert_eq!(service("Library/CloudStorage/Box-Box/Work"), Some("a cloud service"));
        assert_eq!(service("Library/CloudStorage/GoogleDrive-me@example.org/My Drive"), Some("Google Drive"));
        assert_eq!(service("Library/CloudStorage/OneDrive-Personal"), Some("OneDrive"));
        assert_eq!([service("Dropbox (Personal)/Work"), service("Google Drive")], [Some("Dropbox"), Some("Google Drive")]);
        folder("Shared/.stfolder");
        assert_eq!([service("Shared"), service("Shared/a/b")], [Some("Syncthing"); 2]);

        // Under another name, where the user has put it
        let files = folder("Files");
        std::fs::write(folder(".dropbox").join("info.json"), format!(r#"{{"personal": {{"path": {files:?}, "host": 1}}}}"#)).unwrap();
        assert_eq!([service("Files/Work"), service("Movies")], [Some("Dropbox"), None]);

        std::os::unix::fs::symlink(home.join("Documents"), home.join("Library/Mobile Documents/com~apple~CloudDocs/Documents")).unwrap();
        assert_eq!([service("Documents/Work"), service("Desktop")], [Some("iCloud Drive"), None]);
    }
}
