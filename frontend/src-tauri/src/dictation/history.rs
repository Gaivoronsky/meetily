//! Past dictations.

use super::segments::{self, Segment};
use crate::audio::recording_preferences::get_default_recordings_folder;
use serde::Serialize;
use sqlx::{SqliteExecutor, SqlitePool};
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Where the sound of dictations can be. The second folder is only for the time in which the first one cannot be written:
/// with the next start everything comes back from there.
pub fn sound_folders(data_dir: &Path) -> [PathBuf; 2] {
    let second = if cfg!(test) { data_dir.join("second") } else { get_default_recordings_folder().join("dictations") };
    [data_dir.join("dictations"), second]
}

/// The first of them that takes a file now, or the usual one if none does
pub fn writable_folder(data_dir: &Path) -> PathBuf {
    let [usual, second] = sound_folders(data_dir);
    let takes_files = |folder: &Path| std::fs::create_dir_all(folder).and_then(|_| tempfile::NamedTempFile::new_in(folder)).is_ok();
    if takes_files(&usual) || !takes_files(&second) { usual } else { second }
}

/// The file with the sound of a dictation, wherever it is
pub fn audio_path(data_dir: &Path, id: &str) -> PathBuf {
    let [usual, second] = sound_folders(data_dir).map(|folder| folder.join(format!("{id}.wav")));
    if !usual.is_file() && second.is_file() { second } else { usual }
}

/// Writes it into the first folder that takes it, and returns that folder.
pub fn save_audio(data_dir: &Path, id: &str, wav: &[u8]) -> std::io::Result<PathBuf> {
    let save = |folder: PathBuf| {
        let path = folder.join(format!("{id}.wav"));
        let saved = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&path, wav));
        saved.map(|_| folder).inspect_err(|e| {
            log::error!("The sound of a dictation was not saved: {}", e);
            // A full disk has taken only a part of it
            let _ = std::fs::remove_file(&path);
        })
    };
    let [usual, second] = sound_folders(data_dir);
    save(usual).or_else(|_| save(second))
}

pub fn remove_audio(data_dir: &Path, id: &str) -> std::io::Result<()> {
    let removed = sound_folders(data_dir).map(|folder| std::fs::remove_file(folder.join(format!("{id}.wav"))));
    let is_failure = |e: &std::io::Error| !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory);
    removed.into_iter().filter_map(Result::err).find(is_failure).map_or(Ok(()), Err)
}

/// After a start: the sound that is in the second folder goes to the others, as far as its dictation is still there.
pub async fn bring_back(pool: &SqlitePool, data_dir: &Path) -> sqlx::Result<()> {
    let [usual, second] = sound_folders(data_dir);
    let Ok(files) = std::fs::read_dir(&second) else { return Ok(()) };
    for path in files.flatten().map(|file| file.path()).filter(|path| path.extension().is_some_and(|kind| kind == "wav")) {
        let id = path.file_stem().unwrap_or_default().to_string_lossy();
        if uuid::Uuid::parse_str(&id).is_err() || get(pool, &id).await?.is_none() {
            continue;
        }
        let back = usual.join(format!("{id}.wav"));
        // They can be on different disks
        let moved = std::fs::create_dir_all(&usual).and_then(|_| std::fs::rename(&path, &back).or_else(|_| std::fs::copy(&path, &back).and_then(|_| std::fs::remove_file(&path))));
        if let Err(e) = moved {
            log::error!("The sound of a dictation is still in the second folder: {}", e);
            if path.is_file() {
                let _ = std::fs::remove_file(&back);
            }
        }
    }
    // Only if it is empty
    let _ = std::fs::remove_dir(&second);
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct Dictation {
    pub id: String,
    /// RFC 3339, UTC
    pub created_at: String,
    pub raw_text: String,
    pub result: Option<String>,
    pub error: Option<String>,
    pub mode_name: String,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub duration_ms: i64,
    pub voice_ms: i64,
    pub language_ms: Option<i64>,
    pub words: i64,
    pub voice_model: Option<String>,
    pub language_model: Option<String>,
    /// What the language model was asked, with the context
    pub prompt: Option<String>,
    /// JSON, see `segments::Segment`
    pub segments: Option<String>,
    /// The text of another program, without a sound. The command line can read a database from before this column.
    #[sqlx(default)]
    pub imported: bool,
    /// Of Meetily, when it has written the text. Older dictations have none.
    #[sqlx(default)]
    pub app_version: Option<String>,
    /// Where it began, see `Modes::place` and `NOWHERE`. Only for "Process again", so nobody else is told.
    #[serde(skip)]
    #[sqlx(default)]
    pub place: Option<String>,
    /// The mode was another one at this place than usually
    #[sqlx(default)]
    pub tuned: bool,
}

/// Shorter ones without a voice are not kept
const SHORTEST_SILENCE_MS: i64 = 3000;

impl Dictation {
    /// The shortcut was pressed, but nothing was said or drawn. A longer silence stays in the history, because its sound
    /// can show that the microphone was the wrong one.
    pub fn is_by_mistake(&self) -> bool {
        // Only a voice is given to a model. If that has written nothing, another one may still understand it.
        let is_silent = self.voice_model.is_none() && self.raw_text.trim().is_empty() && self.result.is_none();
        is_silent && self.error.is_none() && self.duration_ms < SHORTEST_SILENCE_MS
    }
}

#[derive(Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Stats {
    pub words: i64,
    pub duration_ms: i64,
}

