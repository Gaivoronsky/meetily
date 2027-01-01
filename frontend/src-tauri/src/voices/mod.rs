//! The voices of people, so that Tandem knows them in the next meeting.
//!
//! - `fingerprint`: the voice of a speaker as numbers that can be compared, and a clip of it
//! - `matching`: whose voice it is, by the likeness to the samples
//! - `recognition`: the names of known people in the text of a meeting that is just being written
//! - `files`: the clips. The rest of a sample is in the database, see `database::repositories::voice`.
//! - `commands`: what the user can do with samples
//!
//! A voice is the most private thing that Tandem keeps. Nothing of it goes into a log, and nothing with a fingerprint has
//! `Debug`.

pub mod commands;
pub mod files;
pub mod fingerprint;
pub mod matching;
#[cfg(test)]
pub(crate) mod promise;
pub mod recognition;

use crate::database::repositories::voice::VoicesRepository;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection, SqlitePool};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// The IDs of samples that are not in the database any more. Whoever changes the database gives them on, up to whoever
/// commits: a clip that is removed before the commit would be missing if that fails.
#[must_use = "the clips of these samples have to go too, after the commit: see `voices::erased`"]
#[derive(Debug, Default, PartialEq)]
pub struct Gone(pub Vec<String>);

impl Gone {
    pub fn extend(&mut self, more: Gone) {
        self.0.extend(more.0);
    }
}

/// The folder with all data, where the database is too. It can be a link to another disk, see `data_place`.
pub fn data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| format!("Application data is unavailable: {}", e))
}

/// Does something that can change samples, or what is said about whose voice a speaker has. The pages are told if it has, with
/// an event that says nothing about it. Every command that can do that goes through here.
pub async fn watched<R: Runtime, T>(app: &AppHandle<R>, pool: &SqlitePool, change: impl Future<Output = T>) -> T {
    let (result, is_changed) = compared(pool, change).await;
    if is_changed {
        let _ = app.emit("voices-changed", ());
    }
    result
}

/// What it gives, and whether samples or answers are other ones after it
async fn compared<T>(pool: &SqlitePool, change: impl Future<Output = T>) -> (T, bool) {
    let before = state(pool).await.ok();
    let result = change.await;
    let is_same = before.is_some() && before == state(pool).await.ok();
    (result, !is_same)
}

/// Whose samples there are and from where, and all answers. Not what a change has touched: the database drops rows by itself
/// if a person or a meeting is deleted.
async fn state(pool: &SqlitePool) -> sqlx::Result<Vec<(String, String, Option<String>, Option<String>, Option<bool>)>> {
    sqlx::query_as(
        "SELECT id, person_id, meeting_id, NULL, NULL FROM voices
         UNION ALL SELECT meeting_id, speaker_key, person_id, state, is_user FROM voice_answers",
    )
    .fetch_all(pool)
    .await
}

/// After the commit that has taken these samples out of the database. When this is done, the clips are gone, and so is a copy
/// of the database for an update. The log of the database still has the rows: it is emptied in the background, and nobody
/// waits for that.
pub async fn erased(pool: &SqlitePool, data_dir: &Path, gone: Gone) {
    let Gone(ids) = gone;
    if ids.is_empty() {
        return;
    }
    #[cfg(target_os = "macos")]
    crate::updates::copy::forget(data_dir);
    let dir = data_dir.to_path_buf();
    if let Err(e) = tokio::task::spawn_blocking(move || files::remove(&dir, &ids)).await {
        log::error!("The clips of samples were not removed: {}", e);
    }
    let options = pool.connect_options();
    tokio::spawn(async move { empty_log(&options).await });
}

/// After the database was opened: finishes what the app could not erase before it ended. In the background, because a disk
/// can be slow.
pub fn start(app: &AppHandle, pool: &SqlitePool) {
    let Ok(dir) = data_dir(app) else { return };
    let pool = pool.clone();
    tauri::async_runtime::spawn(async move { tidy_up(&pool, dir).await });
}

