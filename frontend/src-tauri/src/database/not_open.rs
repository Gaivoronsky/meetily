//! What the user sees if the database with the meetings does not open. Without it Tandem has nothing to show and nowhere to
//! save, so the app goes on only when the database is open.

use super::setup::initialize_database_on_startup;
use sqlx::migrate::MigrateError;
use sqlx::Error;
use std::io::{ErrorKind, Write};
use std::path::Path;
use tauri::{AppHandle, Manager};

const TITLE: &str = "Tandem cannot open your meetings";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Trouble {
    Gone,
    Newer,
    Full,
    InUse,
    Refused,
    Damaged,
    Other,
}

/// The result of SQLite without the details in the higher bits, see <https://www.sqlite.org/rescode.html>
fn code(error: &Error) -> Option<i32> {
    match error {
        Error::Database(e) => e.code()?.parse::<i32>().ok().map(|code| code & 0xff),
        Error::Migrate(e) => match &**e {
            MigrateError::Execute(e) | MigrateError::ExecuteMigration(e, _) => code(e),
            _ => None,
        },
        _ => None,
    }
}

/// SQLite says for a full disk only that it cannot open or write something. So a small file is tried.
fn is_writable(folder: &Path) -> std::io::Result<()> {
    let mut file = tempfile::tempfile_in(folder)?;
    file.write_all(&[1; 64 * 1024])?;
    file.sync_all()
}

impl Trouble {
    fn of(error: &Error, folder: &Path) -> Self {
        let is = Self::by_error(error);
        if !matches!(is, Self::Refused | Self::Other) {
            return is;
        }
        match is_writable(folder).map_err(|e| e.kind()) {
            Err(ErrorKind::StorageFull) => Self::Full,
            Err(ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem) => Self::Refused,
            _ => is,
        }
    }

    fn by_error(error: &Error) -> Self {
        match error {
            Error::Migrate(e) if matches!(**e, MigrateError::VersionMissing(_) | MigrateError::VersionMismatch(_)) => Self::Newer,
            Error::Io(e) => match e.kind() {
                ErrorKind::NotFound => Self::Gone,
                ErrorKind::StorageFull => Self::Full,
                ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Self::Refused,
                _ => Self::Other,
            },
            _ => match code(error) {
                Some(5 | 6) => Self::InUse,
                Some(11 | 26) => Self::Damaged,
                Some(13) => Self::Full,
                Some(3 | 8 | 14 | 23) => Self::Refused,
                _ => Self::Other,
            },
        }
    }

    /// What is wrong, and what the user can do
    fn advice(self) -> &'static str {
        match self {
            Self::Gone => "The database is not in its folder any more. Put it back, and try again.",
            Self::Newer => "Another version of Tandem has changed the database, and this one cannot read it. Install the latest version of Tandem.",
            Self::Full => "The disk is full. Make room, and try again.",
            Self::InUse => "Another program is using the database. Close it, and try again.",
            Self::Refused => "Tandem may not open or change the database. Look at the permissions of its folder, and try again.",
            Self::Damaged => "The database is damaged. If you have a backup, quit Tandem, give the folder of the database another name, and put the one from the backup in its place. Keep the renamed one: your dictations and newer things are in it. Most recordings also have their sound and text in the folder of the recordings.",
            Self::Other => "The database does not open.",
        }
    }
}

