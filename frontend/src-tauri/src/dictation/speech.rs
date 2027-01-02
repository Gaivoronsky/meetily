//! Turns the sound of a dictation into text with the model that also transcribes meetings, or with the one of its mode.

use super::ahead::Ahead;
use super::capture::SAMPLE_RATE;
use super::history;
use super::modes::{Mode, BRITISH, TRADITIONAL};
use super::progress::Progress;
use super::segments::{self, Segment, Spoken};
use super::settings::Settings;
use super::{cloud, text};
use crate::audio::common::split_segment_at_silence;
use crate::audio::transcription::engine::{configured_model, get_engine_for_dictation, missing_model, LocalModel, Missing, TranscriptionEngine};
use crate::audio::vad::{get_speech_chunks, SpeechSegment};
use crate::config::DEFAULT_PARAKEET_MODEL;
use crate::effort::Effort;
use std::future::Future;
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::Notify;

/// The models lose words in longer pieces
pub const LONGEST_PIECE: usize = 25 * SAMPLE_RATE as usize;
/// Pieces can be so much longer anyway, see `split_segment_at_silence`
const MOMENT: usize = 3 * SAMPLE_RATE as usize;
/// Seconds that are kept around the speech
const MARGIN: f64 = 0.2;
/// Before the first sound. The VAD misses the first word of somebody who speaks at once.
pub const LEAD: [f32; SAMPLE_RATE as usize * 3 / 10] = [0.0; SAMPLE_RATE as usize * 3 / 10];
pub const LEAD_SECONDS: f64 = LEAD.len() as f64 / SAMPLE_RATE as f64;
/// Shorter pauses help the models
pub const LONG_PAUSE_MS: u32 = 2000;
/// The loudness of silence, when the speech is as loud as `louder` makes it. The same as in `split_segment_at_silence`
pub const SILENCE: f32 = 0.02;

/// What is done with the sound before a model gets it. Voices and pauses are looked for in the louder sound in any case:
/// without a voice there is nothing to write, whatever the user has chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Care {
    /// Long pauses and the silence at both ends are left out.
    pub shortens_pauses: bool,
    pub evens_loudness: bool,
}

impl Care {
    pub fn of(settings: &Settings) -> Self {
        Self { shortens_pauses: settings.shortens_pauses, evens_loudness: settings.evens_loudness }
    }
}

impl Default for Care {
    fn default() -> Self {
        Self::of(&Settings::default())
    }
}

/// When dictation has used the model last, for the task that gives its memory back
pub static LAST_USE: LastUse = LastUse { at: Mutex::new(None), news: Notify::const_new() };

pub struct LastUse {
    at: Mutex<Option<Instant>>,
    /// The first use after a while, or another time to keep the model
    news: Notify,
}

impl LastUse {
    pub fn note(&self) {
        let last = self.at.lock().unwrap_or_else(|e| e.into_inner()).replace(Instant::now());
        if last.is_none() {
            self.news.notify_one();
        }
    }

    pub fn keep_time_changed(&self) {
        self.news.notify_one();
    }

    /// Whether dictation has used the model, but not for this time. True only once.
    pub fn is_over(&self, time: Duration) -> bool {
        self.at.lock().unwrap_or_else(|e| e.into_inner()).take_if(|last| last.elapsed() >= time).is_some()
    }

    /// Waits until the model was used and then not any more for the time `keep`, which can change meanwhile.
    pub async fn wait_until_over(&self, keep: impl Fn() -> Duration) {
        loop {
            let last = *self.at.lock().unwrap_or_else(|e| e.into_inner());
            match last.map(|last| keep().saturating_sub(last.elapsed())) {
                Some(Duration::ZERO) => return,
                Some(rest) => _ = tokio::time::timeout(rest, self.news.notified()).await,
                None => self.news.notified().await,
            }
        }
    }
}

/// A text and where it was said, in seconds from the start of the sound
pub type Heard = (String, Vec<(f64, f64)>);

/// What a text depends on besides the sound
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Told {
    model: String,
    language: Option<String>,
    /// Spellings that may occur, see `cloud::whisper_prompt`
    before: Option<String>,
}

#[cfg(test)]
impl Told {
    pub fn new(model: &str, language: Option<&str>, before: Option<&str>) -> Self {
        Self { model: model.into(), language: language.map(str::to_string), before: before.map(str::to_string) }
    }
}

/// What a dictation wants from the models on this Mac
struct Wanted {
    /// `None`: the model of the transcription settings
    own: Option<LocalModel>,
    language: Option<String>,
    before: Option<String>,
}

impl Wanted {
    fn new(own: Option<LocalModel>, mode: &Mode, words: &[String]) -> Self {
        let language = language_of(mode);
        Self { own, before: cloud::whisper_prompt(words, language.as_deref()), language }
    }

