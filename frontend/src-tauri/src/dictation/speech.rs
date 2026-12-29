//! Turns the sound of a dictation into text with the model that also transcribes meetings.

use super::capture::SAMPLE_RATE;
use super::history;
use super::modes::{Mode, BRITISH, TRADITIONAL};
use super::progress::Progress;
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
    /// Empty if there was no voice, so that no model was asked
    pub model: String,
    /// Why it was not the wanted model
    pub note: Option<String>,
    pub segments: Vec<Segment>,
}

/// With the voice model of the mode. If its company does not answer, a model on this computer writes it.
pub async fn write_down<R: Runtime>(
    app: &AppHandle<R>,
    samples: Vec<f32>,
    mode: &Mode,
    words: &[String],
    progress: Option<&Progress>,
) -> Result<Written, String> {
    let Some(model) = mode.voice_model.as_deref().and_then(cloud::Model::find) else {
        return transcribe(app, samples, mode.language.clone(), words, progress).await;
    };
    estimate(app, progress, &format!("{} {}", model.company, model.name)).await;
    let failure = match in_cloud(app, model, samples.clone(), mode, words, progress).await {
        Ok(written) => return Ok(written),
        Err(e) => e,
    };
    log::warn!("A dictation is written on this computer instead: {}", failure);
    if let Some(progress) = progress {
        progress.start_over();
    }
    match transcribe(app, samples, mode.language.clone(), words, progress).await {
        Ok(written) => Ok(Written { note: Some(format!("{failure} A model on this Mac has written it.")), ..written }),
        Err(e) => {
            log::error!("There is no model on this computer either: {}", e);
            Err(failure)
        }
    }
}

/// How long this model has needed for the last long dictations
async fn estimate<R: Runtime>(app: &AppHandle<R>, progress: Option<&Progress>, model: &str) {
    let Some(progress) = progress.filter(|progress| !progress.has_estimate()) else { return };
    let Some(state) = app.try_state::<crate::state::AppState>() else { return };
    match history::voice_cost(state.db_manager.pool(), model).await {
        Ok(cost) => progress.expect(cost),
        Err(e) => log::warn!("The time of the last dictations is not known: {}", e),
    }
}

async fn in_cloud<R: Runtime>(
    app: &AppHandle<R>,
    model: cloud::Model,
    samples: Vec<f32>,
    mode: &Mode,
    words: &[String],
    progress: Option<&Progress>,
) -> Result<Written, String> {
    let state = app.try_state::<crate::state::AppState>().ok_or("Finish the setup of Meetily first.")?;
    let pieces = pieces_of(samples, cloud::LONGEST_PIECE).await?;
    if pieces.is_empty() {
        return Ok(Default::default());
    }
    let language = mode.language.clone().or_else(crate::get_language_preference_internal);
    let mut texts = Vec::new();
    for piece in pieces {
        piece.begin(progress);
        let text = cloud::transcribe(state.db_manager.pool(), model, &piece.samples, cloud::single_language(language.as_deref()), words).await?;
        texts.push((if model.is_whisper() { text::without_inventions(&text) } else { text }, piece.speech));
    }
    if let Some(progress) = progress {
        progress.end_piece();
    }
    let (text, segments) = join(texts, language.as_deref());
    Ok(Written { text, model: format!("{} {}", model.company, model.name), note: None, segments })
}

