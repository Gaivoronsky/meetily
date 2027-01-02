// audio/transcription/mod.rs
//
// Transcription module: Provider abstraction, engine management, and worker pool.

pub mod provider;
pub mod tinyasr_provider;
pub mod cohere_provider;
pub mod engine;
pub mod worker;

// Re-export commonly used types
pub use provider::{TranscriptionError, TranscriptionProvider, TranscriptResult};
pub use engine::validate_transcription_model_ready;
pub use worker::{
    discard_transcription,
    start_transcription_task,
    TranscriptUpdate
};
