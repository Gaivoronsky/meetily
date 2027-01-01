//! Tauri commands for the speakers of a saved meeting, and for the models that find them.

use crate::api::TranscriptSegment;
use crate::audio::common::write_transcripts_json;
use crate::database::repositories::meeting::MeetingsRepository;
use crate::database::repositories::speaker::{MeetingSpeaker, Seen, SpeakersRepository, Who};
use crate::people::explain;
use crate::state::AppState;
use crate::tasks;
use crate::voices;
use super::models;
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};
use tauri::{command, AppHandle, Emitter, Runtime, State};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

/// The page then loads the lines anew too, see `CHANGED_MEANWHILE` in lib/speakers.ts.
pub(crate) const DOES_NOT_FIT: &str = "This was changed meanwhile. Look at the speakers again.";
const NOT_LOADED: &str = "The speakers could not be loaded.";

#[command]
pub async fn get_meeting_speakers(
    meeting_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<MeetingSpeaker>, String> {
    SpeakersRepository::list(state.db_manager.pool(), &meeting_id)
        .await
        .map_err(|e| explain(e, NOT_LOADED))
}

/// `line_id`: some line that the user sees, see `Seen`
#[command]
pub async fn name_meeting_speaker<R: Runtime>(
    app: AppHandle<R>,
    meeting_id: String,
    line_id: String,
    speaker_key: String,
    who: Who,
    state: State<'_, AppState>,
) -> Result<Vec<MeetingSpeaker>, String> {
    let (pool, data_dir) = (state.db_manager.pool(), voices::data_dir(&app)?);
    let seen = Seen { meeting_id: &meeting_id, line_id: &line_id };
    let speakers = voices::watched(&app, pool, name_speaker(pool, &data_dir, seen, &speaker_key, &who)).await?;
    tasks::changed(&app, Some(&meeting_id));
    Ok(speakers)
}

/// `line_id`: some line that the user sees, see `Seen`
#[command]
pub async fn merge_meeting_speakers<R: Runtime>(
    app: AppHandle<R>,
    meeting_id: String,
    line_id: String,
    from_key: String,
    into_key: String,
    state: State<'_, AppState>,
) -> Result<Vec<MeetingSpeaker>, String> {
    let (pool, data_dir) = (state.db_manager.pool(), voices::data_dir(&app)?);
    let seen = Seen { meeting_id: &meeting_id, line_id: &line_id };
    let speakers = voices::watched(&app, pool, merge_speakers(pool, &data_dir, seen, &from_key, &into_key)).await?;
    tasks::changed(&app, Some(&meeting_id));
    Ok(speakers)
}

#[command]
pub async fn has_speaker_models() -> bool {
    models::directory().is_ok_and(|dir| models::are_installed(&dir))
}

/// Only when the user asks for it in the settings. Identifying the speakers of a meeting downloads them too.
#[command]
pub async fn download_speaker_models<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let _awake = crate::audio::awake::Awake::without_nap("Downloading a model");
    let dir = models::directory().map_err(|e| e.to_string())?;
    let on_progress = |percent| {
        let _ = app.emit("speaker-models-progress", percent);
    };
    models::ensure_installed(&dir, &CancellationToken::new(), on_progress).await.map_err(|e| e.to_string())
}

async fn name_speaker(pool: &SqlitePool, data_dir: &Path, seen: Seen<'_>, key: &str, who: &Who) -> Result<Vec<MeetingSpeaker>, String> {
    let gone = SpeakersRepository::name(pool, seen, key, who)
        .await
        .map_err(|e| explain(e, "The speaker could not be named."))?;
    voices::erased(pool, data_dir, gone.ok_or(DOES_NOT_FIT)?).await;
    updated_speakers(pool, seen.meeting_id).await
}

async fn merge_speakers(pool: &SqlitePool, data_dir: &Path, seen: Seen<'_>, from: &str, into: &str) -> Result<Vec<MeetingSpeaker>, String> {
    let gone = SpeakersRepository::merge(pool, seen, from, into)
        .await
        .map_err(|e| explain(e, "The two speakers could not be put together."))?;
    voices::erased(pool, data_dir, gone.ok_or(DOES_NOT_FIT)?).await;
    updated_speakers(pool, seen.meeting_id).await
}

