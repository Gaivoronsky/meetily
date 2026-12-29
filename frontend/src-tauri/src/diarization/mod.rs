//! Who said what in a finished recording: offline speaker diarization.
//!
//! - `diarizer` (with `segmentation`, `embedding`, `fbank`, `cluster`, `reconstruct`): audio to
//!   speaker turns, ported from Meetily pull request 833 by Noah Passalacqua (MIT):
//!   <https://github.com/Zackriya-Solutions/meetily/pull/833>
//! - `user`: the user of a call, who needs no comparison of voices
//! - `assign`: speaker turns to words and speech segments
//! - `models`: verified download of the two models
//! - `commands`: names of the speakers in a meeting
//!
//! Voice embeddings only live while a recording is processed and are never stored.

pub mod assign;
pub mod cluster;
pub mod commands;
pub mod diarizer;
pub mod embedding;
pub mod fbank;
pub mod models;
pub mod reconstruct;
pub mod segmentation;
pub mod user;

use crate::audio::tracks::Tracks;
use anyhow::{anyhow, Result};
use diarizer::{DiarizeOptions, Diarizer};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// A contiguous stretch of speech attributed to one speaker.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub start_s: f64,
    pub end_s: f64,
    /// `spk_0`, `spk_1`, ... in the order of first speech, or `user::USER`.
    pub key: String,
}

/// Returned when a diarization run is cancelled by the user.
#[derive(thiserror::Error, Debug)]
#[error("Speaker identification cancelled")]
pub struct Cancelled;

/// What `find_speakers` is doing, with its own percentage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Downloading(u8),
    Analyzing(u8),
}

/// Find who speaks when in 16 kHz mono audio, downloading the models on first use.
/// `tracks`: the two sounds of it, if they are known and only the user was at the microphone.
/// `speaker_count`: the number of people if the user knows it.
pub async fn find_speakers(
    samples: Arc<Vec<f32>>,
    tracks: Option<Tracks>,
    speaker_count: Option<usize>,
    cancellation: CancellationToken,
    on_progress: impl Fn(Progress) + Send + Sync + 'static,
) -> Result<Vec<Turn>> {
    let models_dir = models::directory()?;
    models::ensure_installed(&models_dir, &cancellation, |percent| {
        on_progress(Progress::Downloading(percent))
    })
    .await?;

    tokio::task::spawn_blocking(move || {
        let mut report = |percent: u32| on_progress(Progress::Analyzing(percent.min(100) as u8));
        let is_cancelled = || cancellation.is_cancelled();
        let mut diarizer = Diarizer::load(&models_dir)?;
        user::find_turns(&samples, tracks.as_ref(), speaker_count, &is_cancelled, |samples, count| {
            let options = DiarizeOptions { num_speakers: count, ..Default::default() };
            Ok(diarizer.diarize(samples, &options, &mut report, &is_cancelled)?.turns)
        })
    })
    .await
    .map_err(|_| anyhow!("Speaker identification stopped unexpectedly"))?
}

/// Half of the cores, so that identification leaves room for the rest of the system.
fn intra_op_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |cores| (cores.get() / 2).max(1))
}

/// Session builder shared by the diarization models: CPU and full graph optimisation.
fn session_builder() -> Result<ort::session::builder::SessionBuilder> {
    Ok(ort::session::Session::builder()?
        .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)?
        .with_execution_providers(vec![ort::execution_providers::CPUExecutionProvider::default().build()])?
        .with_intra_threads(intra_op_threads())?)
}

/// A custom metadata value of a loaded model, if present.
fn model_metadata(session: &ort::session::Session, key: &str) -> Option<String> {
    session.metadata().ok().and_then(|m| m.custom(key).ok().flatten())
}
