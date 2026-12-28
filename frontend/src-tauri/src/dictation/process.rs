//! From the sound of a dictation to the text in the other program.

use super::history::{self, audio_path, Dictation};
use super::macos::{self, Field, Pasted, Target};
use super::modes::{Mode, SUMMARY_MODEL};
use super::pictures::{self, Part, Shot};
use super::prompt::{self, Context};
use super::settings::Settings;
use super::vocabulary::Vocabulary;
use super::capture::Recorded;
use super::{capture, speech, text, Outcome, IN_BACKGROUND};
use crate::audio::decoder::decode_audio_file;
use crate::state::AppState;
use crate::summary::{claude_code, saved_model};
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
    /// The request of Claude Code that gets the text, instead of the program in front
    pub reply_to: Option<u64>,
    /// What was drawn on meanwhile
    pub shots: Vec<Shot>,
}

pub async fn run(app: &AppHandle, job: Job) -> Outcome {
    let reply_to = job.reply_to;
    let outcome = process(app, job).await;
    if let (Some(id), Ok(Outcome::NoSpeech) | Err(_)) = (reply_to, &outcome) {
        crate::agents::answer(id, "");
    }
    match outcome {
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
    // They go when this ends, however it does
    let shots = pictures::collect(job.shots).await;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let (mut dictation, samples) = job.saved.await.map_err(|e| e.to_string())??;
    // Nobody reads an answer to Claude Code before it is sent, so nothing from the screen may change it
    let is_seen = job.reply_to.is_none();
    let context = Context {
        application: None,
        selected_text: job.target.selected_text.filter(|_| job.mode.context.selected_text),
        copied_text: job.copied_text.filter(|_| is_seen && job.mode.context.copied_text),
    };
    let times = pictures::keep(&data_dir, &dictation.id, &shots).unwrap_or_else(|e| {
        log::error!("The pictures of a dictation are lost: {}", e);
        Vec::new()
    });
    let written = write(app, &data_dir, &mut dictation, samples, &times, &job.mode, context, is_seen).await;
    // Before the paste: whatever happens there, the text is in the history
    save(app, &dictation).await;
    written?;
    let result = dictation.result.as_deref().unwrap_or(&dictation.raw_text).trim();
    if result.is_empty() {
        return Ok(Outcome::NoSpeech);
    }
    let pictures = pictures::of(&data_dir, &dictation.id);
    if let Some(id) = job.reply_to {
        if crate::agents::answer(id, &pictures::with_paths(result, &pictures)) {
            return Ok(Outcome::Inserted);
        }
        // The user has answered in the terminal meanwhile
        macos::copy(result, !job.settings.clipboard_history);
        return Ok(Outcome::Copied { needs_permission: false });
    }
    Ok(insert(result, &pictures, &job.mode, &job.settings, job.sends).await)
}

/// The sound of a file. Its text only goes into the history: when it is done, the user is somewhere else.
pub async fn file(app: &AppHandle, path: PathBuf, mode: Mode) -> Outcome {
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let written = async {
        let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        let (mut dictation, samples) = keep_file(app.clone(), path, mode.name.clone()).await?;
        let written = write(app, &data_dir, &mut dictation, samples, &[], &mode, Context::default(), false).await;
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
    let times = pictures::times(&data_dir, id);
    let written = write(app, &data_dir, &mut dictation, samples, &times, &mode, Context::default(), false).await;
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
#[allow(clippy::too_many_arguments)]
async fn write(
    app: &AppHandle,
    data_dir: &Path,
    dictation: &mut Dictation,
    samples: Vec<f32>,
    // Seconds where something was drawn
    times: &[f64],
    mode: &Mode,
    mut context: Context,
    is_live: bool,
) -> Result<(), String> {
    let vocabulary = Vocabulary::load(data_dir).unwrap_or_else(|e| {
        log::error!("The vocabulary is not readable: {}", e);
        Vocabulary::default()
    });
    let begun = Instant::now();
    let mut texts = Vec::new();
    let pieces = if times.is_empty() { vec![samples] } else { pictures::cut(&samples, capture::SAMPLE_RATE as usize, times) };
    let count = pieces.len();
    for (index, piece) in pieces.into_iter().enumerate() {
        texts.push(speech::transcribe(app, piece, mode.language.clone()).await.inspect_err(|e| dictation.error = Some(e.clone()))?);
        if index + 1 < count {
            texts.push(pictures::mark(index + 1));
        }
    }
    texts.retain(|text| !text.is_empty());
    let text = texts.join(" ");
    dictation.raw_text = vocabulary.replace(&text);
    dictation.voice_ms = begun.elapsed().as_millis() as i64;
    dictation.mode_name = mode.name.clone();
    (dictation.result, dictation.error, dictation.language_ms) = (None, None, None);
    if prompt::needs_model(mode) && !pictures::without_marks(&dictation.raw_text).is_empty() {
        let begun = Instant::now();
        if is_live && mode.context.application {
            context.application = describe(&macos::target().await);
        }
        let mark = uuid::Uuid::new_v4().simple().to_string();
        let (instructions, message) = prompt::build(mode, &dictation.raw_text, &context, &vocabulary.spellings(), &mark);
        let answer = if mode.language_model == SUMMARY_MODEL {
            let state = app.try_state::<AppState>().ok_or("Finish the setup of Meetily first.")?;
            saved_model::ask(state.db_manager.pool(), data_dir.to_path_buf(), &instructions, &message, MODEL_LIMIT).await
        } else {
            let answer = claude_code::generate(&mode.language_model, &instructions, &message, |_| {});
            tokio::time::timeout(MODEL_LIMIT, answer).await.unwrap_or_else(|_| Err(saved_model::TOO_LONG.into()))
        };
        match answer {
            Ok(text) if !text.trim().is_empty() => dictation.result = Some(vocabulary.replace(&text::printable(&text))),
            Ok(_) => dictation.error = Some("The language model returned nothing.".into()),
            Err(e) => dictation.error = Some(e),
        }
        dictation.language_ms = Some(begun.elapsed().as_millis() as i64);
    }
    dictation.words = text::count_words(&pictures::without_marks(dictation.result.as_deref().unwrap_or(&dictation.raw_text)));
    Ok(())
}

/// Into the field that has the cursor now: the user may have left and come back.
async fn insert(result: &str, pictures: &[PathBuf], mode: &Mode, settings: &Settings, sends: bool) -> Outcome {
    let is_transient = !settings.clipboard_history;
    // Only a paste can bring the pictures too. They are in the history.
    let plain = if pictures.is_empty() { result.to_string() } else { pictures::without_marks(result) };
    if !mode.auto_paste.unwrap_or(settings.auto_paste) {
        macos::copy(&plain, is_transient);
        return Outcome::Copied { needs_permission: false };
    }
    if !macos::is_trusted(false) {
        macos::copy(&plain, is_transient);
        return Outcome::Copied { needs_permission: true };
    }
    let target = macos::target().await;
    // Nobody sees what is written into a password field
    if matches!(target.field, Field::Other | Field::Secure) {
        macos::copy(&plain, is_transient);
        return Outcome::Copied { needs_permission: false };
    }
    let fit = |text: &str| text::fit(text, target.text_before.as_deref(), mode.fit_capital);
    let is_terminal = is_terminal(&target);
    // What a model writes can depend on a text on the screen, so nobody but the user runs it as a command
    let is_risky = prompt::needs_model(mode) && (is_terminal || is_for_code(&target));
    let way = |keeps_clipboard| macos::Way {
        keeps_clipboard,
        is_transient,
        presses_return: !is_risky && (sends || settings.shift_sends && macos::is_shift_down()),
    };
    // A terminal can read files, for example for Claude Code. A line break or a tab would do something there.
    let text = match is_terminal || is_risky && settings.types_text {
        true if pictures.is_empty() => fit(&text::one_line(result)),
        true => fit(&text::one_line(&pictures::with_paths(result, pictures))),
        false => fit(&plain),
    };
    let is_sure = target.field == Field::Text;
    if settings.types_text {
        return match macos::type_text(&text, way(false)).await {
            false => Outcome::Interrupted,
            true if is_sure => Outcome::Inserted,
            true => Outcome::MaybeInserted { is_copied: false },
        };
    }
    let parts = if pictures.is_empty() || is_terminal {
        vec![Pasted::Text(text)]
    } else {
        let mut is_first = true;
        let part = |part| match part {
            // Only the start continues what is there
            Part::Text(text) => Pasted::Text(if std::mem::take(&mut is_first) { fit(&text) } else { text }),
            Part::Picture(number) => Pasted::Picture(pictures[number - 1].to_string_lossy().into_owned()),
        };
        pictures::parts(result, pictures.len()).into_iter().map(part).collect()
    };
    // Where nothing tells whether there is a field, the text also stays on the clipboard
    match macos::paste(&parts, way(settings.keep_clipboard && is_sure)).await {
        false => Outcome::Interrupted,
        true if is_sure => Outcome::Inserted,
        true => Outcome::MaybeInserted { is_copied: true },
    }
}

fn describe(target: &Target) -> Option<String> {
    let name = target.app_name.as_deref()?;
    Some(match target.url.as_deref().and_then(place) {
        Some(place) => format!("{name}, {place}"),
        None => name.to_string(),
    })
}

/// Which page or document it is, without what an address can hold besides: names, keys and searches
fn place(url: &str) -> Option<String> {
    let url = tauri::Url::parse(url).ok()?;
    match url.scheme() {
        "http" | "https" => Some(format!("{}{}", url.host_str()?, url.path().trim_end_matches('/'))),
        "file" => url.to_file_path().ok()?.file_name().map(|name| name.to_string_lossy().into_owned()),
        _ => None,
    }
}

/// There may be a terminal in it that does not tell so. Unknown programs count too.
fn is_for_code(target: &Target) -> bool {
    const EDITORS: [&str; 7] =
        ["com.microsoft.vscode", "com.todesktop", "com.jetbrains", "dev.zed", "com.exafunction", "com.apple.dt.xcode", "com.panic.nova"];
    target.is_for_code || target.app_id.as_ref().is_none_or(|id| EDITORS.iter().any(|editor| id.to_lowercase().starts_with(editor)))
}

/// Where Return runs what was written
fn is_terminal(target: &Target) -> bool {
    const TERMINALS: [&str; 15] = [
        "com.apple.terminal", "com.googlecode.iterm2", "dev.warp", "com.mitchellh.ghostty", "net.kovidgoyal.kitty",
        "org.alacritty", "io.alacritty", "com.github.wez", "co.zeit.hyper", "org.tabby", "com.termius", "com.raphaelamorim.rio",
        "dev.commandline.waveterm", "com.panic.prompt", "com.vandyke.securecrt",
    ];
    target.is_terminal || target.app_id.as_ref().is_some_and(|id| TERMINALS.iter().any(|terminal| id.to_lowercase().starts_with(terminal)))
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
    fn return_is_risky_where_it_can_run_something() {
        let target = |id: Option<&str>| Target { app_id: id.map(str::to_string), ..Default::default() };
        assert!(is_terminal(&target(Some("com.googlecode.iterm2"))) && !is_terminal(&target(Some("com.tinyspeck.slackmacgap"))));
        assert!(is_for_code(&target(None)) && is_for_code(&target(Some("com.microsoft.VSCode"))));
        assert!(!is_for_code(&target(Some("com.tinyspeck.slackmacgap"))));
        assert!(is_for_code(&Target { is_for_code: true, ..target(Some("org.example.shell")) }));
        assert!(is_terminal(&Target { is_terminal: true, ..target(Some("com.microsoft.VSCode")) }));
    }

    #[test]
    fn an_address_keeps_only_its_place() {
        let place = |url: &str| place(url).unwrap_or_default();
        assert_eq!(place("https://me:secret@mail.example.com/inbox/?token=1#a"), "mail.example.com/inbox");
        assert_eq!(place("https://example.com/"), "example.com");
        assert_eq!(place("file:///Users/me/Private/Offer%201.txt"), "Offer 1.txt");
        assert_eq!(place("data:text/html,hello") + &place("nonsense"), "");
    }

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