/// After names have changed: the speakers, and the file in the folder of the meeting has the names too.
pub(crate) async fn updated_speakers(pool: &SqlitePool, meeting_id: &str) -> Result<Vec<MeetingSpeaker>, String> {
    let speakers = SpeakersRepository::list(pool, meeting_id)
        .await
        .map_err(|e| explain(e, NOT_LOADED))?;
    // The database is what the app uses; the file in the meeting folder is a copy for the user.
    if let Err(e) = update_transcripts_json(pool, meeting_id).await {
        log::warn!("Failed to update transcripts.json with speaker names: {}", e);
    }
    Ok(speakers)
}

/// Names can change while a file is written, or while a meeting is transcribed again or continued. So whoever writes a file
/// again waits here for a turn, and only then reads the database: two never write into one file, and the last one has the
/// newest names. The recorder and an import do not wait. They write the first file of a meeting, whose text has no speakers yet.
static TURN: Mutex<()> = Mutex::const_new(());

/// Write the text of a saved meeting into its folder, as it is in the database. Without the folder there is nothing to do.
pub(crate) async fn update_transcripts_json(pool: &SqlitePool, meeting_id: &str) -> anyhow::Result<()> {
    // Before the turn, so that a disk that does not answer stops nobody else
    if folder_of(pool, meeting_id).await?.is_none() {
        return Ok(());
    }
    let _turn = TURN.lock().await;
    let speakers = SpeakersRepository::list(pool, meeting_id).await?;
    let (rows, _) =
        MeetingsRepository::get_meeting_transcripts_paginated(pool, meeting_id, i64::MAX, 0).await?;
    // After the lines: if the meeting was deleted before they were read, there are none, and the file has to stay
    let Some(folder) = folder_of(pool, meeting_id).await? else { return Ok(()) };
    let segments: Vec<TranscriptSegment> = rows
        .into_iter()
        .map(|row| TranscriptSegment {
            id: row.id,
            text: row.transcript,
            timestamp: row.timestamp,
            audio_start_time: row.audio_start_time,
            audio_end_time: row.audio_end_time,
            duration: row.duration,
            speaker: row.speaker,
        })
        .collect();
    tokio::task::spawn_blocking(move || write_transcripts_json(&folder, &segments, &speakers)).await?
}

