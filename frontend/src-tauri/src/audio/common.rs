use crate::api::TranscriptSegment;
use crate::database::repositories::speaker::MeetingSpeaker;
use anyhow::Result;
use log::{debug, info};
use once_cell::sync::Lazy;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use uuid::Uuid;

static ENGINE_LIFECYCLE_LOCK: Lazy<Arc<AsyncMutex<()>>> =
    Lazy::new(|| Arc::new(AsyncMutex::new(())));

pub(crate) async fn acquire_engine_lifecycle_lock() -> OwnedMutexGuard<()> {
    ENGINE_LIFECYCLE_LOCK.clone().lock_owned().await
}

/// Transcription engine used by a batch job (import or retranscription).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BatchEngine {
    Whisper,
    Parakeet,
    TinyAsr,
    Cohere,
}

impl BatchEngine {
    pub(crate) const ALL: [Self; 4] = [Self::Whisper, Self::Parakeet, Self::TinyAsr, Self::Cohere];

    /// Whisper is the default, as it is when no provider is given.
    pub(crate) fn from_provider(provider: Option<&str>) -> Self {
        match provider {
            Some("parakeet") => Self::Parakeet,
            Some("tinyasr") => Self::TinyAsr,
            Some("cohere") => Self::Cohere,
            _ => Self::Whisper,
        }
    }
}

static ENGINES_IN_USE: std::sync::Mutex<Vec<BatchEngine>> = std::sync::Mutex::new(Vec::new());

/// A recording or a batch job works with the model of this engine until this is dropped. Dictation must not replace it.
pub(crate) struct EngineInUse(BatchEngine);

impl EngineInUse {
    pub(crate) fn mark(engine: BatchEngine) -> Self {
        ENGINES_IN_USE.lock().unwrap_or_else(|e| e.into_inner()).push(engine);
        Self(engine)
    }

    pub(crate) fn is_marked(engine: BatchEngine) -> bool {
        ENGINES_IN_USE.lock().unwrap_or_else(|e| e.into_inner()).contains(&engine)
    }
}

impl Drop for EngineInUse {
    fn drop(&mut self) {
        let mut engines = ENGINES_IN_USE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = engines.iter().position(|engine| *engine == self.0) {
            engines.swap_remove(index);
        }
    }
}

/// Unload the transcription engine after a batch job (import or retranscription).
/// Skips unloading if a live recording is currently in progress, since recording
/// uses the same global engine instances.
pub(crate) async fn unload_engine_after_batch(engine: BatchEngine) {
    let _engine_lifecycle_guard = acquire_engine_lifecycle_lock().await;

    if crate::audio::recording_commands::is_recording().await {
        log::info!("Skipping model unload after batch: recording in progress");
        return;
    }
    if crate::dictation::is_busy() {
        log::info!("Skipping model unload after batch: a dictation needs the model");
        return;
    }
    // The caller's own flag is still set, so both are set only if another job is running.
    if super::import::is_import_in_progress() && super::retranscription::is_retranscription_in_progress() {
        log::info!("Skipping model unload after batch: another batch job is running");
        return;
    }

    unload_engine(engine).await;
}

/// Free the memory of an engine. The caller has the lifecycle lock.
pub(crate) async fn unload_engine(engine: BatchEngine) {
    match engine {
        BatchEngine::Parakeet => {
            use crate::parakeet_engine::commands::PARAKEET_ENGINE;
            let engine = {
                let guard = PARAKEET_ENGINE.lock().unwrap_or_else(|e| e.into_inner());
                guard.as_ref().cloned()
            };
            if let Some(e) = engine {
                e.unload_model().await;
            }
        }
        BatchEngine::TinyAsr => {
            if let Ok(e) = crate::tinyasr_engine::commands::engine() {
                e.unload_model().await;
            }
        }
        BatchEngine::Cohere => {
            if let Ok(e) = crate::cohere_engine::commands::engine() {
                e.unload_model().await;
            }
        }
        BatchEngine::Whisper => {
            use crate::whisper_engine::commands::WHISPER_ENGINE;
            let engine = {
                let guard = WHISPER_ENGINE.lock().unwrap_or_else(|e| e.into_inner());
                guard.as_ref().cloned()
            };
            if let Some(e) = engine {
                e.unload_model().await;
            }
        }
    }
}

