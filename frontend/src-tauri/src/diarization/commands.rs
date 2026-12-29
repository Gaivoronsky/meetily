//! Tauri commands for the speakers of a saved meeting, and for the models that find them.

use crate::api::TranscriptSegment;
use crate::audio::common::write_transcripts_json;
use crate::database::repositories::meeting::MeetingsRepository;
use crate::database::repositories::speaker::{MeetingSpeaker, SpeakersRepository};
use crate::state::AppState;
use super::models;
use sqlx::SqlitePool;
use std::path::Path;
use tauri::{command, AppHandle, Emitter, Runtime, State};
use tokio_util::sync::CancellationToken;

#[command]
pub async fn get_meeting_speakers(
    meeting_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<MeetingSpeaker>, String> {
    SpeakersRepository::list(state.db_manager.pool(), &meeting_id)
        .await
        .map_err(|e| format!("Failed to load speakers: {}", e))
}

#[command]
pub async fn rename_meeting_speaker(
    meeting_id: String,
    speaker_key: String,
    name: String,
    state: State<'_, AppState>,
) -> Result<Vec<MeetingSpeaker>, String> {
    let pool = state.db_manager.pool();
    SpeakersRepository::rename(pool, &meeting_id, &speaker_key, &name)
        .await
        .map_err(|e| format!("Failed to rename the speaker: {}", e))?;
    updated_speakers(pool, &meeting_id).await
}

#[command]
pub async fn merge_meeting_speakers(
    meeting_id: String,
    from_key: String,
    into_key: String,
    state: State<'_, AppState>,
) -> Result<Vec<MeetingSpeaker>, String> {
    let pool = state.db_manager.pool();
    SpeakersRepository::merge(pool, &meeting_id, &from_key, &into_key)
        .await
        .map_err(|e| format!("Failed to merge the speakers: {}", e))?;
    updated_speakers(pool, &meeting_id).await
}

#[command]
pub async fn has_speaker_models() -> bool {
    models::directory().is_ok_and(|dir| models::are_installed(&dir))
}

/// Only when the user asks for it in the settings. Identifying the speakers of a meeting downloads them too.
#[command]
pub async fn download_speaker_models<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let dir = models::directory().map_err(|e| e.to_string())?;
    let on_progress = |percent| {
        let _ = app.emit("speaker-models-progress", percent);
    };
    models::ensure_installed(&dir, &CancellationToken::new(), on_progress).await.map_err(|e| e.to_string())
}

async fn updated_speakers(pool: &SqlitePool, meeting_id: &str) -> Result<Vec<MeetingSpeaker>, String> {
    let speakers = SpeakersRepository::list(pool, meeting_id)
        .await
        .map_err(|e| format!("Failed to load speakers: {}", e))?;
    // The database is what the app uses; the file in the meeting folder is a copy for the user.
    if let Err(e) = update_transcripts_json(pool, meeting_id, &speakers).await {
        log::warn!("Failed to update transcripts.json with speaker names: {}", e);
    }
    Ok(speakers)
}

async fn update_transcripts_json(
    pool: &SqlitePool,
    meeting_id: &str,
    speakers: &[MeetingSpeaker],
) -> anyhow::Result<()> {
    let folder = MeetingsRepository::get_meeting_metadata(pool, meeting_id)
        .await?
        .and_then(|meeting| meeting.folder_path);
    let Some(folder) = folder.filter(|folder| Path::new(folder).is_dir()) else {
        return Ok(());
    };
    let (rows, _) =
        MeetingsRepository::get_meeting_transcripts_paginated(pool, meeting_id, i64::MAX, 0).await?;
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
    write_transcripts_json(Path::new(&folder), &segments, speakers)
}