/// Nothing if the meeting has none, or if it is not there, for example on a disk that is not connected
async fn folder_of(pool: &SqlitePool, meeting_id: &str) -> Result<Option<PathBuf>, sqlx::Error> {
    let meeting = MeetingsRepository::get_meeting_metadata(pool, meeting_id).await?;
    Ok(meeting.and_then(|meeting| meeting.folder_path).map(PathBuf::from).filter(|folder| folder.is_dir()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::voice::made_up;
    use crate::voices::{files, promise};

    /// As the user sees the meeting of `meeting`
    const SEEN: Seen = Seen { meeting_id: "m", line_id: "a" };

    /// A meeting in which Anna says a line, and its folder
    async fn meeting() -> (SqlitePool, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES ('m', 'Test', ?, ?, ?)")
            .bind(chrono::Utc::now()).bind(chrono::Utc::now()).bind(folder.path().to_str()).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, duration, speaker) VALUES ('a', 'm', 'Hello', '', 1, 1, 'spk_0')")
            .execute(&pool).await.unwrap();
        name(&pool, "Anna").await;
        (pool, folder)
    }

    async fn name(pool: &SqlitePool, name: &str) {
        let _ = made_up::say_who(pool, "m", "spk_0", &Who::Name { name: name.into() }).await.unwrap();
    }

    /// Starts to write the file, and comes back when that has done everything that it does before its turn: there is only one
    /// connection to the database, so with each of these queries it can make one of its own.
    async fn begin_to_write(pool: &SqlitePool) -> tokio::task::JoinHandle<anyhow::Result<()>> {
        let (all, writer) = (pool.clone(), pool.clone());
        let writing = tokio::spawn(async move { update_transcripts_json(&writer, "m").await });
        for _ in 0..50 {
            sqlx::query("SELECT 1").execute(&all).await.unwrap();
        }
        writing
    }

    #[tokio::test]
    async fn the_user_reads_why_a_speaker_has_no_other_name() {
        let (pool, folder) = meeting().await;
        let gone = Who::Person { id: "gone".into() };
        assert_eq!(name_speaker(&pool, folder.path(), SEEN, "spk_0", &gone).await.unwrap_err(), "This person is not in the catalogue any more.");
        assert_eq!(SpeakersRepository::list(&pool, "m").await.unwrap()[0].label(), "Anna");
        assert!(!folder.path().join("transcripts.json").exists());
        // Nothing about the database
        sqlx::query("DROP TABLE meeting_speakers").execute(&pool).await.unwrap();
        assert_eq!(name_speaker(&pool, folder.path(), SEEN, "spk_0", &gone).await.unwrap_err(), "The speaker could not be named.");
    }

    #[tokio::test]
    async fn the_user_reads_why_nothing_was_done_to_a_speaker_of_the_old_text() {
        let (pool, folder) = meeting().await;
        let old = Seen { line_id: "gone", ..SEEN };
        let expected = Err("This was changed meanwhile. Look at the speakers again.".to_string());
        assert_eq!(name_speaker(&pool, folder.path(), old, "spk_0", &Who::Nobody).await, expected);
        assert_eq!(merge_speakers(&pool, folder.path(), old, "spk_0", "spk_1").await, expected);
        assert_eq!(SpeakersRepository::list(&pool, "m").await.unwrap()[0].label(), "Anna");
        assert!(!folder.path().join("transcripts.json").exists());
    }

    #[tokio::test]
    async fn the_clip_goes_with_the_sample() {
        let (pool, dir) = meeting().await;
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, duration, speaker) VALUES ('b', 'm', 'Hello', '', 5, 1, 'spk_1')")
            .execute(&pool).await.unwrap();
        for is_merged in [false, true] {
            name(&pool, "Anna").await;
            let anna: String = sqlx::query_scalar("SELECT person_id FROM meeting_speakers WHERE speaker_key = 'spk_0'").fetch_one(&pool).await.unwrap();
            let id = files::new_id();
            files::save(dir.path(), &id, &[0.1; 160]).unwrap();
            made_up::add_sample(&pool, &id, &anna, "m", 1).await;
            let clip = files::path(dir.path(), &id).unwrap();
            assert!(clip.is_file());
            let speakers = if is_merged {
                let _ = made_up::say_who(&pool, "m", "spk_1", &Who::Name { name: "Boris".into() }).await.unwrap();
                merge_speakers(&pool, dir.path(), SEEN, "spk_0", "spk_1").await.unwrap()
            } else {
                name_speaker(&pool, dir.path(), SEEN, "spk_0", &Who::Nobody).await.unwrap()
            };
            assert_eq!(speakers.len(), if is_merged { 1 } else { 2 });
            assert!(!clip.exists());
        }
    }

    #[tokio::test]
    async fn the_file_tells_nothing_about_voices() {
        let (pool, folder) = meeting().await;
        let data_dir = tempfile::tempdir().unwrap();
        promise::add_meeting(&pool, data_dir.path(), Some(folder.path())).await;
        update_transcripts_json(&pool, "known").await.unwrap();
        let file = std::fs::read_to_string(folder.path().join("transcripts.json")).unwrap();
        let json: serde_json::Value = serde_json::from_str(&file).unwrap();
        let names: Vec<_> = json["segments"].as_array().unwrap().iter().map(|line| line["speaker"].as_str().unwrap()).collect();
        assert_eq!(names, ["Anna", "Boris", "Speaker 3", "Speaker 4"]);
        assert_eq!(promise::told_in(&file), [""; 0], "{file}");
        assert_eq!(promise::told_in_log(&[]), [""; 0]);
    }

    #[tokio::test]
    async fn a_name_that_was_given_while_a_file_waits_is_in_it() {
        let (pool, folder) = meeting().await;
        let file = folder.path().join("transcripts.json");
        let turn = TURN.lock().await;
        let writing = begin_to_write(&pool).await;
        assert!(!file.exists());
        name(&pool, "Maria").await;
        drop(turn);
        writing.await.unwrap().unwrap();
        let text: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!((&text["total_segments"], &text["segments"][0]["speaker"]), (&1.into(), &"Maria".into()));
    }

    #[tokio::test]
    async fn the_file_stays_if_the_meeting_is_deleted() {
        let (pool, folder) = meeting().await;
        let file = folder.path().join("transcripts.json");
        std::fs::write(&file, "the text").unwrap();
        let turn = TURN.lock().await;
        let writing = begin_to_write(&pool).await;
        MeetingsRepository::delete_meeting(&pool, "m").await.unwrap();
        drop(turn);
        writing.await.unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "the text");
    }
}
