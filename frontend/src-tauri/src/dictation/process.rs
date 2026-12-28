//! From the sound of a dictation to the text in the other program.

use super::history::{self, audio_path, Dictation};
use super::macos::{self, Field, Target};
use super::modes::Mode;
use super::prompt::{self, Context};
use super::settings::Settings;
use super::vocabulary::Vocabulary;
use super::capture::Recorded;
use super::{capture, speech, text, Outcome, IN_BACKGROUND};
use crate::audio::decoder::decode_audio_file;
use crate::state::AppState;
use crate::summary::claude_code;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};

/// The text is inserted without the language model after this
const MODEL_LIMIT: Duration = Duration::from_secs(60);

pub struct Job {
    pub saved: JoinHandle<Result<(Dictation, Vec<f32>), String>>,
    pub mode: Mode,
    /// Where the dictation began
    pub target: Target,
    pub copied_text: Option<String>,
    pub settings: Settings,
    /// Press Return after the text
    pub sends: bool,
}

pub async fn run(app: &AppHandle, job: Job) -> Outcome {
    match process(app, job).await {
        Ok(outcome) => outcome,
        Err(e) => {
            log::error!("A dictation failed: {}", e);
            Outcome::Failed(e)
        }
    }
}

/// Puts the sound into the history before anything else, so that nothing that was said is lost.
pub async fn keep(app: AppHandle, recorded: Recorded, mode_name: String, target: Target) -> Result<(Dictation, Vec<f32>), String> {
    remember(app, move || recorded.resampled(), mode_name, target.app_id, target.app_name).await
}

/// The same for the sound of a file.
async fn keep_file(app: AppHandle, path: PathBuf, mode_name: String) -> Result<(Dictation, Vec<f32>), String> {
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
    remember(app, move || Ok(decode_audio_file(&path)?.to_whisper_format()), mode_name, None, name).await
}

async fn remember(
    app: AppHandle,
    samples: impl FnOnce() -> anyhow::Result<Vec<f32>> + Send + 'static,
    mode_name: String,
    app_id: Option<String>,
    app_name: Option<String>,
) -> Result<(Dictation, Vec<f32>), String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let id = uuid::Uuid::new_v4().to_string();
    let path = audio_path(&data_dir, &id);
    let samples = tokio::task::spawn_blocking(move || {
        let samples = samples()?;
        if let Err(e) = save_wav(&path, &samples) {
            log::error!("The sound of a dictation was not saved: {}", e);
        }
        anyhow::Ok(samples)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let dictation = Dictation {
        id,
        created_at: chrono::Utc::now().to_rfc3339(),
        raw_text: String::new(),
        result: None,
        error: Some(history::PENDING.to_string()),
        mode_name,
        app_id,
        app_name,
        duration_ms: samples.len() as i64 * 1000 / capture::SAMPLE_RATE as i64,
        voice_ms: 0,
        language_ms: None,
        words: 0,
    };
    if let Some(state) = app.try_state::<AppState>() {
        match history::save(state.db_manager.pool(), &dictation).await {
            Ok(()) => changed(&app),
            Err(e) => log::error!("A dictation is not in the history: {}", e),
        }
    }
    Ok((dictation, samples))
}

async fn process(app: &AppHandle, job: Job) -> Result<Outcome, String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let (mut dictation, samples) = job.saved.await.map_err(|e| e.to_string())??;
    let context = Context {
        application: None,
        selected_text: job.target.selected_text.filter(|_| job.mode.context.selected_text),
        copied_text: job.copied_text.filter(|_| job.mode.context.copied_text),
    };
    let written = write(app, &data_dir, &mut dictation, samples, &job.mode, context, true).await;
    // Before the paste: whatever happens there, the text is in the history
    save(app, &dictation).await;
    written?;
    let result = dictation.result.as_deref().unwrap_or(&dictation.raw_text).trim();
    if result.is_empty() {
        return Ok(Outcome::NoSpeech);
    }
    Ok(insert(result, &job.mode, &job.settings, job.sends).await)
}

/// The sound of a file. Its text only goes into the history: when it is done, the user is somewhere else.
pub async fn file(app: &AppHandle, path: PathBuf, mode: Mode) -> Outcome {
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let written = async {
        let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        let (mut dictation, samples) = keep_file(app.clone(), path, mode.name.clone()).await?;
        let written = write(app, &data_dir, &mut dictation, samples, &mode, Context::default(), false).await;
        save(app, &dictation).await;
        written
    };
    match written.await {
        Ok(()) => Outcome::FileWritten(name),
        Err(e) => {
            log::error!("A file was not written down: {}", e);
            Outcome::Failed(e)
        }
    }
}

/// The same sound in another mode. What was on the screen then is not known any more.
pub async fn again(app: &AppHandle, id: &str, mode: Mode) -> Result<Dictation, String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let state = app.try_state::<AppState>().ok_or("The history is not ready.")?;
    let old = history::get(state.db_manager.pool(), id).await.map_err(|e| e.to_string())?;
    let mut dictation = old.ok_or("There is no such dictation.")?;
    let path = audio_path(&data_dir, id);
    let samples = tokio::task::spawn_blocking(move || {
        decode_audio_file(&path).map(|audio| audio.to_whisper_format())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|_| "The sound of this dictation is gone.")?;
    IN_BACKGROUND.fetch_add(1, Ordering::Relaxed);
    let written = write(app, &data_dir, &mut dictation, samples, &mode, Context::default(), false).await;
    IN_BACKGROUND.fetch_sub(1, Ordering::Relaxed);
    // A failure leaves the old text as it was
    written?;
    if let (Some(error), None) = (&dictation.error, &dictation.result) {
        return Err(error.clone());
    }
    save(app, &dictation).await;
    Ok(dictation)
}

