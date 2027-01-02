use chrono::{DateTime, Utc};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct MeetingModel {
    pub id: String,
    pub title: String,
    pub created_at: DateTimeUtc,
    pub updated_at: DateTimeUtc,
    pub folder_path: Option<String>,
}

#[derive(Debug, Clone, sqlx::Type)]
#[sqlx(transparent)]
pub struct DateTimeUtc(pub DateTime<Utc>);

// Renamed from TranscriptSegment to Transcript to match the table name
#[derive(Debug, Clone, FromRow)]
pub struct Transcript {
    pub id: String,
    pub transcript: String,
    pub timestamp: String,
    // Recording-relative timestamps for audio-transcript synchronization
    pub audio_start_time: Option<f64>,
    pub audio_end_time: Option<f64>,
    pub duration: Option<f64>,
    /// Key of the speaker, see `SpeakersRepository`
    pub speaker: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
pub struct SummaryProcess {
    pub status: String,
    pub updated_at: chrono::DateTime<chrono::Utc>,
    pub error: Option<String>,
    pub result: Option<String>, // JSON
    pub start_time: Option<chrono::DateTime<chrono::Utc>>,
    pub end_time: Option<chrono::DateTime<chrono::Utc>>,
    pub metadata: Option<String>, // JSON
    pub result_backup: Option<String>, // Backup of result before regeneration
}

/// Without the API keys and the custom server: `SettingsRepository` knows where they are
#[derive(Debug, Clone, FromRow)]
pub struct Setting {
    pub provider: String,
    pub model: String,
    #[sqlx(rename = "whisperModel")]
    pub whisper_model: String,
    #[sqlx(rename = "ollamaEndpoint")]
    pub ollama_endpoint: Option<String>,
}

/// Without the API keys, as `Setting`
#[derive(Debug, Clone, FromRow)]
pub struct TranscriptSetting {
    pub provider: String,
    pub model: String,
}
