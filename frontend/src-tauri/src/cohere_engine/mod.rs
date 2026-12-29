//! Cohere Transcribe 2 (Apache 2.0): speech recognition in 14 languages with ONNX Runtime. See `docs/COHERE.md`.
//!
//! - `catalog`: the published models with their files and checksums
//! - `language`: the languages of the models, and which one they are told
//! - `features`: the spectrogram that the encoder gets
//! - `model`: inference and text
//! - `engine`: downloads, the loaded model and transcription
//! - `commands`: Tauri command interface

pub mod catalog;
pub mod commands;
pub mod engine;
pub mod features;
pub mod language;
pub mod model;

pub use engine::{CohereEngine, CohereSession};
pub use model::Transcript;