    /// Of a mode whose sound stays here, or for what is written here besides the text of a company
    fn of_mode(mode: &Mode, words: &[String]) -> Self {
        Self::new(mode.voice_model.as_deref().and_then(LocalModel::from_id), mode, words)
    }

    async fn voice<R: Runtime>(&self, app: &AppHandle<R>) -> Result<Voice, String> {
        // Before the setup is finished there are no settings to ask for a model
        if app.try_state::<crate::state::AppState>().is_none() {
            return Err("Finish the setup of Tandem first.".to_string());
        }
        LAST_USE.note();
        // A phrase of a meeting can have the model that is asked here
        let _need = Effort::Fast.need();
        let language = self.language.as_deref().map(of_tinyasr);
        let ((engine, loaded), note) = match &self.own {
            None => (get_engine_for_dictation(app, None, language).await?, None),
            Some(own) => match get_engine_for_dictation(app, Some(own), language).await {
                Ok((engine, loaded)) if loaded == own.name => ((engine, loaded), None),
                Ok(engine) => (engine, Some("A meeting or an import needs its own model now, so that one has written the text.".to_string())),
                Err(e) => {
                    log::warn!("The voice model of a mode is not there: {}", e);
                    let reason = e.trim_end_matches('.').to_string();
                    let engine = get_engine_for_dictation(app, None, language).await.inspect_err(|e| log::error!("Nor is the one of the settings: {}", e));
                    (engine.map_err(|_| e)?, Some(format!("{reason}. The model of the settings has written the text.")))
                }
            },
        };
        let name = match &engine {
            TranscriptionEngine::Whisper(_) => "Whisper",
            TranscriptionEngine::Parakeet(_) => "Parakeet",
            TranscriptionEngine::Provider(provider) => provider.provider_name(),
        };
        let model = format!("{name} {loaded}").trim().to_string();
        // Parakeet is not told a language
        let language = self.language.clone().filter(|_| !matches!(engine, TranscriptionEngine::Parakeet(_)));
        Ok(Voice { engine, loaded, told: Told { model, language, before: self.before.clone() }, note })
    }
}

/// A model on this Mac that is ready to listen
struct Voice {
    engine: TranscriptionEngine,
    /// The model that the engine had then
    loaded: String,
    told: Told,
    /// Why it is not the wanted model
    note: Option<String>,
}

impl Voice {
    async fn hear(&self, samples: Vec<f32>) -> Result<String, String> {
        let language = self.told.language.as_deref();
        match &self.engine {
            TranscriptionEngine::Whisper(engine) => {
                let text = engine.transcribe_audio_after(samples, language.map(|language| spoken(language).to_string()), self.told.before.as_deref()).await;
                text.map(|text| text::without_inventions(&text)).map_err(|e| e.to_string())
            }
            TranscriptionEngine::Parakeet(engine) => engine.transcribe_audio(samples, Effort::Fast).await.map_err(|e| e.to_string()),
            TranscriptionEngine::Provider(provider) => {
                provider.transcribe(samples, language.map(|language| of_tinyasr(language).to_string()), Effort::Fast).await.map(|heard| heard.text).map_err(|e| e.to_string())
            }
        }
    }

    /// One after another. A recording that begins, or the next dictation in another mode, can load its own model into
    /// the engine meanwhile. That one may not know the language, so the model is looked for again with `again`.
    async fn hear_all<F>(&mut self, again: impl Fn() -> F, pieces: Vec<Piece>, progress: Option<&Progress>) -> Result<Vec<Heard>, String>
    where
        F: Future<Output = Result<Self, String>>,
    {
        const TRIES: usize = 3;
        let mut texts = Vec::new();
        for piece in pieces {
            piece.begin(progress);
            let mut tries = 1;
            let text = loop {
                if self.engine.get_current_model().await.as_ref() != Some(&self.loaded) {
                    *self = again().await?;
                }
                match self.hear(piece.samples.clone()).await {
                    Ok(text) => break text,
                    Err(e) if tries == TRIES => return Err(e),
                    Err(e) => log::warn!("A piece of a dictation is written once more: {}", e),
                }
                tries += 1;
            };
            texts.push((text, piece.speech));
        }
        // A long file takes a while
        LAST_USE.note();
        Ok(texts)
    }
}

/// Load the model while the user still speaks. Returns why it is not the one of the mode, if it is another one.
pub async fn prepare<R: Runtime>(app: &AppHandle<R>, mode: &Mode) -> Result<Option<String>, String> {
    Wanted::of_mode(mode, &[]).voice(app).await.map(|voice| voice.note)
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
    /// What the model has needed while the user still spoke
    pub before_stop: Duration,
}

/// The choice of the mode, or the one of the transcription settings
pub fn language_of(mode: &Mode) -> Option<String> {
    mode.language.clone().or_else(crate::get_language_preference_internal)
}

/// The company that gets the sound of a mode
pub fn company(mode: &Mode) -> Option<cloud::Model> {
    mode.voice_model.as_deref().and_then(cloud::Model::find)
}

