//! From the sound of a dictation to the text in the other program.

use super::history::{self, audio_path, Dictation};
use super::macos::{self, Field, Pasted, Target};
use super::modes::{Mode, SUMMARY_MODEL};
use super::pictures::{self, Part, Shot};
use super::prompt::{self, Context};
use super::segments::{self, Segment};
use super::settings::Settings;
use super::vocabulary::Vocabulary;
use super::capture::{Recorded, SafeCopy};
use super::categories::{self, Category};
use super::{capture, modes, speech, text, Outcome, IN_BACKGROUND};
use crate::audio::decoder::decode_audio_file;
use crate::state::AppState;
use crate::summary::{claude_code, saved_model};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

/// The text is inserted without the language model after this
const MODEL_LIMIT: Duration = Duration::from_secs(60);

/// A dictation that is in the history before it is written
pub struct Kept {
    dictation: Dictation,
    samples: Vec<f32>,
    /// The sound and its entry are both on the disk
    is_safe: bool,
}

pub struct Job {
    pub saved: JoinHandle<Result<Kept, String>>,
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

/// How it ended, and the text
pub async fn run(app: &AppHandle, job: Job) -> (Outcome, String) {
    let reply_to = job.reply_to;
    let mut text = String::new();
    let outcome = process(app, job, &mut text).await;
    if let (Some(id), Ok(Outcome::NoSpeech) | Err(_)) = (reply_to, &outcome) {
        crate::agents::answer(id, "");
    }
    let outcome = outcome.unwrap_or_else(|e| {
        log::error!("A dictation failed: {}", e);
        Outcome::Failed(e)
    });
    (outcome, text)
}

/// Puts the sound into the history before anything else, so that nothing that was said is lost. Then the `copies`
/// on the disk can go.
pub async fn keep(
    app: AppHandle,
    recorded: Recorded,
    system: Option<Recorded>,
    copies: Vec<SafeCopy>,
    mode_name: String,
    target: Target,
) -> Result<Kept, String> {
    let kept = remember(app, move || sound(recorded, system), mode_name, target.app_id, target.app_name).await;
    if !kept.as_ref().is_ok_and(|kept| kept.is_safe) {
        // They come into the history after the next start
        copies.into_iter().for_each(SafeCopy::leave);
    }
    kept
}

/// Both are evened out first: a quiet voice must be heard next to a loud video.
fn sound(recorded: Recorded, system: Option<Recorded>) -> anyhow::Result<Vec<f32>> {
    let voice = recorded.resampled()?;
    match system.map(Recorded::resampled) {
        Some(Ok(system)) => Ok(capture::mix(speech::louder(voice), speech::louder(system))),
        Some(Err(e)) => {
            log::error!("The sound of the computer is not in the dictation: {}", e);
            Ok(voice)
        }
        None => Ok(voice),
    }
}

/// Dictations that were running when Meetily or the Mac crashed come into the history.
pub async fn recover(app: &AppHandle, data_dir: &Path) {
    let Ok(files) = std::fs::read_dir(data_dir.join("dictations")) else { return };
    let is_unfinished = |path: &PathBuf| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(capture::UNFINISHED));
    for path in files.flatten().map(|file| file.path()).filter(is_unfinished) {
        let file = path.clone();
        let samples = tokio::task::spawn_blocking(move || decode_audio_file(&file).map(|audio| audio.to_whisper_format())).await;
        let is_done = match samples {
            Ok(Ok(samples)) if samples.len() < capture::SAMPLE_RATE as usize / 2 => true,
            Ok(Ok(samples)) => match remember(app.clone(), move || Ok(samples), "Interrupted".into(), None, None).await {
                Ok(kept) => kept.is_safe,
                Err(_) => false,
            },
            _ => {
                // Not tried again and again, but not deleted either
                let aside = path.with_extension("damaged");
                log::error!("An interrupted dictation is not readable: {}", aside.display());
                let _ = std::fs::rename(&path, aside);
                continue;
            }
        };
        if !is_done {
            log::error!("An interrupted dictation could not be saved. It stays at {}", path.display());
        } else if let Err(e) = std::fs::remove_file(&path) {
            log::error!("The copy of an interrupted dictation was not deleted: {}", e);
        }
    }
}