async fn pieces_of(samples: Vec<f32>, longest: usize) -> Result<Vec<Piece>, String> {
    let pieces = tokio::task::spawn_blocking(move || pieces(&louder(samples), longest));
    pieces.await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// The language that a voice model knows
pub fn spoken(language: &str) -> &str {
    match language {
        BRITISH => "en",
        TRADITIONAL => "zh",
        other => other,
    }
}

/// The whole text, and when its sentences were said
fn join(texts: Vec<(String, Vec<(f64, f64)>)>, language: Option<&str>) -> (String, Vec<Segment>) {
    let language = language.map(spoken);
    let texts: Vec<_> = texts.into_iter().map(|(text, speech)| (text::without_fillers(&text::printable(&text), language), speech)).filter(|(text, _)| !text.is_empty()).collect();
    let segments = texts.iter().flat_map(|(text, speech)| segments::by_sentence(&Spoken { text, speech: speech.clone() })).collect();
    (texts.into_iter().map(|(text, _)| text).collect::<Vec<_>>().join(" "), segments)
}

/// Only the text, for the live view
pub async fn preview<R: Runtime>(app: &AppHandle<R>, samples: Vec<f32>, language: Option<String>) -> Result<String, String> {
    transcribe(app, samples, language, &[], None).await.map(|written| written.text)
}

/// The text is empty if nothing was said.
async fn transcribe<R: Runtime>(
    app: &AppHandle<R>,
    samples: Vec<f32>,
    language: Option<String>,
    words: &[String],
    progress: Option<&Progress>,
) -> Result<Written, String> {
    let pieces = pieces_of(samples, LONGEST_PIECE).await?;
    if pieces.is_empty() {
        return Ok(Default::default());
    }
    prepare(app).await?;
    let engine = get_or_init_transcription_engine(app).await?;
    let language = language.or_else(crate::get_language_preference_internal);
    let before = cloud::whisper_prompt(words, language.as_deref());
    let model = match &engine {
        TranscriptionEngine::Whisper(engine) => format!("Whisper {}", engine.get_current_model().await.unwrap_or_default()),
        TranscriptionEngine::Parakeet(engine) => format!("Parakeet {}", engine.get_current_model().await.unwrap_or_default()),
        TranscriptionEngine::Provider(provider) => provider.provider_name().to_string(),
    };
    let model = model.trim().to_string();
    estimate(app, progress, &model).await;
    let mut texts = Vec::new();
    for piece in pieces {
        piece.begin(progress);
        let Piece { samples: piece, speech } = piece;
        let text = match &engine {
            TranscriptionEngine::Whisper(engine) => {
                let language = language.as_deref().map(spoken).map(str::to_string);
                let text = engine.transcribe_audio_after(piece, language, before.as_deref()).await.map_err(|e| e.to_string())?;
                text::without_inventions(&text)
            }
            TranscriptionEngine::Parakeet(engine) => engine.transcribe_audio(piece).await.map_err(|e| e.to_string())?,
            TranscriptionEngine::Provider(provider) => {
                // TinyASR has Traditional characters of its own
                let language = language.clone().map(|language| if language == BRITISH { spoken(&language).to_string() } else { language });
                provider.transcribe(piece, language).await.map_err(|e| e.to_string())?.text
            }
        };
        texts.push((text, speech));
    }
    if let Some(progress) = progress {
        progress.end_piece();
    }
    // A long file takes a while
    note_use();
    // Parakeet is not told a language
    let language = language.filter(|_| !matches!(engine, TranscriptionEngine::Parakeet(_)));
    let (text, segments) = join(texts, language.as_deref());
    Ok(Written { text, model, note: None, segments })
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

impl Piece {
    fn begin(&self, progress: Option<&Progress>) {
        if let Some(progress) = progress {
            progress.begin_piece(self.samples.len() as f64 / SAMPLE_RATE as f64);
        }
    }
}

/// Everything from the first to the last word: pauses in between help the models.
fn pieces(samples: &[f32], longest: usize) -> anyhow::Result<Vec<Piece>> {
    /// Who speaks at once would lose the first word: it is only found, and understood, after a moment of silence
    const LEAD_MS: f64 = 300.0;
    let lead = (LEAD_MS / 1000.0 * SAMPLE_RATE as f64) as usize;
    let samples = [vec![0.0; lead].as_slice(), samples].concat();
    let speech = get_speech_chunks(&samples, 2000)?;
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
        let place = |ms: f64| (ms - LEAD_MS).max(0.0) / 1000.0;
        let parts = speech.iter().map(|part| (place(part.start_timestamp_ms.max(from)), place(part.end_timestamp_ms.min(to))));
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
    fn a_spelling_is_no_language_of_a_voice_model() {
        let languages = ["en-GB", "zh-Hant", "ru", "auto-translate", "ru,en"].map(spoken);
        assert_eq!(languages, ["en", "zh", "ru", "auto-translate", "ru,en"]);
    }

    #[test]
    fn silence_has_no_pieces() {
        assert!(pieces(&vec![0.0; 3 * SAMPLE_RATE as usize], LONGEST_PIECE).unwrap().is_empty());
        assert!(pieces(&[], LONGEST_PIECE).unwrap().is_empty());
    }
}