/// Whether the sound of a mode stays on this Mac
pub fn is_local(mode: &Mode) -> bool {
    company(mode).is_none()
}

/// Whether nothing can write a dictation in this mode: there is no model on this Mac, and no key for a company either.
pub async fn missing<R: Runtime>(app: &AppHandle<R>, mode: &Mode) -> Option<Missing> {
    if let Some(model) = company(mode) {
        let state = app.try_state::<crate::state::AppState>()?;
        if cloud::has_key(state.db_manager.pool(), model).await {
            return None;
        }
    }
    missing_model(app).await
}

/// The size of the usual model in MB, if a click can bring it: the settings want its engine. What else they want is a
/// choice of the user.
pub async fn offered_download<R: Runtime>(app: &AppHandle<R>) -> Option<u32> {
    if configured_model(app).await.provider != "parakeet" {
        return None;
    }
    let models = crate::parakeet_engine::commands::parakeet_get_available_models().await.ok()?;
    models.iter().find(|model| model.name == DEFAULT_PARAKEET_MODEL).map(|model| model.size_mb)
}

/// With the voice model of the mode. If its company does not answer, a model on this computer writes it.
/// `ahead`: what was written while the user spoke. It is used only if the rest is written in the same way.
pub async fn write_down<R: Runtime>(
    app: &AppHandle<R>,
    samples: Vec<f32>,
    mode: &Mode,
    words: &[String],
    care: Care,
    progress: Option<&Progress>,
    ahead: Option<Ahead>,
) -> Result<Written, String> {
    let Some(model) = company(mode) else {
        return transcribe(app, samples, Wanted::of_mode(mode, words), care, progress, ahead).await;
    };
    estimate(app, progress, &format!("{} {}", model.company, model.name)).await;
    let failure = match in_cloud(app, model, samples.clone(), mode, words, care, progress).await {
        Ok(written) => return Ok(written),
        Err(e) => e,
    };
    log::warn!("A dictation is written on this computer instead: {}", failure);
    if let Some(progress) = progress {
        progress.start_over();
    }
    match transcribe(app, samples, Wanted::new(None, mode, words), care, progress, None).await {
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

/// Words that cost extra are sent only if the user wants it.
pub fn words_for<'a>(model: cloud::Model, mode: &Mode, words: &'a [String]) -> &'a [String] {
    if model.charges_for_words() && !mode.paid_words { &[] } else { words }
}

async fn in_cloud<R: Runtime>(
    app: &AppHandle<R>,
    model: cloud::Model,
    samples: Vec<f32>,
    mode: &Mode,
    words: &[String],
    care: Care,
    progress: Option<&Progress>,
) -> Result<Written, String> {
    let state = app.try_state::<crate::state::AppState>().ok_or("Finish the setup of Tandem first.")?;
    let pieces = pieces_of(samples, cloud::LONGEST_PIECE, care).await?;
    if pieces.is_empty() {
        return Ok(Default::default());
    }
    let language = language_of(mode);
    let words = words_for(model, mode, words);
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
    Ok(Written { text, model: format!("{} {}", model.company, model.name), segments, ..Default::default() })
}

/// The language that a voice model knows
pub fn spoken(language: &str) -> &str {
    match language {
        BRITISH => "en",
        TRADITIONAL => "zh",
        other => other,
    }
}

/// TinyASR has Traditional characters of its own
fn of_tinyasr(language: &str) -> &str {
    if language == BRITISH { spoken(language) } else { language }
}

/// The whole text, and when its sentences were said
pub fn join(texts: Vec<Heard>, language: Option<&str>) -> (String, Vec<Segment>) {
    let language = language.map(spoken);
    let texts: Vec<_> = texts.into_iter().map(|(text, speech)| (text::without_fillers(&text::printable(&text), language), speech)).filter(|(text, _)| !text.is_empty()).collect();
    let segments = texts.iter().flat_map(|(text, speech)| segments::by_sentence(&Spoken { text, speech: speech.clone() })).collect();
    (texts.into_iter().map(|(text, _)| text).collect::<Vec<_>>().join(" "), segments)
}

/// Only the text, for the live view
pub async fn preview<R: Runtime>(app: &AppHandle<R>, samples: Vec<f32>, mode: &Mode, care: Care) -> Result<String, String> {
    transcribe(app, samples, Wanted::of_mode(mode, &[]), care, None, None).await.map(|written| written.text)
}

/// Writes a finished part of a running dictation. Returns false if this ends here: the model has failed, or it is another
/// one now. Then everything is written after the stop, as if this had not been.
pub async fn write_part<R: Runtime>(app: &AppHandle<R>, pieces: Vec<Piece>, mode: &Mode, words: &[String], ahead: &mut Ahead) -> bool {
    let begun = Instant::now();
    let wanted = Wanted::of_mode(mode, words);
    let heard = async {
        let mut voice = wanted.voice(app).await?;
        let texts = voice.hear_all(|| wanted.voice(app), pieces, None).await?;
        Ok::<_, String>((texts, voice.told))
    };
    match heard.await {
        Ok((texts, told)) => ahead.add(texts, told, begun.elapsed()),
        Err(e) => {
            log::warn!("Nothing more is written while the user speaks: {}", e);
            false
        }
    }
}