/// In `error` while the text is being written. The page knows it too.
pub const PENDING: &str = "pending";

/// After a start nothing is being written any more.
pub async fn end_pending(pool: &SqlitePool) -> sqlx::Result<()> {
    sqlx::query("UPDATE dictations SET error = ? WHERE error = ?")
        .bind("Meetily was closed before this was written. Process it again.")
        .bind(PENDING)
        .execute(pool)
        .await?;
    Ok(())
}

/// Like `save`, but not if the user has deleted it meanwhile.
pub async fn update(pool: &SqlitePool, dictation: &Dictation) -> sqlx::Result<bool> {
    let exists = get(pool, &dictation.id).await?.is_some();
    if exists {
        save(pool, dictation).await?;
    }
    Ok(exists)
}

pub async fn save(pool: &SqlitePool, dictation: &Dictation) -> sqlx::Result<()> {
    insert(pool, "REPLACE", dictation).await.map(|_| ())
}

/// Returns false if there is one with this ID. It stays as it is.
pub async fn add(db: impl SqliteExecutor<'_>, dictation: &Dictation) -> sqlx::Result<bool> {
    insert(db, "IGNORE", dictation).await
}

async fn insert(db: impl SqliteExecutor<'_>, or: &str, dictation: &Dictation) -> sqlx::Result<bool> {
    let query = format!(
        "INSERT OR {or} INTO dictations (id, created_at, raw_text, result, error, mode_name, app_id, app_name,
         duration_ms, voice_ms, language_ms, words, voice_model, language_model, prompt, segments, imported, app_version, place, tuned)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    );
    let done = sqlx::query(&query)
    .bind(&dictation.id)
    .bind(&dictation.created_at)
    .bind(&dictation.raw_text)
    .bind(&dictation.result)
    .bind(&dictation.error)
    .bind(&dictation.mode_name)
    .bind(&dictation.app_id)
    .bind(&dictation.app_name)
    .bind(dictation.duration_ms)
    .bind(dictation.voice_ms)
    .bind(dictation.language_ms)
    .bind(dictation.words)
    .bind(&dictation.voice_model)
    .bind(&dictation.language_model)
    .bind(&dictation.prompt)
    .bind(&dictation.segments)
    .bind(dictation.imported)
    .bind(&dictation.app_version)
    .bind(&dictation.place)
    .bind(dictation.tuned)
    .execute(db)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Changes who has said something, and with it the text. `None` if there is no such dictation, or if it has no speakers