async fn tidy_up(pool: &SqlitePool, data_dir: PathBuf) {
    let since = SystemTime::now();
    match VoicesRepository::ids(pool).await {
        Ok(known) => {
            if let Err(e) = tokio::task::spawn_blocking(move || files::sweep(&data_dir, &known, since)).await {
                log::error!("The folder of the voices was not tidied up: {}", e);
            }
        }
        // Every clip would look as if it had no row
        Err(e) => log::warn!("The samples of voices cannot be read: {}", e),
    }
    empty_log(&pool.connect_options()).await;
}

const TRIES: usize = 5;
const PAUSE: Duration = Duration::from_secs(3);

/// Every connection overwrites what it deletes, see `DatabaseManager::new`. But that is done in the log of the database, and
/// the file and the log have the old pages until the log is written into the file and cut off.
async fn empty_log(options: &SqliteConnectOptions) {
    for attempt in 0..TRIES {
        if attempt > 0 {
            tokio::time::sleep(PAUSE).await;
        }
        match try_to_empty_log(options).await {
            Ok(true) => return,
            Ok(false) => {}
            Err(e) => log::warn!("The log of the database was not emptied: {}", e),
        }
    }
    log::warn!("The log of the database is in use, so deleted samples can still be in it. The next start tries it again.");
}