/// The same for the sound of a file.
async fn keep_file(app: AppHandle, path: PathBuf, mode_name: String) -> Result<Kept, String> {
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
    remember(app, move || Ok(decode_audio_file(&path)?.to_whisper_format()), mode_name, None, name).await
}

async fn remember(
    app: AppHandle,
    samples: impl FnOnce() -> anyhow::Result<Vec<f32>> + Send + 'static,
    mode_name: String,
    app_id: Option<String>,
    app_name: Option<String>,
) -> Result<Kept, String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let id = uuid::Uuid::new_v4().to_string();
    let path = audio_path(&data_dir, &id);
    let file = path.clone();
    let samples = tokio::task::spawn_blocking(move || {
        let samples = samples()?;
        let saved = save_wav(&file, &samples).inspect_err(|e| log::error!("The sound of a dictation was not saved: {}", e));
        anyhow::Ok((samples, saved.is_ok()))
    });
    let samples = samples.await.map_err(|e| e.to_string()).and_then(|samples| samples.map_err(|e| e.to_string()));
    let mut dictation = Dictation {
        id,
        created_at: chrono::Utc::now().to_rfc3339(),
        raw_text: String::new(),
        result: None,
        error: Some(history::PENDING.to_string()),
        mode_name,
        app_id,
        app_name,
        duration_ms: samples.as_ref().map_or(0, |(samples, _)| samples.len() as i64 * 1000 / capture::SAMPLE_RATE as i64),
        voice_ms: 0,
        language_ms: None,
        words: 0,
        voice_model: None,
        language_model: None,
        prompt: None,
        segments: None,
    };
    if let Err(e) = &samples {
        dictation.error = Some(e.clone());
    }
    let is_in_history = match app.try_state::<AppState>() {
        Some(state) => {
            let saved = history::save(state.db_manager.pool(), &dictation).await;
            saved.inspect_err(|e| log::error!("A dictation is not in the history: {}", e)).is_ok()
        }
        None => false,
    };
    changed(&app);
    let (samples, has_sound) = samples?;
    if !is_in_history {
        // Nobody would find it, and nothing would delete it
        let _ = std::fs::remove_file(&path);
    }
    Ok(Kept { dictation, samples, is_safe: has_sound && is_in_history })
}