/// now, because it is being written again.
pub async fn change_speakers(pool: &SqlitePool, id: &str, change: impl FnOnce(&mut [Segment])) -> sqlx::Result<Option<Dictation>> {
    let Some(mut dictation) = get(pool, id).await? else { return Ok(None) };
    let old = dictation.segments.take();
    let mut segments: Vec<Segment> = old.as_deref().and_then(|json| serde_json::from_str(json).ok()).unwrap_or_default();
    if dictation.error.as_deref() == Some(PENDING) || segments.iter().all(|segment| segment.speaker.is_none()) {
        return Ok(None);
    }
    change(&mut segments);
    dictation.raw_text = segments::transcript(&segments);
    dictation.segments = serde_json::to_string(&segments).ok();
    // Not if it was written again meanwhile: the speakers are other ones then
    let done = sqlx::query("UPDATE dictations SET raw_text = ?, segments = ? WHERE id = ? AND segments = ?")
        .bind(&dictation.raw_text)
        .bind(&dictation.segments)
        .bind(id)
        .bind(old)
        .execute(pool)
        .await?;
    Ok((done.rows_affected() > 0).then_some(dictation))
}

pub async fn get(pool: &SqlitePool, id: &str) -> sqlx::Result<Option<Dictation>> {
    sqlx::query_as("SELECT * FROM dictations WHERE id = ?").bind(id).fetch_optional(pool).await
}

pub async fn ids(pool: &SqlitePool) -> sqlx::Result<HashSet<String>> {
    Ok(sqlx::query_scalar::<_, String>("SELECT id FROM dictations").fetch_all(pool).await?.into_iter().collect())
}

/// Newest first. An empty query finds all.
pub async fn list(pool: &SqlitePool, query: &str, limit: i64, offset: i64) -> sqlx::Result<Vec<Dictation>> {
    // SQLite compares other letters than A to Z only exactly, so here is no LIKE
    let query = query.trim().to_lowercase();
    if !query.is_empty() {
        let all: Vec<Dictation> = sqlx::query_as("SELECT * FROM dictations ORDER BY created_at DESC, id").fetch_all(pool).await?;
        let has = |text: &Option<String>| text.as_ref().is_some_and(|text| text.to_lowercase().contains(&query));
        let found = all.into_iter().filter(|d| d.raw_text.to_lowercase().contains(&query) || has(&d.result) || has(&d.app_name));
        return Ok(found.skip(offset as usize).take(limit as usize).collect());
    }
    sqlx::query_as("SELECT * FROM dictations ORDER BY created_at DESC, id LIMIT ? OFFSET ?")
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await
}

pub async fn delete(pool: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let done = sqlx::query("DELETE FROM dictations WHERE id = ?").bind(id).execute(pool).await?;
    Ok(done.rows_affected() > 0)
}

/// Returns the IDs of what was deleted.
pub async fn delete_before(pool: &SqlitePool, created_at: &str) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("DELETE FROM dictations WHERE created_at < ? RETURNING id").bind(created_at).fetch_all(pool).await
}

#[derive(Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Day {
    /// Where the user is, as "2026-12-29"
    pub day: String,
    pub words: i64,
    pub duration_ms: i64,
    pub count: i64,
}

#[derive(Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Place {
    pub app_id: Option<String>,
    pub app_name: String,
    pub words: i64,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Report {
    pub days: Vec<Day>,
    pub places: Vec<Place>,
}

/// Files have a name and no program. They were not dictated. Of some imported ones nobody knows how long they took.
const DICTATED: &str = "words > 0 AND duration_ms > 0 AND (app_id IS NOT NULL OR app_name IS NULL)";

pub async fn report(pool: &SqlitePool) -> sqlx::Result<Report> {
    // Every day has its own offset from UTC
    let days = format!(
        "SELECT date(created_at, 'localtime') AS day, SUM(words) AS words, SUM(duration_ms) AS duration_ms, COUNT(*) AS count
         FROM dictations WHERE {DICTATED} GROUP BY day ORDER BY day DESC"
    );
    let days = sqlx::query_as(&days).fetch_all(pool).await?;
    let places = format!(
        "SELECT MAX(app_id) AS app_id, app_name, SUM(words) AS words FROM dictations
         WHERE {DICTATED} AND app_name IS NOT NULL AND app_id IS NOT NULL GROUP BY app_name ORDER BY words DESC LIMIT 6"
    );
    let places = sqlx::query_as(&places).fetch_all(pool).await?;
    Ok(Report { days, places })
}

