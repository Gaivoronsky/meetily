//! TinyASR (Telegram) speech recognition: small INT4 language packs that run on the CPU.
//!
//! The `tinyasr` crate and its models are GPL-3.0-or-later, so builds that include this
//! module are distributed under the GPL. See `docs/TINYASR.md`.
//!
//! - `catalog`: published language packs and their checksums
//! - `language`: choosing the single language to recognize in
//! - `download`: verified model installation
//! - `engine`: model management and transcription
//! - `commands`: Tauri command interface

pub mod catalog;
pub mod commands;
pub mod download;
pub mod engine;
pub mod language;

pub use engine::{ModelInfo, ModelStatus, TinyAsrEngine, TinyAsrSession};
