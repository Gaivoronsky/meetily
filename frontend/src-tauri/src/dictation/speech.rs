//! Turns the sound of a dictation into text with the model that also transcribes meetings.

use super::capture::SAMPLE_RATE;
use super::modes::Mode;
use super::segments::{self, Segment, Spoken};
use super::{cloud, text};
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

/// What a voice model has written
#[derive(Debug, Default)]
pub struct Written {
    pub text: String,
    pub model: String,
    /// Why it was not the wanted model
    pub note: Option<String>,
    pub segments: Vec<Segment>,
}

/// With the voice model of the mode. If its company does not answer, a model on this computer writes it.
pub async fn write_down<R: Runtime>(app: &AppHandle<R>, samples: Vec<f32>, mode: &Mode, words: &[String]) -> Result<Written, String> {
    let Some(model) = mode.voice_model.as_deref().and_then(cloud::Model::find) else {
        return transcribe(app, samples, mode.language.clone(), words).await;
    };
    let failure = match in_cloud(app, model, samples.clone(), mode, words).await {
        Ok((text, segments)) => return Ok(Written { text, model: format!("{} {}", model.company, model.name), note: None, segments }),
        Err(e) => e,
    };
    log::warn!("A dictation is written on this computer instead: {}", failure);
    match transcribe(app, samples, mode.language.clone(), words).await {
        Ok(written) => Ok(Written { note: Some(format!("{failure} A model on this Mac has written it.")), ..written }),
        Err(e) => {
            log::error!("There is no model on this computer either: {}", e);
            Err(failure)
        }
    }
}

async fn in_cloud<R: Runtime>(app: &AppHandle<R>, model: cloud::Model, samples: Vec<f32>, mode: &Mode, words: &[String]) -> Result<(String, Vec<Segment>), String> {
    let state = app.try_state::<crate::state::AppState>().ok_or("Finish the setup of Meetily first.")?;
    let pieces = pieces_of(samples, cloud::LONGEST_PIECE).await?;
    let language = mode.language.clone().or_else(crate::get_language_preference_internal);
    let mut texts = Vec::new();
    for piece in pieces {
        let text = cloud::transcribe(state.db_manager.pool(), model, &piece.samples, cloud::single_language(language.as_deref()), words).await?;
        texts.push((if model.is_whisper() { text::without_inventions(&text) } else { text }, piece.speech));
    }
    Ok(join(texts))
}

async fn pieces_of(samples: Vec<f32>, longest: usize) -> Result<Vec<Piece>, String> {
    let pieces = tokio::task::spawn_blocking(move || pieces(&louder(samples), longest));
    pieces.await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// The whole text, and when its sentences were said
fn join(texts: Vec<(String, Vec<(f64, f64)>)>) -> (String, Vec<Segment>) {
    let texts: Vec<_> = texts.into_iter().map(|(text, speech)| (text::without_fillers(&text::printable(&text)), speech)).filter(|(text, _)| !text.is_empty()).collect();
    let segments = texts.iter().flat_map(|(text, speech)| segments::by_sentence(&Spoken { text, speech: speech.clone() })).collect();
    (texts.into_iter().map(|(text, _)| text).collect::<Vec<_>>().join(" "), segments)
}

/// Only the text, for the live view
pub async fn preview<R: Runtime>(app: &AppHandle<R>, samples: Vec<f32>, language: Option<String>) -> Result<String, String> {
    transcribe(app, samples, language, &[]).await.map(|written| written.text)
}

/// The text is empty if nothing was said.
async fn transcribe<R: Runtime>(
    app: &AppHandle<R>,
    samples: Vec<f32>,
    language: Option<String>,
    words: &[String],
) -> Result<Written, String> {
    let pieces = pieces_of(samples, LONGEST_PIECE).await?;
    if pieces.is_empty() {
        return Ok(Default::default());
    }
    prepare(app).await?;
    let engine = get_or_init_transcription_engine(app).await?;
    let language = language.or_else(crate::get_language_preference_internal);
    let before = (!words.is_empty()).then(|| cloud::whisper_prompt(words));
    let mut texts = Vec::new();
    for piece in pieces {
        let Piece { samples: piece, speech } = piece;
        let text = match &engine {
            TranscriptionEngine::Whisper(engine) => {
                let text = engine.transcribe_audio_after(piece, language.clone(), before.as_deref()).await.map_err(|e| e.to_string())?;
                text::without_inventions(&text)
            }
            TranscriptionEngine::Parakeet(engine) => engine.transcribe_audio(piece).await.map_err(|e| e.to_string())?,
            TranscriptionEngine::Provider(provider) => {
                provider.transcribe(piece, language.clone()).await.map_err(|e| e.to_string())?.text
            }
        };
        texts.push((text, speech));
    }
    // A long file takes a while
    note_use();
    let model = match &engine {
        TranscriptionEngine::Whisper(engine) => format!("Whisper {}", engine.get_current_model().await.unwrap_or_default()),
        TranscriptionEngine::Parakeet(engine) => format!("Parakeet {}", engine.get_current_model().await.unwrap_or_default()),
        TranscriptionEngine::Provider(provider) => provider.provider_name().to_string(),
    };
    let (text, segments) = join(texts);
    Ok(Written { text, model: model.trim().to_string(), note: None, segments })
}

/// Quiet speech is as loud as in a meeting, whose sound is evened out too. Otherwise nothing is recognized in it.
pub fn louder(mut samples: Vec<f32>) -> Vec<f32> {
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

/// A part of the sound that a model takes at once
struct Piece {
    samples: Vec<f32>,
    /// Where something is said, in seconds from the start of the whole sound
    speech: Vec<(f64, f64)>,
}

/// Everything from the first to the last word: pauses in between help the models.
fn pieces(samples: &[f32], longest: usize) -> anyhow::Result<Vec<Piece>> {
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
    let inside = |from: f64, to: f64| {
        let parts = speech.iter().map(|part| (part.start_timestamp_ms.max(from) / 1000.0, part.end_timestamp_ms.min(to) / 1000.0));
        parts.filter(|(start, end)| end > start).collect()
    };
    let pieces = split_segment_at_silence(&whole, longest).into_iter();
    Ok(pieces.map(|piece| Piece { speech: inside(piece.start_timestamp_ms, piece.end_timestamp_ms), samples: piece.samples }).collect())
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
        assert!(pieces(&vec![0.0; 3 * SAMPLE_RATE as usize], LONGEST_PIECE).unwrap().is_empty());
        assert!(pieces(&[], LONGEST_PIECE).unwrap().is_empty());
    }
}
