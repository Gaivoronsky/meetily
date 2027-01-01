// audio/transcription/tinyasr_provider.rs
//
// TinyASR transcription provider implementation.

use super::provider::{TranscriptResult, TranscriptionError, TranscriptionProvider};
use crate::effort::Effort;
use crate::tinyasr_engine::TinyAsrSession;
use async_trait::async_trait;

/// TinyASR transcription provider (wraps the TinyAsrSession of one recording)
pub struct TinyAsrProvider {
    session: TinyAsrSession,
}

impl TinyAsrProvider {
    pub fn new(session: TinyAsrSession) -> Self {
        Self { session }
    }
}

#[async_trait]
impl TranscriptionProvider for TinyAsrProvider {
    async fn transcribe(
        &self,
        audio: Vec<f32>,
        language: Option<String>,
        effort: Effort,
    ) -> std::result::Result<TranscriptResult, TranscriptionError> {
        let text = self.session.transcribe(audio, language.as_deref(), effort).await?;
        Ok(TranscriptResult {
            text,
            confidence: None, // TinyASR doesn't provide confidence scores
            is_partial: false,
        })
    }

    async fn is_model_loaded(&self) -> bool {
        true // A session exists only with a loaded model
    }

    async fn get_current_model(&self) -> Option<String> {
        Some(self.session.model_name().to_string())
    }

    fn provider_name(&self) -> &'static str {
        "TinyASR"
    }
}