fn text(error: &Error, folder: &Path) -> String {
    let trouble = Trouble::of(error, folder);
    // Who helps the user needs it. In the other cases it says nothing more.
    let details = if matches!(trouble, Trouble::Gone | Trouble::Full | Trouble::Newer) { String::new() } else { format!("\n\n{error}") };
    #[cfg(target_os = "macos")]
    let copy = crate::updates::copy::advice(folder).map(|advice| format!("\n\n{advice}")).unwrap_or_default();
    #[cfg(not(target_os = "macos"))]
    let copy = "";
    format!("{}\n\nIt is in this folder:\n{}{copy}{details}", trouble.advice(), crate::agents::short_path(&folder.to_string_lossy()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Choice {
    TryAgain,
    ShowFolder,
    Quit,
}

/// Until the database is open. False: the user gives up.
fn open_or_ask(mut open: impl FnMut() -> Result<(), Error>, mut ask: impl FnMut(&Error) -> Choice, mut show_folder: impl FnMut()) -> bool {
    while let Err(error) = open() {
        log::error!("The database does not open: {error}");
        loop {
            match ask(&error) {
                Choice::TryAgain => break,
                Choice::ShowFolder => show_folder(),
                Choice::Quit => return false,
            }
        }
    }
    true
}

fn check_still_there(database: &Path, was_there: &mut bool) -> Result<(), Error> {
    let is_there = database.try_exists()?;
    if *was_there && !is_there {
        return Err(Error::Io(ErrorKind::NotFound.into()));
    }
    *was_there |= is_there;
    Ok(())
}

/// Call it on the main thread, before the window is shown. False: nothing else of the app may start, it is about to end.
pub fn open(app: &AppHandle) -> bool {
    let folder = app.path().app_data_dir().map(|dir| crate::data_place::real(&dir)).unwrap_or_default();
    let database = folder.join("meeting_minutes.sqlite");
    // The user can move it while the question is open. Then it would look like the first launch, and Tandem would begin with
    // an empty one.
    let mut was_there = false;
    let is_open = open_or_ask(
        || {
            check_still_there(&database, &mut was_there)?;
            tauri::async_runtime::block_on(initialize_database_on_startup(app))
        },
        |error| ask(app, &text(error, &folder)),
        || show(&folder),
    );
    #[cfg(target_os = "macos")]
    if !is_open {
        app.cleanup_before_exit();
        std::process::exit(1);
    }
    is_open
}

/// Nothing of the app runs behind the question, so that nobody records a meeting that cannot be saved
#[cfg(target_os = "macos")]
fn ask(_app: &AppHandle, text: &str) -> Choice {
    match crate::data_place::ask(TITLE, text, &["Try Again", "Quit", "Show in Finder"]) {
        Some(0) => Choice::TryAgain,
        Some(2) => Choice::ShowFolder,
        _ => Choice::Quit,
    }
}

#[cfg(target_os = "macos")]
fn show(folder: &Path) {
    let database = folder.join("meeting_minutes.sqlite");
    let result = if database.exists() { std::process::Command::new("/usr/bin/open").arg("-R").arg(database).status() } else { std::process::Command::new("/usr/bin/open").arg(folder).status() };
    if let Err(e) = result {
        log::error!("The folder of the database is not shown: {e}");
    }
}

/// A question that waits for its answer would stop the program that shows it, so there is only a message, and the app ends
/// after that
#[cfg(not(target_os = "macos"))]
fn ask(app: &AppHandle, text: &str) -> Choice {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let end = app.clone();
    app.dialog().message(text).title(TITLE).kind(MessageDialogKind::Error).buttons(MessageDialogButtons::OkCustom("Quit".into())).show(move |_| end.exit(1));
    Choice::Quit
}

#[cfg(not(target_os = "macos"))]
fn show(_folder: &Path) {}

#[cfg(test)]
mod tests {
    use super::super::manager::{DatabaseManager, MIGRATIONS};
    use super::*;
    use sqlx::{sqlite::SqliteConnectOptions, ConnectOptions, Connection};

    /// What the user would read, with a real database in this folder
    async fn trouble(folder: &Path) -> (Trouble, String) {
        let error = DatabaseManager::new(folder.join("meeting_minutes.sqlite").to_str().unwrap(), "").await.err().expect("it does not open");
        (Trouble::of(&error, folder), text(&error, folder))
    }

    #[tokio::test]
    async fn the_message_says_what_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("meeting_minutes.sqlite");
        DatabaseManager::new(file.to_str().unwrap(), "").await.unwrap().cleanup().await.unwrap();
        let mut other = SqliteConnectOptions::new().filename(&file).connect().await.unwrap();

        // Another program does not disturb, unless this version has to change the tables first
        let newest = MIGRATIONS.iter().map(|own| own.version).max().unwrap();
        for change in ["CREATE TEMP TABLE kept AS SELECT * FROM _sqlx_migrations WHERE version = ?", "DELETE FROM _sqlx_migrations WHERE version = ?"] {
            sqlx::query(change).bind(newest).execute(&mut other).await.unwrap();
        }
        sqlx::query("BEGIN EXCLUSIVE").execute(&mut other).await.unwrap();
        let mut waiting = SqliteConnectOptions::new().filename(&file).busy_timeout(std::time::Duration::ZERO).connect().await.unwrap();
        let error = Error::from(MIGRATIONS.run(&mut waiting).await.unwrap_err());
        assert_eq!(Trouble::of(&error, dir.path()), Trouble::InUse, "{error:?}");
        waiting.close().await.unwrap();
        sqlx::query("ROLLBACK").execute(&mut other).await.unwrap();
        sqlx::query("INSERT INTO _sqlx_migrations SELECT * FROM kept").execute(&mut other).await.unwrap();

        // From a version of Tandem that does not exist yet
        sqlx::query("INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (?, 'later', 1, x'00', 0)").bind(newest + 1).execute(&mut other).await.unwrap();
        let (is, says) = trouble(dir.path()).await;
        assert_eq!(is, Trouble::Newer);
        assert!(says.contains("latest version of Tandem") && says.ends_with(dir.path().to_str().unwrap()), "{says}");
        sqlx::query("DELETE FROM _sqlx_migrations WHERE version = ?").bind(newest + 1).execute(&mut other).await.unwrap();
        other.close().await.unwrap();
        assert!(DatabaseManager::new(file.to_str().unwrap(), "").await.is_ok());

        std::fs::write(&file, "This is no database, but long enough to look like one. ".repeat(100)).unwrap();
        let (is, says) = trouble(dir.path()).await;
        assert_eq!(is, Trouble::Damaged);
        assert!(says.contains("not a database") && says.contains("Keep the renamed one"), "{says}");
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn the_message_names_the_copy_from_before_an_update() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("meeting_minutes.sqlite");
        let before = DatabaseManager::new(file.to_str().unwrap(), "").await.unwrap();
        crate::updates::copy::make(before.pool(), dir.path()).await.unwrap();
        before.cleanup().await.unwrap();
        // The new version has begun to change it, and was not ready
        std::fs::write(&file, "This is no database, but long enough to look like one. ".repeat(100)).unwrap();
        let (is, says) = trouble(dir.path()).await;
        assert!(is == Trouble::Damaged && says.contains("The copy is in the folder “before-update” there."), "{says}");
        crate::updates::copy::forget(dir.path());
        assert!(!trouble(dir.path()).await.1.contains("before-update"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_folder_without_permission_is_no_damage() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("meeting_minutes.sqlite");
        DatabaseManager::new(file.to_str().unwrap(), "").await.unwrap().cleanup().await.unwrap();
        // SQLite may still have the first one open
        let place = tempfile::tempdir().unwrap();
        let copy = place.path().join("meeting_minutes.sqlite");
        std::fs::copy(&file, &copy).unwrap();
        let allow = |path: &Path, mode: u32| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        allow(&copy, 0o000);
        assert_eq!(trouble(place.path()).await.0, Trouble::Refused);
        allow(&copy, 0o600);
        // Nor is a folder that nobody may enter a first launch
        allow(place.path(), 0o000);
        let error = check_still_there(&copy, &mut false).unwrap_err();
        let is = Trouble::of(&error, place.path());
        allow(place.path(), 0o700);
        assert_eq!(is, Trouble::Refused);
    }

    #[test]
    fn the_app_goes_on_only_with_a_database() {
        use std::cell::{Cell, RefCell};
        let error = || Error::Io(ErrorKind::StorageFull.into());
        // How often it fails, the answers, whether it goes on, how often it was tried and the folder was shown
        for (failures, answers, expected) in [
            (0, vec![], (true, 1, 0)),
            (2, vec![Choice::TryAgain, Choice::ShowFolder, Choice::TryAgain], (true, 3, 1)),
            (9, vec![Choice::ShowFolder, Choice::ShowFolder, Choice::Quit], (false, 1, 2)),
        ] {
            let (tries, shown, answers) = (Cell::new(0), Cell::new(0), RefCell::new(answers.into_iter()));
            let goes_on = open_or_ask(
                || {
                    tries.set(tries.get() + 1);
                    if tries.get() > failures { Ok(()) } else { Err(error()) }
                },
                |_| answers.borrow_mut().next().unwrap(),
                || shown.set(shown.get() + 1),
            );
            assert_eq!((goes_on, tries.get(), shown.get()), expected);
            assert!(answers.borrow_mut().next().is_none());
        }
        assert_eq!(Trouble::by_error(&error()), Trouble::Full);
    }

    #[test]
    fn a_database_that_is_moved_meanwhile_is_no_first_launch() {
        let dir = tempfile::tempdir().unwrap();
        let (database, mut was_there) = (dir.path().join("meeting_minutes.sqlite"), false);
        assert!(check_still_there(&database, &mut was_there).is_ok(), "the first launch");
        std::fs::write(&database, "").unwrap();
        assert!(check_still_there(&database, &mut was_there).is_ok());
        std::fs::remove_file(&database).unwrap();
        for _ in 0..2 {
            let error = check_still_there(&database, &mut was_there).unwrap_err();
            assert_eq!(Trouble::of(&error, dir.path()), Trouble::Gone);
        }
        std::fs::write(&database, "").unwrap();
        assert!(check_still_there(&database, &mut was_there).is_ok());
    }
}
