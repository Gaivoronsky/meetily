//! The database as it was before an update. The new version can change the tables, and the old one cannot open them after
//! that. So there is a copy until the new version has opened the database and has looked through it. Then it goes, also if
//! the update has not taken place: nothing that the user deletes may live on in it, above all no voice.

use crate::data_place::{database, files, DATABASE};
use anyhow::{bail, Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode};
use sqlx::{ConnectOptions, Connection, SqlitePool};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// In the folder of the data, and only this user can open it. SQLite can put files beside the copy.
const FOLDER: &str = "before-update";
/// The same until the copy is whole. If Tandem ends meanwhile, nobody needs it
const UNFINISHED: &str = "before-update.part";
/// Somebody can delete voices again and again
const TRIES: usize = 5;

pub fn is_there(data_dir: &Path) -> bool {
    data_dir.join(FOLDER).join(DATABASE).exists()
}

fn remove(folder: &Path) -> std::io::Result<()> {
    let mut tries = TRIES;
    loop {
        tries -= 1;
        match std::fs::remove_dir_all(folder) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            // SQLite has just put a file there
            Err(e) if e.kind() == ErrorKind::DirectoryNotEmpty && tries > 0 => {}
            result => return result,
        }
    }
}

/// Voices were erased, or there is no update. Also while the copy is being made: then `make` begins again.
pub fn forget(data_dir: &Path) {
    // In this order: `make` can give it the other name at this moment
    for name in [UNFINISHED, FOLDER] {
        if let Err(e) = remove(&data_dir.join(name)) {
            log::error!("The copy of the database from before an update stays: {e}");
        }
    }
}

/// Copies what the app sees at this moment, also what is only in the log of the database. Others can go on writing. A copy
/// that is there already goes only when the new one is whole: until then it can be the only good one.
pub async fn make(pool: &SqlitePool, data_dir: &Path) -> Result<()> {
    let (folder, unfinished) = (data_dir.join(FOLDER), data_dir.join(UNFINISHED));
    for _ in 0..TRIES {
        remove(&unfinished)?;
        files::make(&unfinished)?;
        let result = match write(pool, &unfinished).await {
            Ok(()) => remove(&folder).and_then(|()| files::rename(&unfinished, &folder)).map_err(Into::into),
            error => error,
        };
        if result.is_ok() {
            return result;
        }
        // Otherwise `forget` was here
        if unfinished.exists() {
            let _ = remove(&unfinished);
            return result;
        }
    }
    bail!("The voices of people are being deleted")
}

async fn write(pool: &SqlitePool, folder: &Path) -> Result<()> {
    let file = folder.join(DATABASE);
    // It leaves out the pages that are not used any more. See <https://www.sqlite.org/lang_vacuum.html>
    sqlx::query("VACUUM INTO ?").bind(file.to_str().context("The path is no text")?).execute(pool).await?;
    // As the database itself, in case it takes its place
    let options = SqliteConnectOptions::new().filename(&file).create_if_missing(false).journal_mode(SqliteJournalMode::Wal);
    options.connect().await?.close().await?;
    let folder = folder.to_path_buf();
    tokio::task::spawn_blocking(move || {
        database::read(&folder)?;
        files::sync_all(&folder)
    })
    .await?
}

/// After the database was opened. Deletes the copy, or says why it stays. Blocks, and takes as long as it takes to read the
/// whole database.
pub fn settle(data_dir: &Path) -> Option<&'static str> {
    // Tandem has ended while it wrote it, and nothing was replaced then
    let _ = remove(&data_dir.join(UNFINISHED));
    if !data_dir.join(FOLDER).exists() {
        return None;
    }
    let doubt = doubt(data_dir);
    match doubt {
        Some(why) => log::error!("The copy of the database from before the update stays: {why}"),
        None => forget(data_dir),
    }
    doubt
}

fn doubt(data_dir: &Path) -> Option<&'static str> {
    const FAULT: &str = "Tandem has found a fault in the database that it uses now.";
    // First of all, before the user can delete a meeting
    let now = database::read_quickly(data_dir);
    // A copy that nobody can read helps nobody
    let before = database::read_quickly(&data_dir.join(FOLDER)).ok()?;
    let Ok(now) = now else { return Some(FAULT) };
    // Somebody has taken the database away, and Tandem has begun with a new one. Old dictations go by themselves.
    if now.of("meetings") < before.of("meetings") || now.of("dictations") == 0 && before.of("dictations") > 0 {
        return Some("The database that Tandem uses now has less in it.");
    }
    database::read(data_dir).is_err().then_some(FAULT)
}

