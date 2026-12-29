//! Copies a folder, and makes sure that the copy is on the disk.

use anyhow::{bail, Context, Result};
use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// In a copy from its beginning until it is whole. A folder with this file has never been the data of Meetily, and only
/// such a folder is ever deleted.
pub const MARK: &str = "NOT FINISHED.txt";
const MARK_TEXT: &str = "Meetily was copying its data into this folder and has not finished. It does not use this folder, so you can delete it.\n";

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Folder,
    File { size: u64, changed: SystemTime },
    Link(PathBuf),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// In the folder
    pub path: PathBuf,
    pub kind: Kind,
}

impl Item {
    pub fn size(&self) -> u64 {
        if let Kind::File { size, .. } = self.kind { size } else { 0 }
    }

    fn is_same(&self, copy: &std::fs::Metadata) -> bool {
        match self.kind {
            Kind::File { size, .. } => copy.is_file() && copy.len() == size,
            Kind::Folder => copy.is_dir(),
            Kind::Link(_) => copy.is_symlink(),
        }
    }
}

/// Everything in the folder, a folder before what is in it. SQLite makes its two files beside the database again, and the
/// first one is empty here, see `Alone`. The Finder writes its own file whenever it likes. Sockets have no content.
pub fn list(folder: &Path) -> Result<Vec<Item>> {
    let is_left_out = |path: &Path| {
        [MARK, "meeting_minutes.sqlite-wal", "meeting_minutes.sqlite-shm"].iter().any(|name| path == Path::new(name)) || path.ends_with(".DS_Store")
    };
    let mut found = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(inside) = folders.pop() {
        let place = folder.join(&inside);
        let names = || -> io::Result<Vec<_>> { std::fs::read_dir(&place)?.map(|entry| Ok(entry?.file_name())).collect() };
        for name in names().with_context(|| place.display().to_string())? {
            let path = inside.join(name);
            if is_left_out(&path) {
                continue;
            }
            let Some(about) = look(&folder.join(&path)).with_context(|| path.display().to_string())? else { continue };
            let kind = match about.file_type() {
                kind if kind.is_dir() => {
                    folders.push(path.clone());
                    Kind::Folder
                }
                kind if kind.is_file() => Kind::File { size: about.len(), changed: about.modified()? },
                kind if kind.is_symlink() => Kind::Link(std::fs::read_link(folder.join(&path))?),
                _ => continue,
            };
            found.push(Item { path, kind });
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// Nothing if it has just been deleted: the app writes its files to temporary ones first. What changes during a copy is
/// noticed at its end.
fn look(path: &Path) -> io::Result<Option<std::fs::Metadata>> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        about => about.map(Some),
    }
}

/// An error names the first thing that is missing or has another size. The disk is asked for each name, because Mac OS
/// Extended lists the names in another form of Unicode than they were given:
/// <https://developer.apple.com/library/archive/documentation/FileManagement/Conceptual/APFS_Guide/FAQ/FAQ.html>
pub fn compare(originals: &[Item], copy: &Path) -> Result<()> {
    for item in originals {
        if !look(&copy.join(&item.path))?.is_some_and(|about| item.is_same(&about)) {
            bail!("The copy is not complete: {}", item.path.display());
        }
    }
    if list(copy)?.len() != originals.len() {
        bail!("Another program has written into the copy.");
    }
    Ok(())
}

/// Only this user can read it: on other disks everybody could.
pub fn make(folder: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(folder).with_context(|| folder.display().to_string())?;
    // The folder around it can hand down rights for others
    remove_access_list(folder).with_context(|| folder.display().to_string())?;
    Ok(sync_around(folder)?)
}

/// See `man acl_set_file`
fn remove_access_list(path: &Path) -> io::Result<()> {
    extern "C" {
        fn acl_init(count: libc::c_int) -> *mut libc::c_void;
        fn acl_set_file(path: *const libc::c_char, kind: libc::c_int, list: *mut libc::c_void) -> libc::c_int;
        fn acl_free(object: *mut libc::c_void) -> libc::c_int;
    }
    const EXTENDED: libc::c_int = 0x100;
    let path = c_path(path)?;
    let empty = unsafe { acl_init(0) };
    if empty.is_null() {
        return Err(io::Error::last_os_error());
    }
    let result = match unsafe { acl_set_file(path.as_ptr(), EXTENDED, empty) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    };
    unsafe { acl_free(empty) };
    result
}

pub fn rename(old: &Path, new: &Path) -> io::Result<()> {
    std::fs::rename(old, new)?;
    // It has the new name also if this fails
    let _ = sync_around(new);
    Ok(())
}

/// The name of a folder is in the one around it
fn sync_around(folder: &Path) -> io::Result<()> {
    folder.parent().map_or(Ok(()), sync_folder)
}

pub fn mark(folder: &Path) -> Result<()> {
    std::fs::write(folder.join(MARK), MARK_TEXT)?;
    File::open(folder.join(MARK))?.sync_all()?;
    Ok(sync_folder(folder)?)
}

/// Only when the copy is whole and on the disk
pub fn unmark(folder: &Path) -> Result<()> {
    std::fs::remove_file(folder.join(MARK))?;
    Ok(sync_folder(folder)?)
}

/// Whether nothing would be lost with it: it is empty, also if the Finder has shown it, or a copy that was never used
pub fn is_free(folder: &Path) -> bool {
    let is_nothing = |file: io::Result<std::fs::DirEntry>| file.is_ok_and(|file| file.file_name() == ".DS_Store");
    folder.join(MARK).exists() || std::fs::read_dir(folder).is_ok_and(|mut files| files.all(is_nothing))
}

/// Deletes a folder that `is_free`. Another one is an error. The mark goes last, so the rest of a folder is never taken
/// for the data.
pub fn discard(folder: &Path) -> Result<()> {
    if !is_free(folder) {
        bail!("There is something else in {}", folder.display());
    }
    for file in std::fs::read_dir(folder)?.collect::<io::Result<Vec<_>>>()? {
        match file.file_type()?.is_dir() {
            true => std::fs::remove_dir_all(file.path())?,
            false if file.file_name() == MARK => {}
            false => std::fs::remove_file(file.path())?,
        }
    }
    sync_folder(folder)?;
    let _ = std::fs::remove_file(folder.join(MARK));
    Ok(std::fs::remove_dir(folder)?)
}

/// On the same disk as a clone, which takes no time and no room. The descriptor stays open: the lock on a database ends
/// when any descriptor of its file is closed, see `Alone`.
pub fn copy(from: &File, to: &Path) -> io::Result<()> {
    const ALL: libc::copyfile_flags_t = libc::COPYFILE_METADATA | libc::COPYFILE_DATA;
    let name = c_path(to)?;
    if unsafe { libc::fclonefileat(from.as_raw_fd(), libc::AT_FDCWD, name.as_ptr(), 0) } == 0 {
        return Ok(());
    }
    let copy = OpenOptions::new().write(true).create_new(true).open(to)?;
    match unsafe { libc::fcopyfile(from.as_raw_fd(), copy.as_raw_fd(), std::ptr::null_mut(), ALL) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Exchanges two things of any kind in one step, so that there is always something with this name.
/// See RENAME_SWAP in `man renamex_np`. APFS can do it.
pub fn swap(one: &Path, other: &Path) -> io::Result<()> {
    match unsafe { libc::renamex_np(c_path(one)?.as_ptr(), c_path(other)?.as_ptr(), libc::RENAME_SWAP) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Whether the disk of a folder can do that
pub fn can_swap(folder: &Path) -> bool {
    let two = || -> io::Result<()> {
        let folder = tempfile::tempdir_in(folder)?;
        std::fs::create_dir(folder.path().join("a"))?;
        std::os::unix::fs::symlink("a", folder.path().join("b"))?;
        swap(&folder.path().join("a"), &folder.path().join("b"))
    };
    two().is_ok()
}

/// Everything in it goes to the disk, and out of the memory that the disk has itself
pub fn sync_all(folder: &Path) -> Result<()> {
    for item in list(folder)? {
        // A link has no content of its own
        if !matches!(item.kind, Kind::Link(_)) {
            let path = folder.join(&item.path);
            sync(&path).with_context(|| path.display().to_string())?;
        }
    }
    Ok(sync_folder(folder)?)
}

/// The names in the folder, and with them everything that was written to this disk before
pub fn sync_folder(folder: &Path) -> io::Result<()> {
    sync(folder)?;
    // F_FULLFSYNC on macOS, see `man fsync`. It takes long, and once is enough for all files.
    File::open(folder)?.sync_all()
}

fn sync(path: &Path) -> io::Result<()> {
    let file = File::open(path)?;
    match unsafe { libc::fsync(file.as_raw_fd()) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// The user can delete it: there is a copy, which is in use
pub const OLD: &str = "old data";
/// There is no copy of it
pub const OTHER: &str = "other data";

/// A name that nothing has yet, with the day: "Meetily (old data, 2026-12-29)"
pub fn name_aside(path: &Path, what: &str) -> PathBuf {
    let day = chrono::Local::now().format("%Y-%m-%d");
    free_name(path, |number| format!(" ({what}, {day}{})", if number == 1 { String::new() } else { format!(", {number}") }))
}

/// For data that is used again: a free name without what `name_aside` has added, or the user could take it for rubbish.
/// Nothing if the name can stay.
pub fn name_in_use(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let (start, _) = [OLD, OTHER].iter().find_map(|what| name.split_once(&format!(" ({what}, "))).filter(|(start, _)| !start.is_empty())?;
    Some(free_name(&path.with_file_name(start), |number| if number == 1 { String::new() } else { format!(" {number}") }))
}

fn free_name(path: &Path, ending: impl Fn(u32) -> String) -> PathBuf {
    let name = |number: u32| {
        let mut name = path.as_os_str().to_owned();
        name.push(ending(number));
        PathBuf::from(name)
    };
    (1..).map(name).find(|name| std::fs::symlink_metadata(name).is_err()).unwrap_or_else(|| name(1))
}

/// As the Finder counts
pub fn in_words(bytes: u64) -> String {
    match bytes as f64 {
        bytes if bytes >= 1e9 => format!("{:.1} GB", bytes / 1e9),
        bytes => format!("{:.0} MB", (bytes / 1e6).ceil()),
    }
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_goes_away_meanwhile_is_no_error_but_a_closed_one_is() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("inside");
        std::fs::create_dir(&inside).unwrap();
        std::fs::write(inside.join("a"), "1").unwrap();
        assert!(look(&inside.join("a")).unwrap().is_some() && look(&inside.join("b")).unwrap().is_none());
        std::fs::set_permissions(&inside, std::fs::Permissions::from_mode(0)).unwrap();
        assert!(look(&inside.join("a")).is_err() && list(dir.path()).is_err());
        std::fs::set_permissions(&inside, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    /// Mac OS Extended gives them back in the other form. APFS keeps the one that it gets, and finds both.
    #[test]
    fn names_in_another_form_of_unicode_are_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let folder = |name: &str, file: &str| {
            let folder = dir.path().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(file), "1").unwrap();
            folder
        };
        // The same letter as one sign, and as a letter with a mark
        let (one, other) = (folder("one", "\u{0439}"), folder("other", "\u{0438}\u{0306}"));
        assert_ne!(list(&one).unwrap()[0].path, list(&other).unwrap()[0].path);
        compare(&list(&one).unwrap(), &other).unwrap();
        std::fs::write(other.join("more"), "1").unwrap();
        assert!(compare(&list(&one).unwrap(), &other).is_err());
    }

    #[test]
    fn a_name_aside_goes_when_the_folder_is_used_again() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Meetily");
        std::fs::create_dir(&folder).unwrap();
        for what in [OLD, OTHER] {
            let aside = name_aside(&folder, what);
            assert!(aside.file_name().unwrap().to_str().unwrap().starts_with(&format!("Meetily ({what}, 20")));
            std::fs::create_dir(&aside).unwrap();
            let next = name_aside(&folder, what);
            assert!(next != aside && next.to_str().unwrap().ends_with(", 2)"));
            assert_eq!([name_in_use(&aside), name_in_use(&next)], [Some(dir.path().join("Meetily 2")), Some(dir.path().join("Meetily 2"))]);
        }
        assert_eq!([name_in_use(&folder), name_in_use(&dir.path().join("Meetily (mine)"))], [None, None]);
        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(name_in_use(&dir.path().join("Meetily (old data, 2026-12-29)")), Some(folder));
    }

    #[test]
    fn a_size_is_told_as_in_the_finder() {
        assert_eq!([in_words(0), in_words(1), in_words(41_300_000), in_words(4_240_000_000)], ["0 MB", "1 MB", "42 MB", "4.2 GB"]);
    }
}