/// Seconds of work for one second of sound, from the last long dictations with this voice model
pub async fn voice_cost(pool: &SqlitePool, model: &str) -> sqlx::Result<Option<f64>> {
    // In short ones the start of the model counts more than its speed. With an error another model may have been tried.
    sqlx::query_scalar(
        "SELECT CAST(SUM(voice_ms) AS REAL) / SUM(duration_ms) FROM (SELECT voice_ms, duration_ms FROM dictations
         WHERE voice_model = ? AND duration_ms >= 10000 AND voice_ms > 0 AND error IS NULL ORDER BY created_at DESC LIMIT 5)",
    )
    .bind(model)
    .fetch_one(pool)
    .await
}

pub async fn stats(pool: &SqlitePool) -> sqlx::Result<Stats> {
    let query = format!("SELECT COALESCE(SUM(words), 0) AS words, COALESCE(SUM(duration_ms), 0) AS duration_ms FROM dictations WHERE {DICTATED}");
    sqlx::query_as(&query).fetch_one(pool).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_short_silence_is_a_mistake() {
        let short = Dictation { duration_ms: 900, ..Default::default() };
        assert!(short.is_by_mistake());
        assert!(!Dictation { duration_ms: 3000, ..short.clone() }.is_by_mistake());
        assert!(!Dictation { raw_text: "Yes".into(), ..short.clone() }.is_by_mistake());
        // There was a voice, but the model has not understood it
        assert!(!Dictation { voice_model: Some("Whisper base".into()), ..short.clone() }.is_by_mistake());
        // Something was drawn, it is still being written, or nobody knows what was said
        for (raw_text, error) in [("[image 1]", None), ("", Some(PENDING)), ("", Some("The model is not there"))] {
            assert!(!Dictation { raw_text: raw_text.into(), error: error.map(str::to_string), ..short.clone() }.is_by_mistake());
        }
    }

    const APP_VERSION: &str = include_str!("../../migrations/20270323000000_add_app_version_to_dictations.sql");
    const PLACE: &str = include_str!("../../migrations/20270401000000_add_place_to_dictations.sql");

    async fn pool() -> SqlitePool {
        let pool = older_pool().await;
        for migration in [APP_VERSION, PLACE] {
            sqlx::raw_sql(migration).execute(&pool).await.unwrap();
        }
        pool
    }

    async fn older_pool() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        for migration in [
            include_str!("../../migrations/20261229000000_add_dictations.sql"),
            include_str!("../../migrations/20261230000000_add_models_to_dictations.sql"),
            include_str!("../../migrations/20270116093000_add_imported_to_dictations.sql"),
        ] {
            sqlx::raw_sql(migration).execute(&pool).await.unwrap();
        }
        pool
    }

    #[tokio::test]
    async fn older_dictations_have_no_version_and_no_place() {
        let pool = older_pool().await;
        sqlx::raw_sql("INSERT INTO dictations (id, created_at, raw_text, mode_name, duration_ms, voice_ms, words) VALUES ('old', '2026-12-01T10:00:00+00:00', 'Yes', 'Note', 900, 90, 1)").execute(&pool).await.unwrap();
        // The command line can come before the first start of the new app
        let old = list(&pool, "", 1, 0).await.unwrap().remove(0);
        for migration in [APP_VERSION, PLACE] {
            sqlx::raw_sql(migration).execute(&pool).await.unwrap();
        }
        assert_eq!(get(&pool, "old").await.unwrap().unwrap(), old);
        assert_eq!((old.raw_text.as_str(), &old.app_version, &old.place, old.tuned), ("Yes", &None, &None, false));
        let new = Dictation { id: "new".into(), app_version: Some("0.5.0".into()), place: Some("mail.example.com".into()), tuned: true, ..old };
        save(&pool, &new).await.unwrap();
        assert_eq!(get(&pool, "new").await.unwrap().unwrap(), new);
        // The place is only for writing it again
        let told = serde_json::to_string(&new).unwrap();
        assert!(told.contains("\"tuned\":true") && !told.contains("mail.example.com"), "{told}");
    }

    #[tokio::test]
    async fn sound_that_the_folder_does_not_take_is_kept_elsewhere_and_comes_back() {
        let (pool, dir) = (pool().await, tempfile::tempdir().unwrap());
        let [usual, second] = sound_folders(dir.path());
        let ids: Vec<String> = (0..3).map(|_| uuid::Uuid::new_v4().to_string()).collect();
        assert_eq!(writable_folder(dir.path()), usual);
        assert_eq!(save_audio(dir.path(), &ids[0], b"first").unwrap(), usual);
        assert!(!second.exists(), "nobody needs it");

        // The folder is broken
        std::fs::remove_dir_all(&usual).unwrap();
        std::fs::write(&usual, "a file").unwrap();
        assert_eq!(writable_folder(dir.path()), second);
        for id in &ids[1..] {
            assert_eq!(save_audio(dir.path(), id, id.as_bytes()).unwrap(), second);
            // It can be played there
            assert_eq!(std::fs::read(audio_path(dir.path(), id)).unwrap(), id.as_bytes());
        }
        save(&pool, &Dictation { id: ids[1].clone(), ..Default::default() }).await.unwrap();
        bring_back(&pool, dir.path()).await.unwrap();
        assert_eq!(audio_path(dir.path(), &ids[1]), second.join(format!("{}.wav", ids[1])), "it is lost while the folder is still broken");

        std::fs::remove_file(&usual).unwrap();
        std::fs::write(second.join("mine.wav"), "of the user").unwrap();
        bring_back(&pool, dir.path()).await.unwrap();
        let back = audio_path(dir.path(), &ids[1]);
        assert_eq!((back.parent().unwrap(), std::fs::read(&back).unwrap()), (usual.as_path(), ids[1].clone().into_bytes()));
        // What belongs to no dictation stays where it is
        assert!(second.join(format!("{}.wav", ids[2])).is_file() && second.join("mine.wav").is_file());

        // A deleted dictation leaves nothing in either folder
        ids[1..].iter().for_each(|id| remove_audio(dir.path(), id).unwrap());
        assert!(remove_audio(dir.path(), &ids[0]).is_ok(), "one that is gone is no failure");
        std::fs::remove_file(second.join("mine.wav")).unwrap();
        bring_back(&pool, dir.path()).await.unwrap();
        assert!(!second.exists() && std::fs::read_dir(&usual).unwrap().count() == 0);
    }

    #[tokio::test]
    async fn a_name_of_a_speaker_is_in_the_text() {
        let pool = pool().await;
        let segments = r#"[{"start":0.0,"end":1.0,"text":"Hello.","speaker":"1"},{"start":1.0,"end":2.0,"text":"Yes.","speaker":"2"}]"#;
        let talk = Dictation { id: "talk".into(), raw_text: "Speaker 1: Hello.\nSpeaker 2: Yes.".into(), segments: Some(segments.into()), words: 6, ..Default::default() };
        save(&pool, &talk).await.unwrap();
        let named = change_speakers(&pool, "talk", |segments| segments::rename(segments, "2", "Anna")).await.unwrap().unwrap();
        assert_eq!(named.raw_text, "Speaker 1: Hello.\nAnna: Yes.");
        assert_eq!(get(&pool, "talk").await.unwrap(), Some(named.clone()));
        assert_eq!((named.words, named.segments.unwrap().matches("Anna").count()), (6, 1));
        assert_eq!(list(&pool, "anna", 10, 0).await.unwrap().len(), 1);
        // One person, one that is being written, and one that is gone
        let alone = Dictation { id: "alone".into(), raw_text: "Hello.".into(), segments: Some(r#"[{"start":0,"end":1,"text":"Hello.","speaker":null}]"#.into()), ..Default::default() };
        save(&pool, &alone).await.unwrap();
        save(&pool, &Dictation { id: "pending".into(), error: Some(PENDING.into()), ..talk }).await.unwrap();
        for id in ["alone", "pending", "gone"] {
            assert_eq!(change_speakers(&pool, id, |_| panic!("{id}")).await.unwrap(), None);
        }
        assert_eq!(get(&pool, "alone").await.unwrap(), Some(alone));
    }

    #[tokio::test]
    async fn dictations_are_kept_newest_first() {
        let pool = pool().await;
        let dictation = |id: &str, day: u8| Dictation {
            id: id.into(),
            created_at: format!("2026-12-{day:02}T10:00:00Z"),
            raw_text: "two words".into(),
            result: None,
            error: None,
            mode_name: "Voice to text".into(),
            app_id: None,
            app_name: None,
            duration_ms: 1500,
            voice_ms: 90,
            language_ms: None,
            words: 2,
            voice_model: Some("TinyASR".into()),
            language_model: None,
            prompt: None,
            segments: None,
            imported: false,
            app_version: Some("0.5.0".into()),
            place: None,
            tuned: false,
        };
        assert_eq!(stats(&pool).await.unwrap(), Stats { words: 0, duration_ms: 0 });
        save(&pool, &dictation("old", 1)).await.unwrap();
        save(&pool, &dictation("new", 2)).await.unwrap();
        let again = Dictation { result: Some("Two words.".into()), ..dictation("old", 1) };
        save(&pool, &again).await.unwrap();
        assert_eq!(list(&pool, "", 10, 0).await.unwrap(), [dictation("new", 2), again]);
        assert_eq!(stats(&pool).await.unwrap(), Stats { words: 4, duration_ms: 3000 });
        let late = Dictation { created_at: "2026-12-02T22:30:00Z".into(), app_id: Some("a".into()), app_name: Some("A".into()), ..dictation("late", 2) };
        save(&pool, &late).await.unwrap();
        // A file was not dictated
        save(&pool, &Dictation { app_name: Some("talk.mp3".into()), words: 9000, ..dictation("file", 2) }).await.unwrap();
        assert_eq!(stats(&pool).await.unwrap().words, 6);
        let report = report(&pool).await.unwrap();
        let day = |time: &str| chrono::DateTime::parse_from_rfc3339(time).unwrap().with_timezone(&chrono::Local).format("%Y-%m-%d").to_string();
        let mut expected = ["2026-12-02T22:30:00Z", "2026-12-02T10:00:00Z", "2026-12-01T10:00:00Z"].map(day).to_vec();
        expected.dedup();
        assert_eq!(report.days.iter().map(|day| day.day.clone()).collect::<Vec<_>>(), expected);
        assert_eq!(report.days.iter().map(|day| day.words).sum::<i64>(), 6);
        assert!(delete(&pool, "file").await.unwrap());
        assert_eq!(report.places, [Place { app_id: Some("a".into()), app_name: "A".into(), words: 2 }]);
        assert!(delete(&pool, "late").await.unwrap());
        assert_eq!(voice_cost(&pool, "TinyASR").await.unwrap(), None);
        for (id, voice_ms, error) in [("long", 6000, None), ("longer", 2000, None), ("failed", 60_000, Some("No answer.".into()))] {
            save(&pool, &Dictation { duration_ms: 20_000, voice_ms, error, ..dictation(id, 5) }).await.unwrap();
        }
        assert_eq!(voice_cost(&pool, "TinyASR").await.unwrap(), Some(0.2));
        for id in ["long", "longer", "failed"] {
            assert!(delete(&pool, id).await.unwrap());
        }
        let pending = Dictation { error: Some(PENDING.into()), place: Some("example.com".into()), ..dictation("pending", 4) };
        assert!(!update(&pool, &pending).await.unwrap());
        save(&pool, &pending).await.unwrap();
        end_pending(&pool).await.unwrap();
        let ended = get(&pool, "pending").await.unwrap().unwrap();
        // The user is told to process it again, and that needs the place
        assert!(ended.error.unwrap().contains("closed") && ended.place == pending.place);
        assert!(update(&pool, &dictation("pending", 4)).await.unwrap());
        assert!(delete(&pool, "pending").await.unwrap());
        let russian = Dictation { raw_text: "Добрый День".into(), ..dictation("russian", 3) };
        save(&pool, &russian).await.unwrap();
        assert_eq!(list(&pool, "добрый день", 10, 0).await.unwrap(), [russian.clone()]);
        assert_eq!(get(&pool, "russian").await.unwrap(), Some(russian));
        assert_eq!(delete_before(&pool, "2026-12-01T12:00:00Z").await.unwrap(), ["old"]);
        save(&pool, &dictation("old", 1)).await.unwrap();
        assert!(delete(&pool, "old").await.unwrap() && !delete(&pool, "old").await.unwrap());
    }
}