/// Where the copy is, to show it
pub fn place(data_dir: &Path) -> PathBuf {
    data_dir.join(FOLDER)
}

/// For the message that the database does not open
pub fn advice(data_dir: &Path) -> Option<String> {
    is_there(data_dir).then(|| {
        format!("Before the update Tandem has copied the database. The copy is in the folder “{FOLDER}” there. To go back, quit Tandem and install the version that you had before. Then move the database, with the files whose names begin in the same way, to another folder, and put the copy in its place.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::manager::DatabaseManager;
    use crate::voices::{erased, promise, Gone};
    use std::os::unix::fs::PermissionsExt;

    async fn database(dir: &Path) -> DatabaseManager {
        DatabaseManager::new(dir.join(DATABASE).to_str().unwrap(), "").await.unwrap()
    }

    async fn add_meetings(pool: &SqlitePool, ids: &[&str]) {
        for id in ids {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, '', '', '')").bind(id).execute(pool).await.unwrap();
        }
    }

    async fn settled(dir: &Path) -> Option<&'static str> {
        let dir = dir.to_path_buf();
        tokio::task::spawn_blocking(move || settle(&dir)).await.unwrap()
    }

    #[tokio::test]
    async fn the_copy_is_whole_while_the_app_goes_on_and_nobody_else_can_read_it() {
        let dir = tempfile::tempdir().unwrap();
        let app = database(dir.path()).await;
        add_meetings(app.pool(), &["a", "b"]).await;
        // These are only in the log of the database, and somebody is in the middle of a change
        let mut change = app.pool().begin().await.unwrap();
        sqlx::query("DELETE FROM meetings").execute(&mut *change).await.unwrap();
        assert!(std::fs::metadata(dir.path().join(format!("{DATABASE}-wal"))).unwrap().len() > 0);
        // What is left of an update that was broken off
        std::fs::create_dir(dir.path().join(UNFINISHED)).unwrap();
        std::fs::write(dir.path().join(UNFINISHED).join(DATABASE), "no database").unwrap();

        make(app.pool(), dir.path()).await.unwrap();
        change.commit().await.unwrap();
        let mode = std::fs::metadata(dir.path().join(FOLDER)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        // Nothing else is beside it, and it can take the place of the database
        let names: Vec<_> = std::fs::read_dir(dir.path().join(FOLDER)).unwrap().map(|file| file.unwrap().file_name()).collect();
        assert_eq!(names, [DATABASE]);
        assert!(!dir.path().join(UNFINISHED).exists());
        let copy = database(&dir.path().join(FOLDER)).await;
        let found: (i64, String) = sqlx::query_as("SELECT (SELECT COUNT(*) FROM meetings), journal_mode FROM pragma_journal_mode").fetch_one(copy.pool()).await.unwrap();
        assert_eq!(found, (2, "wal".to_string()));
    }

    #[tokio::test]
    async fn without_room_for_a_copy_there_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let app = database(dir.path()).await;
        // Something that cannot be deleted is in its place
        std::fs::write(dir.path().join(FOLDER), "").unwrap();
        assert!(make(app.pool(), dir.path()).await.is_err());
        std::fs::remove_file(dir.path().join(FOLDER)).unwrap();
        // The copy from before stays if there is no new one
        make(app.pool(), dir.path()).await.unwrap();
        app.pool().close().await;
        assert!(make(app.pool(), dir.path()).await.is_err());
        assert!(is_there(dir.path()) && !dir.path().join(UNFINISHED).exists());
    }

    #[tokio::test]
    async fn it_goes_when_the_new_version_has_looked_through_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let app = database(dir.path()).await;
        add_meetings(app.pool(), &["a", "b"]).await;
        assert_eq!(settled(dir.path()).await, None);
        make(app.pool(), dir.path()).await.unwrap();
        assert!(is_there(dir.path()) && advice(dir.path()).unwrap().contains(FOLDER));
        add_meetings(app.pool(), &["c"]).await;
        assert_eq!(settled(dir.path()).await, None);
        assert!(!dir.path().join(FOLDER).exists() && advice(dir.path()).is_none());
        // Tandem has ended while it wrote the copy
        for name in [UNFINISHED, FOLDER] {
            std::fs::create_dir(dir.path().join(name)).unwrap();
            std::fs::write(dir.path().join(name).join(DATABASE), "half of it").unwrap();
            assert_eq!(settled(dir.path()).await, None);
            assert!(!dir.path().join(name).exists());
        }
    }

    #[tokio::test]
    async fn it_stays_if_something_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let app = database(dir.path()).await;
        add_meetings(app.pool(), &["a", "b"]).await;
        make(app.pool(), dir.path()).await.unwrap();
        app.cleanup().await.unwrap();

        // The user has put the database away, and Tandem has begun with an empty one
        let (file, away) = (dir.path().join(DATABASE), dir.path().join("away.sqlite"));
        std::fs::rename(&file, &away).unwrap();
        let new = database(dir.path()).await;
        add_meetings(new.pool(), &["c"]).await;
        assert!(settled(dir.path()).await.unwrap().contains("less in it"));
        new.cleanup().await.unwrap();

        // It opens, but a page of it is damaged
        let mut bytes = std::fs::read(&away).unwrap();
        let end = bytes.len();
        bytes[end - 4096..].fill(0x5a);
        std::fs::write(&file, bytes).unwrap();
        assert!(settled(dir.path()).await.unwrap().contains("a fault"));
        // More of it is damaged, so that it cannot be copied. Then the good copy stays
        let mut bytes = std::fs::read(&file).unwrap();
        bytes[4096..].fill(0x5a);
        std::fs::write(&file, bytes).unwrap();
        let damaged = SqlitePool::connect_with(SqliteConnectOptions::new().filename(&file)).await.unwrap();
        assert!(make(&damaged, dir.path()).await.is_err());
        damaged.close().await;
        let copy = place(dir.path());
        assert_eq!(tokio::task::spawn_blocking(move || database::read_quickly(&copy).unwrap().of("meetings")).await.unwrap(), 2);

        std::fs::rename(&away, &file).unwrap();
        assert_eq!(settled(dir.path()).await, None);
        assert!(!is_there(dir.path()));
    }

    /// Whether the numbers of this voice, or the ID of its sample, are in any file of the copy
    fn has_voice(dir: &Path, which: usize) -> bool {
        let numbers = promise::voice(which).to_bytes();
        [UNFINISHED, FOLDER].iter().filter_map(|name| std::fs::read_dir(dir.join(name)).ok()).any(|files| {
            files.flatten().any(|file| std::fs::read(file.path()).unwrap().windows(64).any(|part| part == &numbers[..64]))
        })
    }

    #[tokio::test]
    async fn no_voice_lives_on_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let app = database(dir.path()).await;
        promise::add_meeting(app.pool(), dir.path(), None).await;
        make(app.pool(), dir.path()).await.unwrap();
        assert!(has_voice(dir.path(), 0) && has_voice(dir.path(), 1));

        let gone = crate::database::repositories::voice::VoicesRepository::delete_all(app.pool()).await.unwrap();
        assert_ne!(gone, Gone::default());
        erased(app.pool(), dir.path(), gone).await;
        assert!(!dir.path().join(FOLDER).exists());
        // What was deleted before is not in the next one
        make(app.pool(), dir.path()).await.unwrap();
        assert!(is_there(dir.path()) && !has_voice(dir.path(), 0) && !has_voice(dir.path(), 1));
    }

    #[tokio::test]
    async fn a_voice_that_is_erased_meanwhile_is_not_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let app = database(dir.path()).await;
        promise::add_meeting(app.pool(), dir.path(), None).await;
        let (pool, data_dir) = (app.pool().clone(), dir.path().to_path_buf());
        let erasing = tokio::spawn(async move {
            // As soon as the copy is begun
            while !data_dir.join(UNFINISHED).exists() {
                tokio::task::yield_now().await;
            }
            let gone = crate::database::repositories::voice::VoicesRepository::delete_all(&pool).await.unwrap();
            erased(&pool, &data_dir, gone).await;
        });
        make(app.pool(), dir.path()).await.unwrap();
        erasing.await.unwrap();
        // Either it was made again, or it was deleted after it was ready
        assert!(!has_voice(dir.path(), 0) && !has_voice(dir.path(), 1));
    }
}
