//! The folder with all data. On macOS the user can choose another place for it, such as a second disk. The data lies there
//! in a folder "Tandem", and the usual folder becomes a link to it. So nothing else has to know where the data is, and
//! the paths in the settings of Claude and of the agents stay right. SQLite follows a link before it names its files.
//!
//! The link alone says where the data is, and it changes in one step, see moving.rs. That happens only here, at the start,
//! before anything opens a file: the note beside the usual folder tells what the user wants, see note.rs.
//! Design: docs/architecture.md

#[cfg(target_os = "macos")]
pub mod commands;
#[cfg(target_os = "macos")]
pub(crate) mod database;
#[cfg(target_os = "macos")]
pub(crate) mod files;
#[cfg(target_os = "macos")]
mod moving;
#[cfg(target_os = "macos")]
mod note;
#[cfg(target_os = "macos")]
mod question;
#[cfg(target_os = "macos")]
mod target;

use std::path::{Path, PathBuf};

pub(crate) const DATABASE: &str = "meeting_minutes.sqlite";

/// The usual folder of the data, which can be a link, and what Tandem keeps beside it
#[derive(Debug, Clone)]
pub(crate) struct Usual(PathBuf);

impl Usual {
    #[cfg(target_os = "macos")]
    fn beside(&self, ending: &str) -> PathBuf {
        let mut name = self.0.as_os_str().to_owned();
        name.push(ending);
        name.into()
    }

    /// The place that the user has chosen
    fn link(&self) -> Option<PathBuf> {
        let target = std::fs::read_link(&self.0).ok()?;
        // One that the user has made himself can end with a "/", and other endings are added to this name
        Some(self.0.parent()?.join(target).components().collect())
    }

    /// Why there is no data in the place that the user has chosen. The usual folder can be empty: it is so at the first start.
    fn missing(&self) -> Option<Missing> {
        let place = self.link()?;
        match std::fs::read_dir(&place) {
            // A disk with a fault can be connected so that nothing can be written. SQLite needs that also to read.
            Ok(_) if place.join(DATABASE).exists() => can_write(&place).err().map(|e| Missing::Closed(place, e.to_string())),
            Ok(_) => Some(Missing::Empty(place)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Missing::Gone(place)),
            Err(e) => Some(Missing::Closed(place, e.to_string())),
        }
    }
}

#[cfg(target_os = "macos")]
fn can_write(folder: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes())?;
    match unsafe { libc::access(path.as_ptr(), libc::W_OK) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// There is no other place on other systems
#[cfg(not(target_os = "macos"))]
fn can_write(_folder: &Path) -> std::io::Result<()> {
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Missing {
    /// Its disk is not connected, or somebody has moved it
    Gone(PathBuf),
    /// It is there without a database
    Empty(PathBuf),
    /// macOS does not open it
    Closed(PathBuf, String),
    /// This version of Tandem cannot read it. Only the app looks for that, see `obstacle`.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Newer(PathBuf),
}

impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `tandem doctor` shows it, and that can go to others
        let shown = |place: &Path| crate::agents::short_path(&place.to_string_lossy());
        match self {
            Self::Gone(place) => write!(f, "The folder with the data of Tandem is not there: {}. Is its disk connected?", shown(place)),
            Self::Empty(place) => write!(f, "The folder of Tandem has no meetings in it: {}", shown(place)),
            Self::Closed(place, reason) => write!(f, "The folder with the data of Tandem does not open: {} ({reason}). If macOS refuses it, allow it in System Settings > Privacy & Security > Files and Folders.", shown(place)),
            Self::Newer(place) => write!(f, "Another version of Tandem has changed the data, and this one cannot read it: {}. Update Tandem on this Mac.", shown(place)),
        }
    }
}

/// For the programs that read the data without the app. An empty answer would be a lie if the data is elsewhere.
pub fn check(data_dir: &Path) -> anyhow::Result<()> {
    let usual = Usual(data_dir.to_path_buf());
    // First, because the app also has the lock while it asks for the folder
    if let Some(missing) = usual.missing() {
        anyhow::bail!("{missing}");
    }
    #[cfg(target_os = "macos")]
    if std::fs::File::open(usual.beside(LOCK)).is_ok_and(|lock| matches!(lock.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock))) {
        anyhow::bail!("Tandem is moving its data to another folder. Try it again when Tandem is open.");
    }
    Ok(())
}

/// The path without the link, to show it
pub fn real(path: &Path) -> PathBuf {
    if !cfg!(target_os = "macos") {
        return path.to_path_buf();
    }
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(not(target_os = "macos"))]
pub fn start(_identifier: &str) -> bool {
    true
}

#[cfg(target_os = "macos")]
pub use begin::{has_news, start};
#[cfg(target_os = "macos")]
pub use question::ask;

/// The app holds it as long as it runs, together with a second one that is about to end. Who moves the data has it alone.
#[cfg(target_os = "macos")]
const LOCK: &str = ".lock";

