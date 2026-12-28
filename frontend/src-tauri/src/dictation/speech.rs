//! Turns the sound of a dictation into text with the model that also transcribes meetings.

use super::capture::SAMPLE_RATE;
use crate::audio::common::split_segment_at_silence;
use crate::audio::transcription::engine::{
    get_or_init_transcription_engine, validate_transcription_model_ready, TranscriptionEngine,
};
use crate::audio::vad::{get_speech_chunks, SpeechSegment};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Runtime};

/// The models lose words in longer pieces
const LONGEST_PIECE: usize = 25 * SAMPLE_RATE as usize;
/// Kept around the speech
const MARGIN_MS: f64 = 200.0;

static LAST_USE: Mutex<Option<Instant>> = Mutex::new(None);

fn note_use() {
    *LAST_USE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

/// Whether dictation has used the model, but not for this time. True only once.
pub fn is_unused_for(time: Duration) -> bool {
    let mut last = LAST_USE.lock().unwrap_or_else(|e| e.into_inner());
    last.take_if(|last| last.elapsed() >= time).is_some()
}

/// Load the model while the user still speaks.
pub async fn prepare<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    // Before the setup is finished there are no settings to ask for a model
    if app.try_state::<crate::state::AppState>().is_none() {
        return Err("Finish the setup of Meetily first.".to_string());
    }
    note_use();
    validate_transcription_model_ready(app).await
}

/// Empty if nothing was said.
pub async fn transcribe<R: Runtime>(app: &AppHandle<R>, samples: Vec<f32>, language: Option<String>) -> Result<String, String> {
    let pieces = tokio::task::spawn_blocking(move || pieces(&louder(samples)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    if pieces.is_empty() {
        return Ok(String::new());
    }
    prepare(app).await?;
    let engine = get_or_init_transcription_engine(app).await?;
    let language = language.or_else(crate::get_language_preference_internal);
    let mut texts = Vec::new();
    for piece in pieces {
        let text = match &engine {
            TranscriptionEngine::Whisper(engine) => {
                engine.transcribe_audio(piece, language.clone()).await.map_err(|e| e.to_string())?
            }
            TranscriptionEngine::Parakeet(engine) => engine.transcribe_audio(piece).await.map_err(|e| e.to_string())?,
            TranscriptionEngine::Provider(provider) => {
                provider.transcribe(piece, language.clone()).await.map_err(|e| e.to_string())?.text
            }
        };
        texts.push(text.trim().to_string());
    }
    // A long file takes a while
    note_use();
    texts.retain(|text| !text.is_empty());
    Ok(texts.join(" "))
}

/// Quiet speech is as loud as in a meeting, whose sound is evened out too. Otherwise nothing is recognized in it.
fn louder(mut samples: Vec<f32>) -> Vec<f32> {
    const WANTED: f32 = 0.5;
    const MOST: f32 = 30.0;
    /// Below this it is only the noise of the microphone
    const NOISE: f32 = 0.003;
    // The loudest moments without single clicks: the peaks of 20 ms each, and of them the 95th percentile
    let mut peaks: Vec<f32> =
        samples.chunks(SAMPLE_RATE as usize / 50).map(|part| part.iter().fold(0.0, |peak: f32, s| peak.max(s.abs()))).collect();
    peaks.sort_by(f32::total_cmp);
    let Some(&loud) = peaks.get((peaks.len() * 95 / 100).min(peaks.len().saturating_sub(1))) else { return samples };
    if loud > NOISE && loud < WANTED {
        let gain = (WANTED / loud).min(MOST);
        samples.iter_mut().for_each(|sample| *sample = (*sample * gain).clamp(-1.0, 1.0));
    }
    samples
}

/// Everything from the first to the last word: pauses in between help the models.
fn pieces(samples: &[f32]) -> anyhow::Result<Vec<Vec<f32>>> {
    let speech = get_speech_chunks(samples, 2000)?;
    let (Some(first), Some(last)) = (speech.first(), speech.last()) else { return Ok(Vec::new()) };
    let (start_ms, end_ms) = ((first.start_timestamp_ms - MARGIN_MS).max(0.0), last.end_timestamp_ms + MARGIN_MS);
    let index = |ms: f64| ((ms / 1000.0 * SAMPLE_RATE as f64) as usize).min(samples.len());
    let whole = SpeechSegment {
        samples: samples[index(start_ms)..index(end_ms)].to_vec(),
        start_timestamp_ms: start_ms,
        end_timestamp_ms: end_ms,
        confidence: 1.0,
    };
    Ok(split_segment_at_silence(&whole, LONGEST_PIECE).into_iter().map(|piece| piece.samples).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_quiet_speech_gets_louder() {
        let tone = |volume: f32| (0..16_000).map(|i| (i as f32 * 0.1).sin() * volume).collect::<Vec<f32>>();
        let peak = |samples: Vec<f32>| samples.into_iter().fold(0.0, |peak: f32, s| peak.max(s.abs()));
        assert!((peak(louder(tone(0.02))) - 0.5).abs() < 0.01);
        assert!((peak(louder(tone(0.9))) - 0.9).abs() < 0.01);
        assert!(peak(louder(tone(0.001))) < 0.002);
        // One click does not keep the speech quiet
        let mut clicked = tone(0.02);
        clicked[8000] = 1.0;
        assert!(louder(clicked)[..4000].iter().any(|s| *s > 0.4));
        assert!(louder(Vec::new()).is_empty());
    }

    #[test]
    fn silence_has_no_pieces() {
        assert!(pieces(&vec![0.0; 3 * SAMPLE_RATE as usize]).unwrap().is_empty());
        assert!(pieces(&[]).unwrap().is_empty());
    }
}