/// Create transcript segments from transcription results.
/// Each tuple is (text, start_ms, end_ms) from VAD timestamps.
pub(crate) fn create_transcript_segments(transcripts: &[(String, f64, f64)]) -> Vec<TranscriptSegment> {
    transcripts
        .iter()
        .map(|(text, start_ms, end_ms)| {
            let start_seconds = start_ms / 1000.0;
            let end_seconds = end_ms / 1000.0;
            let duration = end_seconds - start_seconds;

            TranscriptSegment {
                id: format!("transcript-{}", Uuid::new_v4()),
                text: text.trim().to_string(),
                timestamp: chrono::Utc::now().to_rfc3339(),
                audio_start_time: Some(start_seconds),
                audio_end_time: Some(end_seconds),
                duration: Some(duration),
                speaker: None,
            }
        })
        .collect()
}

/// Write transcripts.json to a meeting folder (atomic write with temp file).
/// `speakers` gives the names of the speakers that the segments refer to.
pub(crate) fn write_transcripts_json(
    folder: &Path,
    segments: &[TranscriptSegment],
    speakers: &[MeetingSpeaker],
) -> Result<()> {
    let transcript_path = folder.join("transcripts.json");
    let temp_path = folder.join(".transcripts.json.tmp");

    let json = serde_json::json!({
        "version": "1.0",
        "last_updated": chrono::Utc::now().to_rfc3339(),
        "total_segments": segments.len(),
        "segments": segments.iter().enumerate().map(|(i, s)| {
            let mut segment = serde_json::json!({
                "id": s.id,
                "text": s.text,
                "timestamp": s.timestamp,
                "audio_start_time": s.audio_start_time,
                "audio_end_time": s.audio_end_time,
                "duration": s.duration,
                "sequence_id": i
            });
            if let Some(speaker) = speakers.iter().find(|speaker| s.speaker.as_ref() == Some(&speaker.key)) {
                segment["speaker"] = speaker.label().into();
            }
            segment
        }).collect::<Vec<_>>()
    });

    let json_string = serde_json::to_string_pretty(&json)?;
    std::fs::write(&temp_path, &json_string)?;
    std::fs::rename(&temp_path, &transcript_path)?;

    // Without the path: the folder has the title of the meeting
    info!("Wrote transcripts.json with {} segments", segments.len());
    Ok(())
}