/// Fills in the text. An error of the language model is only noted, because there is still the raw text.
async fn write(
    app: &AppHandle,
    data_dir: &Path,
    dictation: &mut Dictation,
    samples: Vec<f32>,
    mode: &Mode,
    mut context: Context,
    is_live: bool,
) -> Result<(), String> {
    let vocabulary = Vocabulary::load(data_dir).unwrap_or_else(|e| {
        log::error!("The vocabulary is not readable: {}", e);
        Vocabulary::default()
    });
    let begun = Instant::now();
    let text = speech::transcribe(app, samples, mode.language.clone()).await.inspect_err(|e| dictation.error = Some(e.clone()))?;
    dictation.raw_text = vocabulary.replace(&text);
    dictation.voice_ms = begun.elapsed().as_millis() as i64;
    dictation.mode_name = mode.name.clone();
    (dictation.result, dictation.error, dictation.language_ms) = (None, None, None);
    if prompt::needs_model(mode) && !dictation.raw_text.trim().is_empty() {
        let begun = Instant::now();
        if is_live && mode.context.application {
            context.application = describe(&macos::target().await);
        }
        let (instructions, message) = prompt::build(mode, &dictation.raw_text, &context, &vocabulary.spellings());
        let answer = claude_code::generate(&mode.language_model, &instructions, &message, |_| {});
        match tokio::time::timeout(MODEL_LIMIT, answer).await {
            Ok(Ok(text)) if !text.trim().is_empty() => dictation.result = Some(vocabulary.replace(&text)),
            Ok(Ok(_)) => dictation.error = Some("The language model returned nothing.".into()),
            Ok(Err(e)) => dictation.error = Some(e),
            Err(_) => dictation.error = Some("The language model took too long.".into()),
        }
        dictation.language_ms = Some(begun.elapsed().as_millis() as i64);
    }
    dictation.words = text::count_words(dictation.result.as_deref().unwrap_or(&dictation.raw_text));
    Ok(())
}

/// Into the field that has the cursor now: the user may have left and come back.
async fn insert(result: &str, mode: &Mode, settings: &Settings, sends: bool) -> Outcome {
    let is_transient = !settings.clipboard_history;
    if !mode.auto_paste.unwrap_or(settings.auto_paste) {
        macos::copy(result, is_transient);
        return Outcome::Copied { needs_permission: false };
    }
    if !macos::is_trusted(false) {
        macos::copy(result, is_transient);
        return Outcome::Copied { needs_permission: true };
    }
    let target = macos::target().await;
    // Nobody sees what is written into a password field
    if matches!(target.field, Field::Other | Field::Secure) {
        macos::copy(result, is_transient);
        return Outcome::Copied { needs_permission: false };
    }
    let text = text::fit(result, target.text_before.as_deref(), mode.fit_capital);
    // Where nothing tells whether there is a field, the text also stays on the clipboard
    let is_sure = target.field == Field::Text;
    let sends = sends || settings.shift_sends && macos::is_shift_down();
    macos::paste(&text, settings.keep_clipboard && is_sure, is_transient, sends);
    if is_sure { Outcome::Inserted } else { Outcome::MaybeInserted }
}

fn describe(target: &Target) -> Option<String> {
    let name = target.app_name.as_deref()?;
    Some(match &target.url {
        Some(url) => format!("{name}, {url}"),
        None => name.to_string(),
    })
}

async fn save(app: &AppHandle, dictation: &Dictation) {
    let Some(state) = app.try_state::<AppState>() else { return };
    match history::update(state.db_manager.pool(), dictation).await {
        Ok(_) => changed(app),
        Err(e) => log::error!("A dictation is not in the history: {}", e),
    }
}

/// The page loads the history again.
fn changed(app: &AppHandle) {
    use tauri::Emitter;
    let _ = app.emit("dictations-changed", ());
}

/// 16-bit WAV, 16 kHz mono
fn save_wav(path: &Path, samples: &[f32]) -> anyhow::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let size = samples.len() as u32 * 2;
    let rate = capture::SAMPLE_RATE;
    let mut wav = Vec::with_capacity(44 + size as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + size).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    for value in [1u16, 1] {
        wav.extend_from_slice(&value.to_le_bytes());
    }
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    for value in [2u16, 16] {
        wav.extend_from_slice(&value.to_le_bytes());
    }
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&((sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
    }
    std::fs::write(path, wav)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_sound_can_be_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = audio_path(dir.path(), "id");
        let samples: Vec<f32> = (0..16_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        save_wav(&path, &samples).unwrap();
        let read = decode_audio_file(&path).unwrap().to_whisper_format();
        assert_eq!(read.len(), samples.len());
        assert!(read.iter().zip(&samples).all(|(a, b)| (a - b).abs() < 0.001));
    }
}