async fn process(app: &AppHandle, job: Job, done: &mut String) -> Result<Outcome, String> {
    // They go when this ends, however it does
    let shots = pictures::collect(job.shots).await;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let Kept { mut dictation, samples, .. } = job.saved.await.map_err(|e| e.to_string())??;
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
    if !save(app, &dictation).await {
        // Deleted while it was waiting: its pictures came after that
        super::commands::remove_files(&data_dir, &dictation.id);
    }
    written?;
    let result = dictation.result.as_deref().unwrap_or(&dictation.raw_text).trim();
    if result.is_empty() {
        return Ok(Outcome::NoSpeech);
    }
    *done = result.to_string();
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
        let Kept { mut dictation, samples, .. } = keep_file(app.clone(), path, mode.name.clone()).await?;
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
    // A failure leaves the old text as it was. A voice model that was replaced by another one is none.
    written?;
    if let (Some(error), None, Some(_)) = (&dictation.error, &dictation.result, &dictation.language_model) {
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
    let words: Vec<String> = vocabulary.spellings().into_iter().map(str::to_string).collect();
    let parts = parts(samples, times, mode).await;
    let count = parts.len();
    let (mut texts, mut segments, mut note, mut start) = (Vec::new(), Vec::new(), None, 0.0);
    dictation.voice_model = None;
    let mut voice = mode.clone();
    for (index, part) in parts.into_iter().enumerate() {
        let length = part.samples.len() as f64 / capture::SAMPLE_RATE as f64;
        let written = speech::write_down(app, part.samples, &voice, &words).await.inspect_err(|e| dictation.error = Some(e.clone()))?;
        segments.extend(written.segments.into_iter().map(|segment| Segment {
            start: segment.start + start,
            end: segment.end + start,
            text: vocabulary.replace(&segment.text),
            speaker: part.speaker.clone(),
        }));
        start += length;
        texts.push(written.text);
        if written.note.is_some() {
            // The company would be waited for again with every part
            voice.voice_model = None;
            note = written.note;
        }
        dictation.voice_model = Some(written.model).filter(|model| !model.is_empty()).or(dictation.voice_model.take());
        if index + 1 < count && part.speaker.is_none() {
            texts.push(pictures::mark(index + 1));
        }
    }
    texts.retain(|text| !text.is_empty());
    let has_speakers = segments.iter().any(|segment| segment.speaker.is_some());
    dictation.raw_text = if has_speakers { segments::transcript(&segments) } else { vocabulary.replace(&texts.join(" ")) };
    dictation.segments = Some(&segments).filter(|segments| !segments.is_empty()).and_then(|segments| serde_json::to_string(segments).ok());
    dictation.voice_ms = begun.elapsed().as_millis() as i64;
    dictation.mode_name = mode.name.clone();
    (dictation.result, dictation.error, dictation.language_ms) = (None, note, None);
    (dictation.language_model, dictation.prompt) = (None, None);
    if prompt::needs_model(mode) && !pictures::without_marks(&dictation.raw_text).is_empty() {
        let begun = Instant::now();
        if is_live && mode.context.application {
            context.application = Some(describe(&macos::target_with(1500).await));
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
        dictation.language_model = Some(mode.language_model.clone());
        dictation.prompt = Some(format!("{instructions}\n\n{message}"));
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

/// A part of the sound that is written down on its own
struct SoundPart {
    samples: Vec<f32>,
    speaker: Option<String>,
}

/// Cut where something was drawn, or where another person speaks.
async fn parts(samples: Vec<f32>, times: &[f64], mode: &Mode) -> Vec<SoundPart> {
    let whole = |samples| SoundPart { samples, speaker: None };
    if !times.is_empty() {
        return pictures::cut(&samples, capture::SAMPLE_RATE as usize, times).into_iter().map(whole).collect();
    }
    if !mode.speakers {
        return vec![whole(samples)];
    }
    let samples = Arc::new(samples);
    let turns = match crate::diarization::find_speakers(samples.clone(), None, CancellationToken::new(), |_| {}).await {
        Ok(turns) => turns,
        Err(e) => {
            // The text is more important than who has said it
            log::error!("The speakers of a dictation were not found: {}", e);
            Vec::new()
        }
    };
    let length = samples.len() as f64 / capture::SAMPLE_RATE as f64;
    let turns = segments::stretches(&turns, length);
    if turns.iter().all(|turn| turn.key == turns[0].key) {
        return vec![whole(Arc::unwrap_or_clone(samples))];
    }
    let index = |seconds: f64| ((seconds * capture::SAMPLE_RATE as f64) as usize).min(samples.len());
    let mut known: Vec<&str> = Vec::new();
    let mut parts = Vec::new();
    for turn in &turns {
        let number = known.iter().position(|key| *key == turn.key).unwrap_or_else(|| {
            known.push(&turn.key);
            known.len() - 1
        });
        parts.push(SoundPart { samples: samples[index(turn.start_s)..index(turn.end_s)].to_vec(), speaker: Some((number + 1).to_string()) });
    }
    parts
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
    // What a model writes can depend on a text on the screen, and the sound of the Mac has the words of others. So
    // nobody but the user runs it as a command, or sends it to an agent.
    let has_others_words = mode.system_sound || prompt::needs_model(mode) && mode.context.any();
    let is_risky = (prompt::needs_model(mode) || mode.system_sound)
        && (is_terminal || is_for_code(&target) && (has_others_words || !is_chat(&target)) || has_others_words && has_agents(&target));
    // An editor that tells what the cursor is in would also tell that it is a terminal
    let is_flat = is_terminal || is_risky && (settings.types_text || target.field != Field::Text);
    let way = |keeps_clipboard| macos::Way {
        keeps_clipboard,
        is_transient,
        presses_return: !is_risky && (sends || settings.shift_sends && macos::is_shift_down()),
    };
    // A terminal can read files, for example for Claude Code. A line break or a tab would do something there.
    let text = match is_flat {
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
            Part::Text(text) => {
                let text = if is_flat { text::one_line(&text) } else { text };
                Pasted::Text(if std::mem::take(&mut is_first) { fit(&text) } else { text })
            }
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

/// Everything about the place and the user that can be needed to write there
fn describe(target: &Target) -> String {
    let field = target.text_before.as_deref().filter(|text| !text.trim().is_empty() && target.field == Field::Text);
    let facts = [
        ("Program", target.app_name.clone()),
        ("Page", target.url.as_deref().and_then(place)),
        ("Window", target.window_title.clone().filter(|title| !title.trim().is_empty())),
        ("Name of the user", macos::user_name()),
        ("Time", Some(chrono::Local::now().format("%A, %-d %B %Y, %H:%M").to_string())),
        ("Text before the cursor", field.map(|text| format!("\n{text}"))),
    ];
    facts.into_iter().filter_map(|(name, value)| Some(format!("{name}: {}", value?))).collect::<Vec<_>>().join("\n")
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

/// A message there can be an order to an agent, also on a page in a browser.
fn has_agents(target: &Target) -> bool {
    let of_site = target.url.as_deref().and_then(modes::host).and_then(|host| categories::of_site(&host));
    let of_app = target.app_id.as_deref().and_then(categories::of_app);
    // A page that does not tell its address can be one of them
    if of_app == Some(Category::Browser) && target.url.is_none() {
        return true;
    }
    [of_site, of_app].into_iter().flatten().any(|category| matches!(category, Category::Assistants | Category::Code | Category::Terminal))
}

/// They call themselves tools for developers. What is written there is a message, but it can be one to an agent.
fn is_chat(target: &Target) -> bool {
    matches!(target.app_id.as_deref(), Some("com.anthropic.claudefordesktop" | "com.openai.chat"))
}

/// Where Return runs what was written
fn is_terminal(target: &Target) -> bool {
    target.is_terminal || target.app_id.as_ref().is_some_and(|id| super::TERMINALS.iter().any(|terminal| id.to_lowercase().starts_with(terminal)))
}

/// Returns false if the user has deleted it meanwhile.
async fn save(app: &AppHandle, dictation: &Dictation) -> bool {
    let Some(state) = app.try_state::<AppState>() else { return true };
    match history::update(state.db_manager.pool(), dictation).await {
        Ok(is_there) => {
            changed(app);
            is_there
        }
        Err(e) => {
            log::error!("A dictation is not in the history: {}", e);
            true
        }
    }
}

/// The page loads the history again.
fn changed(app: &AppHandle) {
    use tauri::Emitter;
    let _ = app.emit("dictations-changed", ());
}

fn save_wav(path: &Path, samples: &[f32]) -> anyhow::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(path, super::wav(samples))?;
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
        let page = |url: &str| Target { url: Some(url.into()), ..target(Some("com.google.Chrome")) };
        assert!(has_agents(&page("https://claude.ai/new")) && has_agents(&page("https://www.chatgpt.com/")) && has_agents(&target(Some("com.anthropic.claudefordesktop"))));
        assert!(has_agents(&target(Some("com.google.Chrome"))));
        assert!(!has_agents(&page("https://app.slack.com/client")) && !has_agents(&target(Some("ru.keepcoder.Telegram"))));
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