/// The text is empty if nothing was said.
async fn transcribe<R: Runtime>(
    app: &AppHandle<R>,
    samples: Vec<f32>,
    wanted: Wanted,
    care: Care,
    progress: Option<&Progress>,
    ahead: Option<Ahead>,
) -> Result<Written, String> {
    let samples = Arc::new(samples);
    let ahead = ahead.filter(|ahead| ahead.is_begun() && ahead.care() == care);
    let (mut ahead, mut pieces) = pieces_after(ahead, samples.clone(), care).await?;
    if pieces.is_empty() && !ahead.as_ref().is_some_and(Ahead::has_texts) {
        return Ok(Default::default());
    }
    let mut voice = wanted.voice(app).await?;
    if ahead.as_ref().is_some_and(|ahead| !ahead.fits(&voice.told)) {
        log::info!("The start of a dictation is written again: the model, the language or the vocabulary has changed");
        (ahead, pieces) = pieces_after(None, samples, care).await?;
    }
    estimate(app, progress, &voice.told.model).await;
    let rest = voice.hear_all(|| wanted.voice(app), pieces, progress).await?;
    if let Some(progress) = progress {
        progress.end_piece();
    }
    let before_stop = ahead.as_ref().map(Ahead::work).unwrap_or_default();
    let texts = ahead.map(Ahead::into_texts).unwrap_or_default().into_iter().chain(rest).collect();
    let Voice { told: Told { model, language, .. }, note, .. } = voice;
    let (text, segments) = join(texts, language.as_deref());
    Ok(Written { text, model, note, segments, before_stop })
}

/// What is left to write: everything, or only the end
async fn pieces_after(ahead: Option<Ahead>, samples: Arc<Vec<f32>>, care: Care) -> Result<(Option<Ahead>, Vec<Piece>), String> {
    let pieces = tokio::task::spawn_blocking(move || {
        if let Some(mut ahead) = ahead {
            match ahead.rest(&samples) {
                Ok(rest) => return Ok((Some(ahead), rest)),
                Err(e) => log::warn!("The start of a dictation is written again: {}", e),
            }
        }
        pieces(&samples, LONGEST_PIECE, care).map(|pieces| (None, pieces))
    });
    pieces.await.map_err(|e| e.to_string())?.map_err(|e: anyhow::Error| e.to_string())
}

/// The loudest moment of each 20 ms
pub fn peaks(samples: &[f32], rate: u32) -> Vec<f32> {
    samples.chunks(rate as usize / 50).map(|part| part.iter().fold(0.0, |peak: f32, s| peak.max(s.abs()))).collect()
}

/// Quiet speech is as loud as in a meeting, whose sound is evened out too. Otherwise nothing is recognized in it.
pub fn gain(mut peaks: Vec<f32>) -> f32 {
    const WANTED: f32 = 0.5;
    const MOST: f32 = 30.0;
    /// Below this it is only the noise of the microphone
    const NOISE: f32 = 0.003;
    // The loudest moments without single clicks: the 95th percentile
    peaks.sort_by(f32::total_cmp);
    let loud = peaks.get((peaks.len() * 95 / 100).min(peaks.len().saturating_sub(1))).copied().unwrap_or_default();
    if loud > NOISE && loud < WANTED { (WANTED / loud).min(MOST) } else { 1.0 }
}

/// Also without a gain nothing stays above 1, which the VAD refuses. A voice that is too loud for its microphone gets there
/// when it is brought to `SAMPLE_RATE`.
pub fn amplify(mut samples: Vec<f32>, gain: f32) -> Vec<f32> {
    samples.iter_mut().for_each(|sample| *sample = (*sample * gain).clamp(-1.0, 1.0));
    samples
}

pub fn louder(samples: Vec<f32>) -> Vec<f32> {
    let gain = gain(peaks(&samples, SAMPLE_RATE));
    amplify(samples, gain)
}

/// A part of the sound that a model takes at once
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub samples: Vec<f32>,
    /// Where something is said, in seconds from the start of the whole sound. Never empty.
    pub speech: Vec<(f64, f64)>,
}

impl Piece {
    fn begin(&self, progress: Option<&Progress>) {
        if let Some(progress) = progress {
            progress.begin_piece(self.speech[0].0, self.samples.len() as f64 / SAMPLE_RATE as f64);
        }
    }

    /// The same piece in a sound that has so many seconds before
    pub fn later(self, seconds: f64) -> Self {
        Self { speech: self.speech.into_iter().map(|(start, end)| (start + seconds, end + seconds)).collect(), ..self }
    }
}