/// Split a long speech segment at the lowest-energy (silence) point near the target size.
///
/// Scans for 100ms windows with minimal RMS energy within +/-3 seconds of each target
/// split point. If no clear silence is found, falls back to a 1-second overlap split
/// to avoid cutting words at boundaries.
pub(crate) fn split_segment_at_silence(
    segment: &crate::audio::vad::SpeechSegment,
    max_samples: usize,
) -> Vec<crate::audio::vad::SpeechSegment> {
    const SAMPLE_RATE: usize = 16000;
    // 100ms window for energy measurement (1600 samples at 16kHz)
    const ENERGY_WINDOW: usize = SAMPLE_RATE / 10;
    // Search +/-3 seconds around the target split point
    const SEARCH_RADIUS: usize = SAMPLE_RATE * 3;
    // RMS threshold below which we consider a window "silent"
    const SILENCE_RMS_THRESHOLD: f32 = 0.02;
    // Overlap to use when no silence boundary is found (1 second)
    const FALLBACK_OVERLAP: usize = SAMPLE_RATE;

    let total = segment.samples.len();
    if total <= max_samples {
        return vec![segment.clone()];
    }

    let ms_per_sample = (segment.end_timestamp_ms - segment.start_timestamp_ms)
        / segment.samples.len() as f64;
    let mut result = Vec::new();
    let mut pos = 0usize;

    while pos < total {
        let remaining = total - pos;
        if remaining <= max_samples {
            // Last chunk - take everything remaining
            let chunk_samples = segment.samples[pos..].to_vec();
            let chunk_start_ms = segment.start_timestamp_ms + (pos as f64 * ms_per_sample);
            let chunk_end_ms = segment.end_timestamp_ms;
            result.push(crate::audio::vad::SpeechSegment {
                samples: chunk_samples,
                start_timestamp_ms: chunk_start_ms,
                end_timestamp_ms: chunk_end_ms,
                confidence: segment.confidence,
            });
            break;
        }

        // Target split point
        let target = pos + max_samples;

        // Search window: [target - SEARCH_RADIUS, target + SEARCH_RADIUS]
        let search_start = target.saturating_sub(SEARCH_RADIUS).max(pos + SAMPLE_RATE);
        let search_end = (target + SEARCH_RADIUS).min(total.saturating_sub(ENERGY_WINDOW));

        // Find the lowest-energy 100ms window in the search range
        let mut best_split = target.min(total); // fallback: exact target
        let mut best_rms = f32::MAX;

        if search_start + ENERGY_WINDOW <= search_end {
            let mut idx = search_start;
            while idx + ENERGY_WINDOW <= search_end {
                let window = &segment.samples[idx..idx + ENERGY_WINDOW];
                let rms = (window.iter().map(|s| s * s).sum::<f32>() / ENERGY_WINDOW as f32).sqrt();
                if rms < best_rms {
                    best_rms = rms;
                    best_split = idx + ENERGY_WINDOW / 2; // split at center of quiet window
                }
                // Step by 10ms (160 samples) for efficiency
                idx += SAMPLE_RATE / 100;
            }
        }

        let split_at = best_split;
        if best_rms <= SILENCE_RMS_THRESHOLD {
            debug!(
                "Splitting at silence boundary: sample {} (RMS={:.4})",
                split_at, best_rms
            );
        } else {
            debug!(
                "No silence found near target (best RMS={:.4}), splitting with overlap at sample {}",
                best_rms, split_at
            );
        }

        // Determine the actual end of this chunk (with overlap if no silence)
        let chunk_end = if best_rms > SILENCE_RMS_THRESHOLD {
            (split_at + FALLBACK_OVERLAP).min(total)
        } else {
            split_at
        };

        let chunk_samples = segment.samples[pos..chunk_end].to_vec();
        let chunk_start_ms = segment.start_timestamp_ms + (pos as f64 * ms_per_sample);
        let chunk_end_ms = segment.start_timestamp_ms + (chunk_end as f64 * ms_per_sample);

        result.push(crate::audio::vad::SpeechSegment {
            samples: chunk_samples,
            start_timestamp_ms: chunk_start_ms,
            end_timestamp_ms: chunk_end_ms,
            confidence: segment.confidence,
        });

        // Advance position to where the current chunk actually ends
        // to avoid transcribing the overlap region twice
        pos = chunk_end;
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_engine_follows_the_provider_and_defaults_to_whisper() {
        assert_eq!(BatchEngine::from_provider(Some("parakeet")), BatchEngine::Parakeet);
        assert_eq!(BatchEngine::from_provider(Some("tinyasr")), BatchEngine::TinyAsr);
        assert_eq!(BatchEngine::from_provider(Some("cohere")), BatchEngine::Cohere);
        assert_eq!(BatchEngine::from_provider(Some("whisper")), BatchEngine::Whisper);
        assert_eq!(BatchEngine::from_provider(None), BatchEngine::Whisper);
    }

    #[test]
    fn an_engine_is_in_use_until_the_last_one_has_ended() {
        // Nothing else in the tests uses TinyASR
        let (engine, other) = (BatchEngine::TinyAsr, BatchEngine::Parakeet);
        let recording = EngineInUse::mark(engine);
        let import = EngineInUse::mark(engine);
        assert!(EngineInUse::is_marked(engine) && !EngineInUse::is_marked(other));
        drop(recording);
        assert!(EngineInUse::is_marked(engine));
        drop(import);
        assert!(!EngineInUse::is_marked(engine));
    }

    #[tokio::test]
    async fn test_engine_lifecycle_lock_serializes_acquirers() {
        let guard = acquire_engine_lifecycle_lock().await;
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (acquired_tx, mut acquired_rx) = tokio::sync::oneshot::channel();
        let waiter = tokio::spawn(async {
            started_tx.send(()).unwrap();
            let _guard = acquire_engine_lifecycle_lock().await;
            acquired_tx.send(()).unwrap();
        });

        started_rx.await.unwrap();
        assert!(acquired_rx.try_recv().is_err());
        drop(guard);

        acquired_rx.await.unwrap();
        waiter.await.unwrap();
    }
}