/// Whether it is empty now. Over a connection of its own that does not wait for others: SQLite lets nobody write as long as
/// this waits, and a connection of the pool would be missing somewhere else.
async fn try_to_empty_log(options: &SqliteConnectOptions) -> sqlx::Result<bool> {
    let mut db = options.clone().busy_timeout(Duration::ZERO).connect().await?;
    // It tells in the first column that somebody reads or writes, and not as an error
    let (is_busy, _, _): (i64, i64, i64) = sqlx::query_as("PRAGMA wal_checkpoint(TRUNCATE)").fetch_one(&mut db).await?;
    db.close().await?;
    Ok(is_busy == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::manager::DatabaseManager;
    use crate::database::repositories::meeting::MeetingsRepository;
    use crate::database::repositories::person::PeopleRepository;
    use crate::database::repositories::speaker::Who;
    use crate::database::repositories::voice::{made_up, NewVoice};
    use fingerprint::Fingerprint;
    use std::collections::HashSet;

    const DATABASE: &str = "meeting_minutes.sqlite";

    /// As the app opens it, with Anna and Boris and the meeting `m`
    async fn database(dir: &Path) -> SqlitePool {
        let pool = DatabaseManager::new(dir.join(DATABASE).to_str().unwrap(), "").await.unwrap().pool().clone();
        made_up::add_meeting(&pool, "m").await;
        made_up::add_people(&pool, &["anna", "boris"]).await;
        pool
    }

    /// Numbers that are nowhere else, as many as a real one has. They are not 0, which is in every file.
    fn made_up_voice(seed: u32) -> Fingerprint {
        Fingerprint { numbers: (0..512).map(|i| f32::from_bits(0x3e00_0000 + seed * 0x1_0000 + i)).collect(), seconds: 20.0 }
    }

    /// Saves the clip and the row, as after a click
    async fn remember(pool: &SqlitePool, dir: &Path, person: &str, voice: &Fingerprint) -> String {
        let id = files::new_id();
        files::save(dir, &id, &[0.1; 1600]).unwrap();
        let mut connection = pool.acquire().await.unwrap();
        let gone = VoicesRepository::add(&mut connection, &NewVoice { id: &id, person_id: person, meeting_id: "m", fingerprint: voice, model: "made-up" }).await.unwrap();
        assert_eq!(gone, Gone::default());
        id
    }

    /// Whether a part of these numbers is in the database file or in its log, also in a page that is not used any more
    fn is_in_files(dir: &Path, voice: &Fingerprint) -> bool {
        let bytes = voice.to_bytes();
        let parts: HashSet<&[u8]> = bytes.chunks_exact(8).collect();
        [DATABASE.to_string(), format!("{DATABASE}-wal")].iter().any(|name| match std::fs::read(dir.join(name)) {
            Ok(content) => content.windows(8).any(|part| parts.contains(part)),
            // SQLite removes its log when it is closed
            Err(e) => {
                assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
                false
            }
        })
    }

    /// Waits for what goes on in the background
    async fn is_erased(dir: &Path, voice: &Fingerprint) {
        let gone = async {
            while is_in_files(dir, voice) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(60), gone).await.expect("the voice is still in the files");
    }

    #[tokio::test]
    async fn nothing_of_a_deleted_sample_is_left_in_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let pool = database(dir.path()).await;
        // As `meetily --mcp` between two answers
        let mut other = pool.connect_options().as_ref().clone().connect().await.unwrap();
        let _: i64 = sqlx::query_scalar("SELECT count(*) FROM people").fetch_one(&mut other).await.unwrap();
        let (voice, kept) = (made_up_voice(1), made_up_voice(2));
        // The other one first: then its row does not take the place of the deleted one
        let kept_id = remember(&pool, dir.path(), "boris", &kept).await;
        let id = remember(&pool, dir.path(), "anna", &voice).await;
        // It is in the file itself, and not only in the log
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(&pool).await.unwrap();
        assert!(is_in_files(dir.path(), &voice) && files::path(dir.path(), &id).unwrap().is_file());

        let gone = VoicesRepository::delete(&pool, &id).await.unwrap();
        assert_eq!(gone, Gone(vec![id.clone()]));
        erased(&pool, dir.path(), gone).await;
        assert!(!files::path(dir.path(), &id).unwrap().exists());
        is_erased(dir.path(), &voice).await;
        assert!(is_in_files(dir.path(), &kept) && files::path(dir.path(), &kept_id).unwrap().is_file());
        other.close().await.unwrap();
    }

    #[tokio::test]
    async fn the_pages_are_told_only_if_something_about_voices_has_changed() {
        let dir = tempfile::tempdir().unwrap();
        let pool = database(dir.path()).await;
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, speaker) VALUES ('a', 'm', 'Hello', '', 'spk_0'), ('b', 'm', 'Hello', '', 'spk_1')")
            .execute(&pool).await.unwrap();
        made_up::add_people(&pool, &["vera"]).await;
        let name = |key: &'static str, person: &str| {
            let (pool, who) = (pool.clone(), Who::Person { id: person.into() });
            async move { compared(&pool, made_up::say_who(&pool, "m", key, &who)).await }
        };
        // Nobody has a voice
        assert!(!name("spk_0", "anna").await.1);
        made_up::add_sample(&pool, "a", "anna", "m", 1).await;
        made_up::add_answers(&pool, &["m spk_1 ask vera"]).await;
        assert!(!name("spk_0", "anna").await.1);
        assert!(!compared(&pool, PeopleRepository::rename(&pool, "anna", "Maria")).await.1);
        // A question has its answer
        assert!(name("spk_1", "vera").await.1);
        // The sample is that of somebody else, is without a meeting, or is gone
        let (merged, is_changed) = compared(&pool, PeopleRepository::merge(&pool, "anna", "vera")).await;
        assert!(merged.unwrap().1 == Gone::default() && is_changed);
        assert!(compared(&pool, MeetingsRepository::delete_meeting(&pool, "m")).await.1);
        assert!(compared(&pool, PeopleRepository::delete(&pool, "vera")).await.1);
        assert!(!compared(&pool, PeopleRepository::delete(&pool, "boris")).await.1);
        // If nobody can say it, they look themselves
        sqlx::query("DROP TABLE voice_answers").execute(&pool).await.unwrap();
        assert!(compared(&pool, async {}).await.1);
    }

    #[tokio::test]
    async fn no_copy_stays_after_many_changes() {
        let dir = tempfile::tempdir().unwrap();
        let pool = database(dir.path()).await;
        for meeting in 0..12 {
            made_up::add_meeting(&pool, &format!("m{meeting}")).await;
        }
        let voices: Vec<Fingerprint> = (0..24).map(made_up_voice).collect();
        let mut connection = pool.acquire().await.unwrap();
        let mut gone = Gone::default();
        for (i, voice) in voices.iter().enumerate() {
            let (id, meeting) = (files::new_id(), format!("m{}", i / 2));
            let new = NewVoice { id: &id, person_id: ["anna", "boris"][i % 2], meeting_id: &meeting, fingerprint: voice, model: "made-up" };
            gone.extend(VoicesRepository::add(&mut connection, &new).await.unwrap());
            if i == 9 {
                // Another model has come
                let other = Fingerprint { numbers: vec![0.5; 192], seconds: 20.0 };
                VoicesRepository::replace_fingerprint(&mut connection, &id, &other, "newer").await.unwrap();
            }
        }
        drop(connection);
        // The two oldest of each
        assert_eq!(gone.0.len(), 4);
        gone.extend(VoicesRepository::delete_all(&pool).await.unwrap());
        assert_eq!(gone.0.len(), 24);
        erased(&pool, dir.path(), gone).await;
        for voice in &voices {
            is_erased(dir.path(), voice).await;
        }
    }

    #[tokio::test]
    async fn an_erasure_waits_for_a_reader_and_nobody_waits_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let pool = database(dir.path()).await;
        let voice = made_up_voice(1);
        let id = remember(&pool, dir.path(), "anna", &voice).await;
        let options = pool.connect_options().as_ref().clone().busy_timeout(Duration::from_secs(120));
        let mut other = options.connect().await.unwrap();
        let mut reading = other.begin().await.unwrap();
        let _: i64 = sqlx::query_scalar("SELECT count(*) FROM voices").fetch_one(&mut *reading).await.unwrap();

        let gone = VoicesRepository::delete(&pool, &id).await.unwrap();
        // All connections of the app are in use
        let mut busy = Vec::new();
        while busy.len() < pool.options().get_max_connections() as usize {
            busy.push(pool.acquire().await.unwrap());
        }
        assert!(!try_to_empty_log(&pool.connect_options()).await.unwrap());
        erased(&pool, dir.path(), gone).await;
        assert!(is_in_files(dir.path(), &voice));
        // Somebody writes meanwhile
        sqlx::query("UPDATE people SET name = 'Vera' WHERE id = 'boris'").execute(&mut *busy[0]).await.unwrap();
        reading.rollback().await.unwrap();
        is_erased(dir.path(), &voice).await;
    }

    #[tokio::test]
    async fn the_next_start_finishes_what_was_not_erased() {
        let dir = tempfile::tempdir().unwrap();
        let pool = database(dir.path()).await;
        let (voice, kept) = (made_up_voice(1), made_up_voice(2));
        let kept_id = remember(&pool, dir.path(), "boris", &kept).await;
        let id = remember(&pool, dir.path(), "anna", &voice).await;
        // The app has ended after the commit
        let _ = VoicesRepository::delete(&pool, &id).await.unwrap();
        let clip = |id: &str| files::path(dir.path(), id).unwrap();
        assert!(is_in_files(dir.path(), &voice) && clip(&id).is_file());
        for id in [&id, &kept_id] {
            std::fs::File::options().write(true).open(clip(id)).unwrap().set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap();
        }
        // Its row comes in a moment
        let new_id = files::new_id();
        files::save(dir.path(), &new_id, &[0.1; 1600]).unwrap();

        tidy_up(&pool, dir.path().to_path_buf()).await;
        assert!(!clip(&id).exists() && clip(&new_id).is_file());
        assert!(clip(&kept_id).is_file());
        assert!(!is_in_files(dir.path(), &voice) && is_in_files(dir.path(), &kept));

        // If nobody can say which samples there are, all clips stay
        sqlx::query("ALTER TABLE voices RENAME TO gone").execute(&pool).await.unwrap();
        tidy_up(&pool, dir.path().to_path_buf()).await;
        assert!(clip(&kept_id).is_file());
    }
}
