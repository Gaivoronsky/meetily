// audio/transcription/cohere_provider.rs
//
// Cohere Transcribe provider implementation.

use super::provider::{TranscriptResult, TranscriptionError, TranscriptionProvider};
use crate::cohere_engine::CohereSession;
use crate::effort::Effort;
use async_trait::async_trait;

/// Cohere transcription provider (wraps the CohereSession of one recording or dictation)
pub struct CohereProvider {
    session: CohereSession,
}

impl CohereProvider {
    pub const NAME: &'static str = "Cohere";

    pub fn new(session: CohereSession) -> Self {
        Self { session }
    }
}

#[async_trait]
impl TranscriptionProvider for CohereProvider {
    async fn transcribe(
        &self,
        audio: Vec<f32>,
        language: Option<String>,
        effort: Effort,
    ) -> std::result::Result<TranscriptResult, TranscriptionError> {
        let text = self.session.transcribe(audio, language.as_deref(), effort).await?;
        Ok(TranscriptResult {
            text,
            confidence: None, // Cohere Transcribe doesn't provide confidence scores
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
        Self::NAME
    }
}
