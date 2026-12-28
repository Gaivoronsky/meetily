//! Tauri commands for the speakers of a saved meeting.

use crate::api::TranscriptSegment;
use crate::audio::common::write_transcripts_json;
use crate::database::repositories::meeting::MeetingsRepository;
use crate::database::repositories::speaker::{MeetingSpeaker, SpeakersRepository};
use crate::state::AppState;
use sqlx::SqlitePool;
use std::path::Path;
use tauri::{command, State};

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