#[cfg(target_os = "macos")]
mod begin {
    use super::moving::{self, Step};
    use super::note::{Kind, Note, State};
    use super::{Missing, Usual, LOCK};
    use std::fs::{File, TryLockError};
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    /// The app before a restart needs a moment to end, and so does a command in a terminal
    const PATIENCE: Duration = Duration::from_secs(15);

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum Answer {
        TryAgain,
        Quit,
        UseUsual,
    }

    /// There is no window yet, see question.rs
    pub trait Screen {
        /// `is_back` tells that the question is not needed any more. `failure` is from the last answer.
        fn ask(&mut self, missing: &Missing, failure: Option<&str>, is_back: &dyn Fn() -> bool) -> Answer;
        /// Another Tandem moves the data at the moment, or asks for the folder
        fn tell_busy(&mut self);
        fn show(&mut self, step: Step);
    }

    #[derive(Debug)]
    pub struct Quit;

    /// Call it before anything else of the app. False: the app has to end.
    pub fn start(identifier: &str) -> bool {
        static HELD: OnceLock<Option<File>> = OnceLock::new();
        // As `app_data_dir` of Tauri
        let Some(folder) = dirs::data_dir() else { return true };
        match prepare(&Usual(folder.join(identifier)), &mut super::question::Alerts::default(), PATIENCE) {
            Ok(lock) => HELD.set(lock).is_ok(),
            Err(Quit) => false,
        }
    }

    /// Whether the window has something to tell about the last change
    pub fn has_news(data_dir: &std::path::Path) -> bool {
        Note::load(&Usual(data_dir.to_path_buf())).is_some_and(|note| note.is_news())
    }

    /// Returns the lock that says that the app uses the data
    pub(super) fn prepare(usual: &Usual, screen: &mut dyn Screen, patience: Duration) -> Result<Option<File>, Quit> {
        let lock = File::options().create(true).truncate(false).write(true).open(usual.beside(LOCK)).ok();
        relink(usual);
        let has_work = obstacle(usual).is_some() || Note::load(usual).is_some_and(|note| matches!(note.state, State::Wanted | State::Started));
        let is_alone = has_work && lock.as_ref().is_some_and(|lock| wait(patience, || lock.try_lock().is_ok()));
        // Who had it alone can be about to end, and a program that starts has a copy of it for a moment
        let patience_now = if has_work { Duration::ZERO } else { patience };
        let is_shared = |lock: &File| !matches!(lock.try_lock_shared(), Err(TryLockError::WouldBlock));
        if !is_alone && lock.as_ref().is_some_and(|lock| !wait(patience_now, || is_shared(lock))) {
            screen.tell_busy();
            return Err(Quit);
        }
        if is_alone {
            // Whoever had the lock before can have changed it
            if let Some(note) = Note::load(usual).filter(|note| note.state == State::Started) {
                moving::conclude(usual, note, None);
                relink(usual);
            }
        }
        find(usual, screen, is_alone)?;
        if is_alone {
            if let Some(note) = Note::load(usual).filter(|note| note.state == State::Wanted) {
                moving::carry_out(usual, note, patience, &mut |step| screen.show(step));
                // The disk can have gone meanwhile
                find(usual, screen, is_alone)?;
            }
            // For the rest of the time as any other. macOS changes the kind of a lock that one has.
            if let Some(Err(e)) = lock.as_ref().map(File::lock_shared) {
                eprintln!("Tandem has no lock on its data: {e}");
            }
        }
        Ok(lock)
    }

    /// Programs that clean up delete a link whose disk is not there. Without it Tandem would begin with nothing.
    fn relink(usual: &Usual) {
        let is_gone = std::fs::symlink_metadata(&usual.0).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        if let Some(place) = Note::load(usual).filter(|_| is_gone).and_then(|note| note.place().cloned()) {
            if let Err(e) = std::os::unix::fs::symlink(place, &usual.0) {
                eprintln!("The link to the data of Tandem is gone and cannot be made: {e}");
            }
        }
    }

    /// Why the app cannot begin with the place that the user has chosen. It looks into the database only if there is such a
    /// place. One that does not open at all is for the app to tell.
    fn obstacle(usual: &Usual) -> Option<Missing> {
        let is_newer = |place: &PathBuf| super::database::is_known(place).is_ok_and(|is_known| !is_known);
        usual.missing().or_else(|| usual.link().filter(is_newer).map(Missing::Newer))
    }

    /// Goes on when the data is there, or when the user wants to begin with an empty folder
    fn find(usual: &Usual, screen: &mut dyn Screen, is_alone: bool) -> Result<(), Quit> {
        let mut failure = None;
        while let Some(missing) = obstacle(usual) {
            match screen.ask(&missing, failure.as_deref(), &|| obstacle(usual).is_none()) {
                Answer::TryAgain => failure = None,
                Answer::Quit => return Err(Quit),
                Answer::UseUsual if is_alone => {
                    moving::carry_out(usual, Note::wanted(usual, Kind::Empty, None), Duration::ZERO, &mut |_| {});
                    failure = Note::load(usual).and_then(|note| note.problem);
                }
                Answer::UseUsual => failure = Some("Another Tandem is open.".into()),
            }
        }
        Ok(())
    }

    /// At least one try, also without patience
    pub(super) fn wait(patience: Duration, mut is_done: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + patience;
        loop {
            if is_done() {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