async fn pieces_of(samples: Vec<f32>, longest: usize, care: Care) -> Result<Vec<Piece>, String> {
    let pieces = tokio::task::spawn_blocking(move || pieces(&samples, longest, care));
    pieces.await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

fn index(second: f64, length: usize) -> usize {
    ((second.max(0.0) * SAMPLE_RATE as f64) as usize).min(length)
}

/// What a model gets of a sound
pub fn pieces(samples: &[f32], longest: usize, care: Care) -> anyhow::Result<Vec<Piece>> {
    let loud = louder(samples.to_vec());
    let speech = get_speech_chunks(&[&LEAD[..], &loud].concat(), LONG_PAUSE_MS)?;
    let speech = speech.iter().map(|part| (part.start_timestamp_ms / 1000.0 - LEAD_SECONDS, part.end_timestamp_ms / 1000.0 - LEAD_SECONDS)).collect();
    Ok(cut(&loud, samples, &with_short_words(&loud, speech, false, false), longest, care))
}

/// The VAD often misses a short word like "it" or "yes" that stands alone in a long pause. But it is louder than the rest
/// of the pause, and must not be left out with it. `before` and `after`: whether somebody speaks there too, so that the
/// sound begins or ends with a pause.
pub fn with_short_words(samples: &[f32], speech: Vec<(f64, f64)>, before: bool, after: bool) -> Vec<(f64, f64)> {
    let end = samples.len() as f64 / SAMPLE_RATE as f64;
    let mut last = before.then_some(0.0);
    let mut all = Vec::new();
    for part in speech {
        if let Some(last) = last {
            all.extend(loud_parts(samples, last, part.0));
        }
        last = Some(part.1);
        all.push(part);
    }
    if let Some(last) = last.filter(|_| after) {
        all.extend(loud_parts(samples, last, end));
    }
    all
}

/// What stands out between these seconds
fn loud_parts(samples: &[f32], from: f64, to: f64) -> Vec<(f64, f64)> {
    const WINDOW: usize = SAMPLE_RATE as usize / 10;
    const STEP: usize = WINDOW / 2;
    let (first, end) = (index(from, samples.len()), index(to, samples.len()));
    let pause = samples.get(first..end).unwrap_or_default();
    let loudness: Vec<f32> = pause.windows(WINDOW).step_by(STEP).map(|part| (part.iter().map(|s| s * s).sum::<f32>() / WINDOW as f32).sqrt()).collect();
    let mut sorted = loudness.clone();
    sorted.sort_by(f32::total_cmp);
    // No room is silent. Most of a pause is only its noise.
    let Some(noise) = sorted.get(sorted.len() / 4) else { return Vec::new() };
    let limit = (3.0 * noise).max(SILENCE);
    let second = |window: usize| (first + window * STEP) as f64 / SAMPLE_RATE as f64;
    let mut parts: Vec<(f64, f64)> = Vec::new();
    for window in (0..loudness.len()).filter(|window| loudness[*window] > limit) {
        let part = (second(window), second(window + 2));
        match parts.last_mut() {
            Some(last) if last.1 >= part.0 => last.1 = part.1,
            _ => parts.push(part),
        }
    }
    parts
}

/// Everything from the first to the last word. Of a long pause only the edges stay: models write into silence what nobody
/// has said, and it takes their time. But the first word needs a moment of silence before it. `speech` in seconds, with a
/// long pause after each part. `recorded` is the same sound before it was made louder, for users who want that.
/// If all pauses stay, only a whole piece without any voice is left out.
pub fn cut(samples: &[f32], recorded: &[f32], speech: &[(f64, f64)], longest: usize, care: Care) -> Vec<Piece> {
    let seconds = |samples: usize| samples as f64 / SAMPLE_RATE as f64;
    let mut kept: Vec<Range<usize>> = Vec::new();
    let speech: Vec<(f64, f64)> = speech.iter().map(|(start, end)| (start.max(0.0), end.min(seconds(samples.len())))).filter(|(start, end)| end > start).collect();
    let silence = speech.first().map_or(0, |(start, _)| index(MARGIN - start, usize::MAX));
    // Where something is said, and how much was left out before it
    let mut said: Vec<(f64, f64, f64)> = Vec::new();
    let mut left_out = 0;
    for (start, end) in speech {
        let part = if care.shortens_pauses { index(start - MARGIN, samples.len())..index(end + MARGIN, samples.len()) } else { 0..samples.len() };
        match kept.last_mut() {
            Some(last) if last.end >= part.start => last.end = part.end,
            last => {
                left_out += part.start - last.map_or(0, |last| last.end);
                kept.push(part);
            }
        }
        said.push((start, end, (left_out as f64 - silence as f64) / SAMPLE_RATE as f64));
    }
    let joined = |sound: &[f32]| std::iter::repeat_n(0.0, silence).chain(kept.iter().flat_map(|part| &sound[part.clone()]).copied()).collect::<Vec<f32>>();
    let samples = joined(samples);
    let end_timestamp_ms = seconds(samples.len()) * 1000.0;
    let whole = SpeechSegment { samples, start_timestamp_ms: 0.0, end_timestamp_ms, confidence: 1.0 };
    let inside = |from: f64, to: f64| {
        let parts = said.iter().map(|(start, end, left_out)| (start.max(from + left_out), end.min(to + left_out)));
        parts.filter(|(start, end)| end > start).collect::<Vec<_>>()
    };
    let mut pieces = split_segment_at_silence(&whole, longest);
    // A moment at the end is often only silence, and otherwise it is understood better with what is before it
    if let [.., before, last] = &mut pieces[..] {
        if last.samples.len() < MOMENT && before.samples.len() + last.samples.len() <= longest + MOMENT {
            before.samples.append(&mut last.samples);
            before.end_timestamp_ms = last.end_timestamp_ms;
            pieces.pop();
        }
    }
    if !care.evens_loudness {
        // Only where to cut was found in the louder sound
        let recorded = joined(recorded);
        for piece in &mut pieces {
            let begin = (piece.start_timestamp_ms / 1000.0 * SAMPLE_RATE as f64).round() as usize;
            piece.samples = recorded[begin..begin + piece.samples.len()].to_vec();
        }
    }
    let pieces = pieces.into_iter().map(|piece| Piece { speech: inside(piece.start_timestamp_ms / 1000.0, piece.end_timestamp_ms / 1000.0), samples: piece.samples });
    pieces.filter(|piece| !piece.speech.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::transcription::{TranscriptResult, TranscriptionError, TranscriptionProvider};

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
    fn words_that_cost_extra_are_a_choice() {
        let words = ["Priya".to_string()];
        let sent = |id, paid_words| words_for(cloud::Model::find(id).unwrap(), &Mode { paid_words, ..Default::default() }, &words).len();
        assert_eq!((sent("elevenLabs/scribe_v3", false), sent("elevenLabs/scribe_v3", true)), (0, 1));
        assert_eq!((sent("deepgram/nova-3", false), sent("openai/gpt-transcribe", false)), (1, 1));
    }

    #[test]
    fn a_spelling_is_no_language_of_a_voice_model() {
        let languages = ["en-GB", "zh-Hant", "ru", "auto-translate", "ru,en"].map(spoken);
        assert_eq!(languages, ["en", "zh", "ru", "auto-translate", "ru,en"]);
    }

    /// Two modes share an engine: the name of the model that it has now. Each text tells who has written it.
    struct Shared(Arc<Mutex<Option<&'static str>>>);

    #[async_trait::async_trait]
    impl TranscriptionProvider for Shared {
        async fn transcribe(&self, audio: Vec<f32>, _: Option<String>, _: Effort) -> Result<TranscriptResult, TranscriptionError> {
            let mut loaded = self.0.lock().unwrap();
            let text = loaded.ok_or(TranscriptionError::EngineFailed("No model is loaded".into()))?.to_string();
            // What the next dictation does after this piece
            match audio[0] as usize {
                1 => *loaded = Some("other"),
                2 => *loaded = None,
                _ => {}
            }
            Ok(TranscriptResult { text, confidence: None, is_partial: false })
        }

        async fn is_model_loaded(&self) -> bool {
            self.0.lock().unwrap().is_some()
        }

        async fn get_current_model(&self) -> Option<String> {
            self.0.lock().unwrap().map(str::to_string)
        }

        fn provider_name(&self) -> &'static str {
            "Shared"
        }
    }

    #[tokio::test]
    async fn the_next_dictation_does_not_change_the_model_of_the_last_one() {
        let engine = Arc::new(Mutex::new(None));
        let loads = std::cell::Cell::new(0);
        let load = || {
            loads.set(loads.get() + 1);
            *engine.lock().unwrap() = Some("own");
            let voice = Voice { engine: TranscriptionEngine::Provider(Arc::new(Shared(engine.clone()))), loaded: "own".into(), told: Told::default(), note: None };
            std::future::ready(Ok(voice))
        };
        let mut voice = load().await.unwrap();
        let pieces = [0.0, 1.0, 0.0, 2.0, 0.0].map(|event| Piece { samples: vec![event], speech: vec![(0.0, 1.0)] }).to_vec();
        let texts = voice.hear_all(load, pieces, None).await.unwrap();
        assert!(texts.len() == 5 && texts.iter().all(|(text, _)| text == "own"), "{texts:?}");
        assert_eq!(loads.get(), 3);
    }

    #[test]
    fn a_word_that_is_alone_in_a_pause_stays() {
        let rate = SAMPLE_RATE as usize;
        let mut seed = 1u32;
        let mut noise = |volume: f32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 16) as f32 / 32_768.0 - 1.0) * volume
        };
        for volume in [0.0, 0.001, 0.08] {
            let mut sound: Vec<f32> = (0..30 * rate).map(|_| noise(volume)).collect();
            assert_eq!(with_short_words(&sound, vec![(2.0, 5.0), (25.0, 28.0)], true, true), [(2.0, 5.0), (25.0, 28.0)], "{volume}");
            // Of 0.2 seconds
            for start in [1.0, 10.0, 29.0] {
                let at = (start * rate as f64) as usize;
                sound[at..at + rate / 5].iter_mut().enumerate().for_each(|(at, sample)| *sample += (at as f32 * 0.1).sin() * 0.4);
            }
            let found = |before, after| {
                let all = with_short_words(&sound, vec![(2.0, 5.0), (25.0, 28.0)], before, after);
                let (short, long): (Vec<_>, Vec<_>) = all.into_iter().partition(|(start, end)| end - start < 1.0);
                assert_eq!(long, [(2.0, 5.0), (25.0, 28.0)]);
                assert!(short.iter().all(|(start, end)| (start - start.round()).abs() < 0.11 && end - start >= 0.2), "{short:?}");
                short.iter().map(|(start, _)| start.round() as usize).collect::<Vec<_>>()
            };
            assert_eq!(found(true, true), [1, 10, 29], "{volume}");
            // What is before the first word of a dictation or after its last one is never sent
            assert_eq!(found(false, false), [10], "{volume}");
        }
        assert!(with_short_words(&vec![0.5; rate], Vec::new(), false, true).is_empty());
    }

    /// As it is if the user has changed nothing
    fn cut_all(sound: &[f32], speech: &[(f64, f64)]) -> Vec<Piece> {
        cut(sound, sound, speech, LONGEST_PIECE, Care::default())
    }

    #[tokio::test]
    async fn the_model_goes_some_time_after_its_last_use() {
        const LONG: Duration = Duration::from_secs(20);
        let last = LastUse { at: Mutex::new(None), news: Notify::const_new() };
        let keep = Mutex::new(Duration::ZERO);
        let over = || last.wait_until_over(|| *keep.lock().unwrap());
        let is_waiting = |time| async move { tokio::time::timeout(time, over()).await.is_err() };
        // It was not used, so there is nothing to give back
        assert!(is_waiting(Duration::from_millis(50)).await);
        // A use ends the wait for the first one, and its time counts from the last one
        *keep.lock().unwrap() = Duration::from_millis(300);
        let start = Instant::now();
        let uses = async {
            for _ in 0..4 {
                tokio::time::sleep(Duration::from_millis(50)).await;
                last.note();
            }
        };
        assert!(tokio::time::timeout(LONG, async { tokio::join!(over(), uses) }).await.is_ok());
        assert!(start.elapsed() >= Duration::from_millis(500));
        // Another time to keep it counts at once
        last.note();
        *keep.lock().unwrap() = Duration::from_secs(3600);
        let shorter = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            *keep.lock().unwrap() = Duration::from_millis(60);
            last.keep_time_changed();
        };
        assert!(tokio::time::timeout(LONG, async { tokio::join!(over(), shorter) }).await.is_ok());
        // Given back once
        assert!(last.is_over(Duration::ZERO) && !last.is_over(Duration::ZERO));
        assert!(is_waiting(Duration::from_millis(50)).await);
    }

    #[test]
    fn a_long_pause_is_left_out_and_the_times_stay() {
        let rate = SAMPLE_RATE as usize;
        // The last two parts are so near that nothing is left out between them
        let sound: Vec<f32> = (0..80 * rate).map(|at| at as f32).collect();
        let pieces = cut_all(&sound, &[(1.0, 4.0), (64.0, 66.0), (66.3, 70.0)]);
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].speech, [(1.0, 4.0), (64.0, 66.0), (66.3, 70.0)]);
        let kept = &pieces[0].samples;
        assert_eq!(kept.len(), (3.4 * rate as f64) as usize + (6.4 * rate as f64) as usize);
        assert_eq!((kept[0], kept[kept.len() - 1]), (0.8 * rate as f32, 70.2 * rate as f32 - 1.0));
        // Straight from one edge to the other
        let border = (3.4 * rate as f64) as usize;
        assert_eq!((kept[border - 1], kept[border]), (4.2 * rate as f32 - 1.0, 63.8 * rate as f32));
        assert!(cut_all(&sound, &[]).is_empty());
        // What lies outside, or has no end yet
        let last = cut_all(&sound, &[(-5.0, -1.0), (-1.0, 2.0), (78.0, f64::INFINITY)]);
        assert_eq!(last[0].speech, [(0.0, 2.0), (78.0, 80.0)]);
    }

    #[test]
    fn a_piece_never_has_only_silence() {
        let rate = SAMPLE_RATE as usize;
        let mut sound = vec![0.3; 50 * rate];
        // The quietest place for a cut is at the very end
        sound[(26.0 * rate as f64) as usize..].fill(0.0);
        let pieces = cut_all(&sound, &[(1.0, 26.0)]);
        assert_eq!((pieces.len(), pieces[0].samples.len(), &pieces[0].speech[..]), (1, (25.4 * rate as f64) as usize, &[(1.0, 26.0)][..]));
        // A longer end is a piece of its own
        assert_eq!(cut_all(&sound, &[(1.0, 32.0)]).len(), 2);
        let many: Vec<_> = (0..5).map(|part| (part as f64 * 10.0, part as f64 * 10.0 + 6.0)).collect();
        let pieces = cut_all(&sound, &many);
        assert_eq!(pieces.len(), 2);
        let said: f64 = pieces.iter().flat_map(|piece| &piece.speech).map(|(start, end)| end - start).sum();
        assert!((said - 30.0).abs() < 0.01, "{said}");
    }

    #[test]
    fn the_first_word_has_silence_before_it() {
        let quiet = SAMPLE_RATE as usize / 5;
        let sound = vec![0.4; 3 * SAMPLE_RATE as usize];
        let piece = &cut_all(&sound, &[(0.0, 1.0)])[0];
        assert!(piece.samples[..quiet].iter().all(|sample| *sample == 0.0) && piece.samples[quiet] == 0.4);
        // The times are still those of the sound
        assert_eq!(piece.speech, [(0.0, 1.0)]);
        // Here the sound itself has enough before the word
        let piece = &cut_all(&sound, &[(1.0, 2.0)])[0];
        assert!(piece.samples[0] == 0.4 && piece.speech.len() == 1 && (piece.speech[0].0 - 1.0).abs() < 0.001);
    }

    #[test]
    fn silence_has_no_pieces() {
        for care in [Care::default(), Care { shortens_pauses: false, evens_loudness: false }] {
            assert!(pieces(&vec![0.0; 30 * SAMPLE_RATE as usize], LONGEST_PIECE, care).unwrap().is_empty());
            assert!(pieces(&[], LONGEST_PIECE, care).unwrap().is_empty());
        }
    }

    #[test]
    fn with_all_pauses_the_model_gets_the_whole_sound() {
        let rate = SAMPLE_RATE as usize;
        let care = Care { shortens_pauses: false, ..Default::default() };
        let sound: Vec<f32> = (0..20 * rate).map(|at| 0.1 + at as f32 * 1e-7).collect();
        let speech = [(3.0, 5.0), (12.0, 14.0)];
        let pieces = cut(&sound, &sound, &speech, LONGEST_PIECE, care);
        assert!(pieces.len() == 1 && pieces[0].samples == sound);
        assert_eq!(pieces[0].speech, speech);
        // Every piece has its own words, and one that has none is not given to the model
        let sound = vec![0.0; 100 * rate];
        let speech = [(3.0, 5.0), (90.0, 95.0)];
        let pieces = cut(&sound, &sound, &speech, LONGEST_PIECE, care);
        assert_eq!(pieces.iter().flat_map(|piece| piece.speech.clone()).collect::<Vec<_>>(), speech);
        assert!(pieces.len() == 2 && pieces.iter().all(|piece| piece.samples.len() > 10 * rate));
        // The first word still has a moment before it, and its time stays
        let piece = &cut(&sound, &sound, &[(0.0, 1.0)], LONGEST_PIECE, care)[0];
        assert_eq!(piece.speech, [(0.0, 1.0)]);
    }

    #[test]
    fn a_model_can_get_the_sound_as_it_was_recorded() {
        let rate = SAMPLE_RATE as usize;
        let care = Care { evens_loudness: false, ..Default::default() };
        // The pause for the cut is at 24 seconds. Without the louder sound every place would seem quiet enough.
        let sound: Vec<f32> = (0..60 * rate).map(|at| if at / rate == 24 { 0.0 } else { (at as f32 * 0.1).sin() * 0.01 }).collect();
        let loud = louder(sound.clone());
        let speech = [(1.0, 55.0)];
        let (evened, plain) = (cut(&loud, &sound, &speech, LONGEST_PIECE, Care::default()), cut(&loud, &sound, &speech, LONGEST_PIECE, care));
        let shape = |pieces: &[Piece]| pieces.iter().map(|piece| (piece.samples.len(), piece.speech.clone())).collect::<Vec<_>>();
        assert!(plain.len() >= 2 && shape(&evened) == shape(&plain));
        assert!((20 * rate..25 * rate).contains(&plain[0].samples.len()), "it was not cut in the pause");
        let begin = (0.8 * rate as f64) as usize;
        assert_eq!(plain[0].samples, sound[begin..begin + plain[0].samples.len()]);
        let last = plain.last().unwrap();
        let end = (55.2 * rate as f64) as usize;
        assert_eq!(last.samples, sound[end - last.samples.len()..end]);
        assert!(evened[0].samples.iter().fold(0.0, |peak: f32, sample| peak.max(*sample)) > 0.25);
    }
}
