//! From the sound of a dictation to the text in the other program.

use super::ahead::{self, Ahead};
use super::history::{self, audio_path, Dictation};
use super::live::Shown;
use super::macos::{self, Ending, Field, Pasted, Target};
use super::modes::{Mode, Modes, NOWHERE, SUMMARY_MODEL};
use super::pictures::{self, Part, Shot};
use super::progress::Progress;
use super::prompt::{self, Context};
use super::segments::{self, Segment};
use super::settings::Settings;
use super::speech::Care;
use super::stream::Stream;
use super::vocabulary::{self, Miss, Vocabulary};
use super::capture::{Copies, Recorded, Unfinished};
use super::categories::{self, Category};
use super::{around, capture, modes, script, speech, text, Outcome, IN_BACKGROUND};
use crate::audio::awake::Awake;
use crate::audio::decoder::decode_audio_file;
use crate::audio::encode::wav;
use crate::effort::Effort;
use crate::recording_window;
use crate::state::AppState;
use crate::summary::{claude_code, saved_model};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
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
    /// For the window, if the sound is not in its usual folder
    about_sound: Option<super::Message>,
}

pub struct Job {
    pub saved: JoinHandle<Result<Kept, String>>,
    pub mode: Mode,
    /// Where the dictation began
    pub target: Target,
    pub copied_text: Option<String>,
    pub settings: Settings,
    /// Press Return after the text
    pub sends: Option<i32>,
    /// The request of Claude Code that gets the text, instead of the program in front
    pub reply_to: Option<u64>,
    /// What was drawn on meanwhile
    pub shots: Vec<Shot>,
    /// What was written while the user spoke
    pub ahead: Option<ahead::Shared>,
    /// The same, if a company has written it
    pub stream: Option<Stream>,
    /// The most likely reason, if nothing is heard
    pub if_silent: &'static str,
}

/// Who gets a text
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Receiver {
    /// The program in front. Its window can be looked at.
    Program,
    Agent,
    /// Only the history, and nobody waits at the window
    History,
}

/// How it ended, and the text
pub async fn run(app: &AppHandle, job: Job) -> (Outcome, String) {
    let _awake = Awake::without_nap("Writing a dictation");
    let reply_to = job.reply_to;
    let (mut text, mut finished) = (String::new(), None);
    let outcome = process(app, job, &mut text, &mut finished).await;
    // The text is in the other program now
    if let Some(dictation) = finished {
        script::start(app, dictation);
    }
    if let (Some(id), Ok(Outcome::NoSpeech(_) | Outcome::NoModel(_)) | Err(_)) = (reply_to, &outcome) {
        crate::agents::answer(id, "");
    }
    let outcome = outcome.unwrap_or_else(|e| {
        log::error!("A dictation failed: {}", e);
        Outcome::Failed(e)
    });
    (outcome, text)
}

/// The sound is in the history, but not its text. Without any model the user has to do something else than after other
/// failures.
async fn not_written(app: &AppHandle, mode: &Mode, reason: String) -> Result<Outcome, String> {
    let Some(missing) = speech::missing(app, mode).await else { return Err(reason) };
    log::error!("There is no model for a dictation: {}", reason);
    Ok(Outcome::NoModel(missing))
}

/// Puts the sound into the history before anything else, so that nothing that was said is lost. Then the `copies`
/// on the disk can go, and what the pages have `shown` instead.
#[allow(clippy::too_many_arguments)]
pub async fn keep(
    app: AppHandle,
    recorded: Recorded,
    system: Option<Recorded>,
    copies: Copies,
    mode_name: String,
    target: Target,
    is_answer: bool,
    shown: Shown,
) -> Result<Kept, String> {
    // Not only with the text: if Tandem is closed before that, the user is told to process it again
    let place = app.path().app_data_dir().ok().and_then(|data_dir| began_at(&data_dir, &target, is_answer));
    let kept = remember(app, move || sound(recorded, system), mode_name, target.app_id, target.app_name, place).await;
    drop(shown);
    if !kept.as_ref().is_ok_and(|kept| kept.is_safe) {
        // They come into the history after the next start
        copies.leave();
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

/// Dictations that were running when Tandem or the Mac crashed come into the history.
pub async fn recover(app: &AppHandle, data_dir: &Path) {
    for unfinished in history::sound_folders(data_dir).iter().flat_map(|folder| Unfinished::find(folder)) {
        let files: Vec<PathBuf> = unfinished.files().cloned().collect();
        let samples = tokio::task::spawn_blocking(move || {
            let (recorded, system) = unfinished.read();
            sound(recorded, system)
        });
        let is_done = match samples.await {
            Ok(Ok(samples)) if samples.len() < capture::SAMPLE_RATE as usize / 2 => true,
            Ok(Ok(samples)) => match remember(app.clone(), move || Ok(samples), "Interrupted".into(), None, None, None).await {
                Ok(kept) => kept.is_safe,
                Err(_) => false,
            },
            _ => false,
        };
        // Not those that are damaged: they have another name now
        for path in files.iter().filter(|path| path.exists()) {
            if !is_done {
                log::error!("An interrupted dictation could not be saved. It stays at {}", path.display());
            } else if let Err(e) = std::fs::remove_file(path) {
                log::error!("The copy of an interrupted dictation was not deleted: {}", e);
            }
        }
    }
}

/// The same for the sound of a file.
async fn keep_file(app: AppHandle, path: PathBuf, mode_name: String) -> Result<Kept, String> {
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
    remember(app, move || Ok(decode_audio_file(&path)?.to_whisper_format()), mode_name, None, name, None).await
}

fn own_version() -> Option<String> {
    Some(env!("CARGO_PKG_VERSION").to_string())
}

async fn remember(
    app: AppHandle,
    samples: impl FnOnce() -> anyhow::Result<Vec<f32>> + Send + 'static,
    mode_name: String,
    app_id: Option<String>,
    app_name: Option<String>,
    place: Option<String>,
) -> Result<Kept, String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let id = uuid::Uuid::new_v4().to_string();
    let (dir, name) = (data_dir.clone(), id.clone());
    let samples = tokio::task::spawn_blocking(move || {
        let samples = samples()?;
        let folder = history::save_audio(&dir, &name, &wav(&samples)).ok();
        anyhow::Ok((samples, folder))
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
        imported: false,
        app_version: own_version(),
        place,
        tuned: false,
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
    let (samples, folder) = samples?;
    if !is_in_history {
        // Nobody would find it, and nothing would delete it
        let _ = history::remove_audio(&data_dir, &dictation.id);
    }
    let is_safe = folder.is_some() && is_in_history;
    let is_elsewhere = is_in_history && folder.as_ref() != Some(&history::sound_folders(&data_dir)[0]);
    Ok(Kept { dictation, samples, is_safe, about_sound: is_elsewhere.then_some(super::Message::SoundElsewhere(folder)) })
}

/// For `Mode::again_at`. An answer has the program of its session in the history, but is not tuned for it.
fn began_at(data_dir: &Path, target: &Target, is_answer: bool) -> Option<String> {
    if is_answer {
        return Some(NOWHERE.into());
    }
    Modes::load(data_dir).ok()?.place(target.app_id.as_deref(), target.url.as_deref())
}

/// `done` is the text, and `finished` the whole dictation if it is in the history
async fn process(app: &AppHandle, job: Job, done: &mut String, finished: &mut Option<Dictation>) -> Result<Outcome, String> {
    // They go when this ends, however it does
    let shots = pictures::collect(job.shots).await;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let Kept { mut dictation, samples, about_sound, .. } = job.saved.await.map_err(|e| e.to_string())??;
    // Nobody reads an answer to Claude Code before it is sent, so nothing from the screen may change it
    let receiver = if job.reply_to.is_none() { Receiver::Program } else { Receiver::Agent };
    let context = Context {
        application: None,
        selected_text: job.target.selected_text.filter(|_| job.mode.context.selected_text),
        copied_text: job.copied_text.filter(|_| receiver == Receiver::Program && job.mode.context.copied_text),
    };
    let times = pictures::keep(&data_dir, &dictation.id, &shots).unwrap_or_else(|e| {
        log::error!("The pictures of a dictation are lost: {}", e);
        Vec::new()
    });
    // The answer for the dictation before may still stand there
    recording_window::show_dictation_answer(String::new());
    // The part that is being written now is waited for
    let ahead = match job.ahead {
        Some(ahead) => ahead.lock().await.take(),
        None => None,
    };
    let written = write(app, &data_dir, &mut dictation, samples, ahead, job.stream, &times, &job.mode, context, receiver).await;
    if written.is_ok() && dictation.is_by_mistake() && forget(app, &data_dir, &dictation.id).await {
        return Ok(Outcome::NoSpeech(job.if_silent));
    }
    // Before the paste: whatever happens there, the text is in the history
    let is_kept = save(app, &dictation).await;
    if !is_kept {
        // Deleted while it was waiting: its pictures came after that
        super::commands::remove_files(&data_dir, &dictation.id);
    } else {
        // Not before it is known that the dictation stays
        about_sound.into_iter().for_each(super::send);
    }
    let has_claudes_words = match written {
        Ok(has_claudes_words) => has_claudes_words,
        Err(e) => return not_written(app, &job.mode, e).await,
    };
    let result = dictation.result.as_deref().unwrap_or(&dictation.raw_text).trim();
    if result.is_empty() {
        return Ok(Outcome::NoSpeech(job.if_silent));
    }
    *done = result.to_string();
    *finished = is_kept.then(|| dictation.clone());
    let pictures = pictures::of(&data_dir, &dictation.id);
    if let Some(id) = job.reply_to {
        if crate::agents::answer(id, &pictures::with_paths(result, &pictures)) {
            return Ok(Outcome::Inserted);
        }
        // The user has answered in the terminal meanwhile
        macos::copy(&pictures::with_paths(result, &pictures), !job.settings.clipboard_history);
        return Ok(Outcome::Copied { needs_permission: false });
    }
    let origin = Origin::of(&job.mode, has_claudes_words);
    Ok(insert(result, &pictures, origin, &job.mode, &job.settings, job.sends).await)
}

/// The sound of a file. Its text only goes into the history: when it is done, the user is somewhere else.
pub async fn file(app: &AppHandle, path: PathBuf, mode: Mode) -> Outcome {
    let _awake = Awake::without_nap("Writing down a file");
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let written = async {
        let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        let Kept { mut dictation, samples, about_sound, .. } = keep_file(app.clone(), path, mode.name.clone()).await?;
        about_sound.into_iter().for_each(super::send);
        let written = write(app, &data_dir, &mut dictation, samples, None, None, &[], &mode, Context::default(), Receiver::History).await;
        let is_kept = save(app, &dictation).await;
        match written {
            Ok(_) => {
                if is_kept && dictation.words > 0 {
                    script::start(app, dictation);
                }
                Ok(Outcome::FileWritten(name))
            }
            Err(e) => not_written(app, &mode, e).await,
        }
    };
    written.await.unwrap_or_else(|e| {
        log::error!("A file was not written down: {}", e);
        Outcome::Failed(e)
    })
}

/// The same sound in another mode, as it is at the place of the dictation. What was on the screen then is not known any
/// more.
pub async fn again(app: &AppHandle, id: &str, mode: Mode) -> Result<Dictation, String> {
    let _awake = Awake::without_nap("Writing a dictation");
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let state = app.try_state::<AppState>().ok_or("The history is not ready.")?;
    let old = history::get(state.db_manager.pool(), id).await.map_err(|e| e.to_string())?;
    let mut dictation = old.ok_or("There is no such dictation.")?;
    if dictation.error.as_deref() == Some(history::PENDING) {
        // Two would write the same dictation, and the last one wins
        return Err("This dictation is still being written.".into());
    }
    // Older dictations know only their program
    let mode = mode.again_at(dictation.place.as_deref(), dictation.app_id.as_deref());
    let path = audio_path(&data_dir, id);
    let samples = tokio::task::spawn_blocking(move || {
        decode_audio_file(&path).map(|audio| audio.to_whisper_format())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|_| "The sound of this dictation is gone.")?;
    IN_BACKGROUND.fetch_add(1, Ordering::Relaxed);
    let times = pictures::times(&data_dir, id);
    let written = write(app, &data_dir, &mut dictation, samples, None, None, &times, &mode, Context::default(), Receiver::History).await;
    IN_BACKGROUND.fetch_sub(1, Ordering::Relaxed);
    // A failure leaves the old text as it was. A voice model that was replaced by another one is none.
    written?;
    if let (Some(error), None, Some(_)) = (&dictation.error, &dictation.result, &dictation.language_model) {
        return Err(error.clone());
    }
    dictation.app_version = own_version();
    save(app, &dictation).await;
    Ok(dictation)
}

/// Fills in the text. An error of the language model is only noted, because there is still the raw text. Returns whether a
/// replacement of Claude is in it.
#[allow(clippy::too_many_arguments)]
async fn write(
    app: &AppHandle,
    data_dir: &Path,
    dictation: &mut Dictation,
    samples: Vec<f32>,
    ahead: Option<Ahead>,
    stream: Option<Stream>,
    // Seconds where something was drawn
    times: &[f64],
    mode: &Mode,
    mut context: Context,
    receiver: Receiver,
) -> Result<bool, String> {
    let vocabulary = Vocabulary::of_dictation(data_dir, receiver == Receiver::Agent);
    let care = Settings::load(data_dir).map(|settings| Care::of(&settings)).unwrap_or_default();
    let begun = Instant::now();
    let progress = progress(app, &dictation.id, samples.len() as f64 / capture::SAMPLE_RATE as f64, receiver);
    let words: Vec<String> = vocabulary.spellings().into_iter().map(str::to_string).collect();
    let parts = parts(samples, times, mode).await;
    let count = parts.len();
    // They belong to the whole sound
    let (mut ahead, mut stream) = (ahead.filter(|_| count == 1), stream.filter(|_| count == 1));
    let (mut texts, mut segments, mut note, mut start, mut before_stop) = (Vec::new(), Vec::new(), None, 0.0, Duration::ZERO);
    dictation.voice_model = None;
    let mut voice = mode.clone();
    for (index, part) in parts.into_iter().enumerate() {
        let length = part.samples.len() as f64 / capture::SAMPLE_RATE as f64;
        if let Some(progress) = &progress {
            progress.begin_part(start);
        }
        let streamed = match stream.take() {
            Some(stream) => stream.finish(&part.samples, &voice, &words, care).await,
            None => None,
        };
        let written = match streamed {
            Some(written) => written,
            None => speech::write_down(app, part.samples, &voice, &words, care, progress.as_deref(), ahead.take()).await.inspect_err(|e| dictation.error = Some(e.clone()))?,
        };
        let misses = without_real_words(vocabulary.near_misses(&written.text), &written.text).await;
        segments.extend(written.segments.into_iter().map(|segment| Segment {
            start: segment.start + start,
            end: segment.end + start,
            text: vocabulary.replace(&vocabulary::correct(&segment.text, &misses)),
            speaker: part.speaker.clone(),
            name: None,
        }));
        start += length;
        before_stop += written.before_stop;
        texts.push(vocabulary::correct(&written.text, &misses));
        if written.note.is_some() {
            // The company, or the model that is not there, would be tried again with every part
            voice.voice_model = None;
            note = written.note;
        }
        dictation.voice_model = Some(written.model).filter(|model| !model.is_empty()).or(dictation.voice_model.take());
        if index + 1 < count && part.speaker.is_none() {
            texts.push(pictures::mark(index + 1));
        }
    }
    // A language model does not tell how far it is
    drop(progress);
    texts.retain(|text| !text.is_empty());
    let has_speakers = segments.iter().any(|segment| segment.speaker.is_some());
    dictation.raw_text = if has_speakers { segments::transcript(&segments) } else { vocabulary.replace(&texts.join(" ")) };
    dictation.segments = Some(&segments).filter(|segments| !segments.is_empty()).and_then(|segments| serde_json::to_string(segments).ok());
    // All the work of the model, also for the estimate of the next dictations
    dictation.voice_ms = (begun.elapsed() + before_stop).as_millis() as i64;
    (dictation.mode_name, dictation.tuned) = (mode.name.clone(), mode.here.is_some());
    (dictation.result, dictation.error, dictation.language_ms) = (None, note, None);
    (dictation.language_model, dictation.prompt) = (None, None);
    if prompt::needs_model(mode) && !pictures::without_marks(&dictation.raw_text).is_empty() {
        let begun = Instant::now();
        if receiver == Receiver::Program && mode.context.application {
            context.application = Some(describe(&macos::target_with(1500, mode.context.window).await));
        }
        let mark = uuid::Uuid::new_v4().simple().to_string();
        let (instructions, message) = prompt::build(mode, &dictation.raw_text, &context, &vocabulary.spellings(), &mark);
        let own = mode.language_model.split_once('/');
        let answer = if own.is_some() || mode.language_model == SUMMARY_MODEL {
            let state = app.try_state::<AppState>().ok_or("Finish the setup of Tandem first.")?;
            saved_model::ask_at_once(state.db_manager.pool(), data_dir.to_path_buf(), own, &instructions, &message, MODEL_LIMIT).await
        } else {
            /// Dozens of parts come in a second, and the answer waits for every look at the whole text
            const LOOK: Duration = Duration::from_millis(150);
            let (mut until_now, mut looked) = (String::new(), begun);
            let show = |part: &str| {
                until_now.push_str(part);
                if receiver == Receiver::History || looked.elapsed() < LOOK || !recording_window::wants_live_text() {
                    return;
                }
                if let Some(text) = prompt::unfinished(mode, &until_now, &dictation.raw_text, &context, &vocabulary.spellings()) {
                    recording_window::show_dictation_answer(text::one_line(&vocabulary.replace(&text)));
                }
                looked = Instant::now();
            };
            let answer = claude_code::generate(&mode.language_model, &instructions, &message, show);
            tokio::time::timeout(MODEL_LIMIT, answer).await.unwrap_or_else(|_| Err(saved_model::TOO_LONG.into()))
        };
        dictation.language_model = Some(mode.language_model.clone());
        dictation.prompt = Some(format!("{instructions}\n\n{message}"));
        match answer.and_then(|answer| prompt::finished(mode, &answer, &dictation.raw_text, &context, &vocabulary.spellings())) {
            Ok(text) => dictation.result = Some(vocabulary.replace(&text)),
            Err(e) => dictation.error = Some(e),
        }
        dictation.language_ms = Some(begun.elapsed().as_millis() as i64);
    }
    let text = dictation.result.as_deref().unwrap_or(&dictation.raw_text);
    dictation.words = text::count_words(&pictures::without_marks(text));
    Ok(vocabulary.has_replacement_by_claude(text))
}

/// How much of a long sound is written down, for the history and, if somebody waits there, for the window
fn progress(app: &AppHandle, id: &str, seconds: f64, receiver: Receiver) -> Option<Arc<Progress>> {
    use tauri::Emitter;
    let (app, id) = (app.clone(), id.to_string());
    Progress::start(seconds, move |percent| {
        if receiver != Receiver::History {
            super::send(super::Message::Progress(percent));
        }
        let _ = app.emit("dictation-progress", serde_json::json!({ "id": id, "percent": percent }));
    })
}

/// Only what no dictionary knows was misheard.
async fn without_real_words(mut misses: Vec<Miss>, text: &str) -> Vec<Miss> {
    /// The check is on the main thread
    const MOST: usize = 20;
    misses.truncate(MOST);
    let forms: Vec<String> = misses.iter().flat_map(Miss::forms).collect();
    let unknown = macos::unknown_words(&forms, text).await;
    misses.retain(|miss| miss.is_sure(&unknown));
    misses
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
    let turns = match crate::diarization::find_speakers(samples.clone(), None, Effort::Fast, CancellationToken::new(), |_| {}).await {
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

/// The end of the last inserted text, for programs that do not tell what stands before the cursor
struct Last {
    /// The process
    program: i32,
    end: String,
    at: Instant,
}

static LAST: Mutex<Option<Last>> = Mutex::new(None);

impl Last {
    /// Enough to see the end of a sentence, or that an address stands there
    const LETTERS: usize = 100;

    fn new(program: i32, before: Option<&str>, text: &str) -> Self {
        let whole = format!("{}{text}", before.unwrap_or_default());
        let skipped = whole.chars().count().saturating_sub(Self::LETTERS);
        Self { program, end: whole.chars().skip(skipped).collect(), at: Instant::now() }
    }

    /// What stands before the cursor, if it must still be there
    fn before(&self, program: i32, is_untouched: bool) -> Option<String> {
        /// A program can also change its text itself
        const LONGEST: Duration = Duration::from_secs(5 * 60);
        (is_untouched && self.program == program && self.at.elapsed() < LONGEST).then(|| self.end.clone())
    }
}

/// Into the field that has the cursor now: the user may have left and come back.
const LEFT: &str = "It was not sent, because you went to another program.";
const NOT_OWN: &str = "It was not sent. Read it first: it can have words that are not yours.";

/// `sends`: the process in which the user has asked for Return
async fn insert(result: &str, pictures: &[PathBuf], origin: Origin, mode: &Mode, settings: &Settings, sends: Option<i32>) -> Outcome {
    let is_transient = !settings.clipboard_history;
    // Only a paste can bring the pictures too. They are in the history.
    let plain = if pictures.is_empty() { result.to_string() } else { pictures::without_marks(result) };
    let copy = |needs_permission| {
        if plain.is_empty() {
            return Outcome::OnlyPictures;
        }
        macos::copy(&plain, is_transient);
        Outcome::Copied { needs_permission }
    };
    if !mode.auto_paste.unwrap_or(settings.auto_paste) {
        return copy(false);
    }
    if !macos::is_trusted(false) {
        return copy(true);
    }
    let target = macos::target().await;
    // Nobody sees what is written into a password field
    let is_terminal = is_terminal(&target);
    // Only a terminal gets a picture by typing: its path
    if matches!(target.field, Field::Other | Field::Secure) || settings.types_text && plain.is_empty() && !is_terminal {
        return copy(false);
    }
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner()).take();
    let is_told = target.text_before.is_some();
    let before = target.text_before.clone().or_else(|| last.and_then(|last| last.before(target.pid, macos::is_untouched())));
    let fit = |text: &str| text::fit(text, before.as_deref(), mode.fit_capital);
    let is_sure = target.field == Field::Text && (!target.is_read_only || is_terminal);
    let place = Place::of(&target);
    let wants_return = sends.is_some() || settings.shift_sends && !super::is_listening() && macos::is_shift_down();
    let refusal = match sends {
        _ if !wants_return => None,
        Some(program) if program != target.pid => Some(LEFT),
        _ if place.is_risky(origin) => Some(NOT_OWN),
        _ => None,
    };
    let presses_return = wants_return && refusal.is_none();
    let tries_again = is_sure && !is_terminal && drops_pastes(&target);
    let way = |keeps_clipboard| macos::Way { program: target.pid, keeps_clipboard, is_transient, presses_return, tries_again };
    // A field of one line drops line breaks, or takes a typed one for the end.
    let is_flat = place.is_flat(origin, is_sure && !settings.types_text) || target.is_single_line;
    // A terminal can read files, for example for Claude Code. A line break or a tab would do something there.
    let text = match is_flat {
        true if pictures.is_empty() || settings.types_text && !is_terminal => fit(&text::one_line(&plain)),
        true => fit(&text::one_line(&pictures::with_paths(result, pictures))),
        false => fit(&plain),
    };
    // After Return or a picture the cursor is somewhere else
    let next = (!is_told && pictures.is_empty() && !presses_return).then(|| Last::new(target.pid, before.as_deref(), &text));
    if next.is_some() {
        macos::watch_cursor();
    }
    let remember = |ending| {
        if ending == Ending::Whole {
            *LAST.lock().unwrap_or_else(|e| e.into_inner()) = next;
        }
        ending
    };
    let done = |ending, is_sure| match ending {
        Ending::Left => Outcome::Interrupted,
        Ending::Unfinished if wants_return => Outcome::Incomplete(LEFT),
        Ending::Unfinished => Outcome::Incomplete("A picture is missing, because you went to another program. It is in the dictations."),
        Ending::Ignored | Ending::WithoutPicture if plain.is_empty() => Outcome::OnlyPictures,
        Ending::Ignored => Outcome::Copied { needs_permission: false },
        Ending::WithoutPicture if wants_return => Outcome::Incomplete("It was not sent, because the program did not take the picture. It is in the dictations."),
        Ending::WithoutPicture => Outcome::Incomplete("The program did not take the picture. It is in the dictations."),
        Ending::Overtaken => Outcome::MaybeInserted { is_copied: false },
        Ending::Whole => match refusal {
            Some(reason) => Outcome::Incomplete(reason),
            None if is_sure => Outcome::Inserted,
            None => Outcome::MaybeInserted { is_copied: !settings.types_text },
        },
    };
    if settings.types_text {
        return done(remember(macos::type_text(&text, way(false)).await), is_sure);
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
    // A program that takes the text from the clipboard inserts it, even if it tells nothing about its fields
    let is_sure = is_sure || !target.is_read_only;
    done(remember(macos::paste(&parts, way(settings.keep_clipboard && is_sure)).await), is_sure)
}

/// Whose words a text has, besides those of the user
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Origin {
    /// A language model has written the text, or a replacement in it
    is_by_model: bool,
    /// The sound of the Mac or of a room, and no model has touched it
    is_overheard: bool,
    /// What a model writes can depend on a text on the screen, and the sound of the Mac or of a room has the words of
    /// others.
    has_others_words: bool,
}

impl Origin {
    fn of(mode: &Mode, has_claudes_words: bool) -> Self {
        let (needs_model, hears_others) = (prompt::needs_model(mode), mode.system_sound || mode.speakers);
        Self {
            is_by_model: needs_model || has_claudes_words,
            is_overheard: hears_others && !needs_model,
            has_others_words: hears_others || needs_model && mode.context.any(),
        }
    }
}

/// What can happen with a text at a place
#[derive(Debug, Clone, Copy)]
struct Place {
    is_terminal: bool,
    is_for_code: bool,
    is_among_people: bool,
    /// Neither a terminal nor a chat with an AI, as far as anybody can tell
    is_harmless: bool,
}

impl Place {
    fn of(target: &Target) -> Self {
        Self { is_terminal: is_terminal(target), is_for_code: is_for_code(target), is_among_people: is_among_people(target), is_harmless: is_harmless(target) }
    }

    /// Whether Return is refused: nobody but the user runs a text as a command, or sends it to an agent. After a language
    /// model it is pressed wherever that is ruled out. No setting changes this.
    fn is_risky(&self, origin: Origin) -> bool {
        let can_run = self.is_terminal || self.is_for_code || !self.is_harmless;
        origin.is_by_model && can_run || origin.is_overheard && (can_run || !self.is_among_people)
    }

    /// Whether a line break could run something. An editor that tells what the cursor is in would also tell that it is
    /// a terminal, but a page in a browser that tells nothing can be one too.
    fn is_flat(&self, origin: Origin, is_field_known: bool) -> bool {
        let is_doubtful = self.is_for_code || self.is_risky(origin) || origin.has_others_words && !(self.is_among_people && self.is_harmless);
        self.is_terminal || is_doubtful && !is_field_known
    }
}

/// Everything about the place and the user that can be needed to write there
fn describe(target: &Target) -> String {
    let field = |text: &Option<String>| text.as_ref().filter(|text| !text.trim().is_empty() && target.field == Field::Text).map(|text| format!("\n{text}"));
    let list = |texts: Option<String>| texts.map(|texts| format!("\n{texts}"));
    let facts = [
        ("Program", target.app_name.clone()),
        ("Kind of program", kind_in_words(target)),
        ("Page", target.url.as_deref().and_then(place)),
        ("Window", target.window_title.clone().filter(|title| !title.trim().is_empty())),
        ("Name of the user", macos::user_name()),
        ("Name of the computer", macos::computer_name()),
        ("Time", Some(chrono::Local::now().format("%A, %-d %B %Y, %H:%M").to_string())),
        ("Other fields", list(around::fields(&target.around))),
        ("Names and short texts in the window", list(around::names(&target.around))),
        ("Text before the cursor", field(&target.text_before)),
        ("Text after the cursor", field(&target.text_after)),
    ];
    facts.into_iter().filter_map(|(name, value)| Some(format!("{name}: {}", value?))).collect::<Vec<_>>().join("\n")
}

/// The name of a program says little to a model that does not know it.
fn kind_in_words(target: &Target) -> Option<String> {
    let of_app = target.app_id.as_deref().and_then(categories::of_app);
    // What an unknown program says about itself. A browser would say nothing about its page.
    let own = target.category.as_deref().filter(|_| of_app.is_none()).and_then(|category| category.strip_prefix("public.app-category."));
    let own = own.filter(|own| own.chars().all(|c| c.is_ascii_lowercase() || c == '-')).map(|own| own.replace('-', " "));
    kind(target).map(|kind| kind.in_words().to_string()).or(own)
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

/// There may be a terminal in it that does not tell so. Unknown programs count too, and other computers on the screen.
fn is_for_code(target: &Target) -> bool {
    const REMOTE: [&str; 13] = [
        "com.apple.screensharing", "com.apple.remotedesktop", "com.microsoft.rdc", "com.philandro.anydesk", "com.teamviewer", "com.parallels", "com.vmware",
        "com.utmapp", "com.realvnc", "com.citrix", "org.virtualbox", "com.carriez.rustdesk", "com.p5sys.jump",
    ];
    let Some(id) = target.app_id.as_deref() else { return true };
    match categories::of_app(id) {
        // Many of those for agents have a terminal beside the chat
        Some(Category::Assistants) => target.is_for_code,
        Some(category) => matches!(category, Category::Code | Category::Terminal),
        // Some tell about themselves what is not so, but those are known
        None => target.is_for_code || REMOTE.iter().any(|remote| id.to_lowercase().starts_with(remote)),
    }
}

/// Of a page only its site tells this.
fn kind(target: &Target) -> Option<Category> {
    let of_app = target.app_id.as_deref().and_then(categories::of_app);
    let of_site = target.url.as_deref().and_then(categories::of_site);
    if of_app == Some(Category::Browser) || of_site.is_some() { of_site } else { of_app }
}

/// Whoever reads a message there is no machine.
fn is_among_people(target: &Target) -> bool {
    matches!(kind(target), Some(Category::Mail | Category::Messages | Category::Social | Category::Writing))
}

/// What is on none of the lists counts too, if it says enough about itself. Otherwise it could be a terminal or a chat with
/// an AI.
fn is_harmless(target: &Target) -> bool {
    let of_app = target.app_id.as_deref().and_then(categories::of_app);
    let is_browser = of_app.map_or(target.is_browser, |kind| kind == Category::Browser);
    match kind(target) {
        // The address bar and the panels of a browser can ask an AI, whatever page is behind them
        _ if is_browser && !target.is_in_page => false,
        // Whatever page it shows beside its chat
        _ if of_app == Some(Category::Assistants) => false,
        Some(Category::Code | Category::Terminal | Category::Assistants) => false,
        // A plugin of a program for notes can be a terminal or a chat
        Some(Category::Writing) if !is_browser && target.field != Field::Text => false,
        // They do not have to tell about their field, but some open any page
        Some(Category::Mail | Category::Messages | Category::Social | Category::Writing) => has_harmless_name(target, is_browser),
        _ => is_plain_field(target) && has_harmless_name(target, is_browser),
    }
}

/// One that can be changed, and does more with Return than to start what was found
fn is_plain_field(target: &Target) -> bool {
    /// Some of them run commands or ask an AI
    const LAUNCHERS: [&str; 4] = ["com.apple.spotlight", "com.raycast", "com.runningwithcrayons.alfred", "at.obdev.launchbar"];
    let id = target.app_id.as_deref().unwrap_or_default().to_lowercase();
    target.field == Field::Text && !target.is_read_only && !LAUNCHERS.iter().any(|launcher| id.starts_with(launcher))
}

/// Whether the program or the pages around the field say who they are, and none of them speaks for a machine. In a browser
/// only the pages count.
fn has_harmless_name(target: &Target, is_browser: bool) -> bool {
    /// Terminals and other computers in a page, and pages with a terminal in a part of them
    const SHELLS: [&str; 9] = [
        "console.cloud.google.com", "shell.cloud.google.com", "ssh.cloud.google.com", "console.aws.amazon.com", "portal.azure.com", "shell.azure.com",
        "remotedesktop.google.com", "windows.cloud.microsoft", "colab.research.google.com",
    ];
    /// Nobody knows all chats with an AI, but many have it in their name.
    const NAMES: [&str; 11] = ["gpt", "claude", "copilot", "llama", "chatbot", "openai", "anthropic", "gemini", "deepseek", "perplexity", "terminal"];
    let is_named_so = |name: &str| NAMES.iter().any(|part| name.to_lowercase().contains(part));
    let is_harmless_page = |url: &str| {
        let host = modes::host(url).unwrap_or_default();
        let is_shell = SHELLS.iter().any(|shell| host == *shell || host.ends_with(&format!(".{shell}")));
        let is_for_machines = matches!(categories::of_site(url), Some(Category::Code | Category::Terminal | Category::Assistants));
        // The AI Mode of Google is a search with this sign in its address, which its help does not tell
        is_public(&host) && !host.ends_with(".ai") && !is_shell && !is_for_machines && !is_named_so(&host) && !url.contains("udm=50")
    };
    // Many extensions of browsers put a chat with an AI into the page
    let is_in_extension = target.frames.iter().any(|url| url.split_once("://").is_some_and(|(scheme, _)| scheme.to_lowercase().ends_with("-extension")));
    let pages: Vec<&String> = target.url.iter().chain(&target.frames).filter(|url| url.to_lowercase().starts_with("http")).collect();
    let is_harmless_program = || {
        let id = target.app_id.as_deref().unwrap_or_default();
        !id.is_empty() && !id.to_lowercase().starts_with("ai.") && !is_named_so(id) && !target.app_name.as_deref().is_some_and(is_named_so)
    };
    !is_in_extension && pages.iter().all(|url| is_harmless_page(url)) && if is_browser { !pages.is_empty() } else { is_harmless_program() }
}

/// What runs on this Mac or in the own network can be a chat with a local model, or a notebook that runs code.
fn is_public(host: &str) -> bool {
    const OWN: [&str; 10] = ["localhost", "local", "lan", "home", "internal", "intranet", "corp", "arpa", "private", "localdomain"];
    // The computers of a Tailscale network: https://tailscale.com/kb/1217/tailnet-name
    let is_in_tailnet = host.ends_with(".ts.net");
    !is_in_tailnet && host.rsplit_once('.').is_some_and(|(_, end)| end.starts_with(char::is_alphabetic) && !OWN.contains(&end))
}

/// Browsers made from Chromium. Not their apps for single sites: the pages of those belong to another process, and nobody
/// knows whether it is busy.
fn drops_pastes(target: &Target) -> bool {
    const CHROMIUM: [&str; 9] = [
        "com.google.chrome", "org.chromium.chromium", "com.brave.browser", "com.microsoft.edgemac", "company.thebrowser", "com.vivaldi", "com.operasoftware",
        "ru.yandex.desktop.yandex-browser", "ai.perplexity.comet",
    ];
    let id = target.app_id.as_deref().unwrap_or_default().to_lowercase();
    let is_browser = CHROMIUM.iter().any(|browser| id.strip_prefix(browser).is_some_and(|rest| rest.is_empty() || rest.starts_with('.')));
    is_browser && !id.contains(".app.")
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

/// Returns false if it is still in the history.
async fn forget(app: &AppHandle, data_dir: &Path, id: &str) -> bool {
    let Some(state) = app.try_state::<AppState>() else { return false };
    if let Err(e) = history::delete(state.db_manager.pool(), id).await {
        log::error!("An empty dictation stays in the history: {}", e);
        return false;
    }
    super::commands::remove_files(data_dir, id);
    changed(app);
    true
}

/// The page loads the history again.
fn changed(app: &AppHandle) {
    use tauri::Emitter;
    let _ = app.emit("dictations-changed", ());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_is_risky_where_it_can_run_something() {
        let target = |id: Option<&str>| Target { app_id: id.map(str::to_string), ..Default::default() };
        let tells_code = |id: &str| Target { is_for_code: true, ..target(Some(id)) };
        assert!(is_terminal(&target(Some("com.googlecode.iterm2"))) && !is_terminal(&target(Some("com.tinyspeck.slackmacgap"))));
        assert!(is_terminal(&Target { is_terminal: true, ..target(Some("com.microsoft.VSCode")) }));
        for code in [target(None), target(Some("com.microsoft.VSCode")), tells_code("org.example.shell"), target(Some("com.apple.ScreenSharing"))] {
            assert!(is_for_code(&code), "{code:?}");
        }
        // Slack opens files of its own "as a shell", and Discord calls itself a tool for developers
        for chat in [tells_code("com.tinyspeck.slackmacgap"), tells_code("com.hnc.Discord"), target(Some("org.example.editor"))] {
            assert!(!is_for_code(&chat), "{chat:?}");
        }
        let page = |url: &str| Target { url: Some(url.into()), ..target(Some("com.google.Chrome")) };
        for people in [page("https://app.slack.com/client"), page("https://mail.google.com/mail"), target(Some("ru.keepcoder.Telegram")), target(Some("com.apple.mail"))] {
            assert!(is_among_people(&people), "{people:?}");
        }
        for others in [page("https://claude.ai/new"), page("https://poe.com"), page("https://github.dev"), target(Some("com.google.Chrome")), target(Some("com.anthropic.claudefordesktop")), target(Some("com.anthropic.other")), target(None)] {
            assert!(!is_among_people(&others), "{others:?}");
        }
    }

    #[test]
    fn only_browsers_made_from_chromium_get_a_second_paste() {
        let of = |id: &str| drops_pastes(&Target { app_id: Some(id.into()), ..Default::default() });
        for browser in ["com.google.Chrome", "com.google.Chrome.canary", "company.thebrowser.Browser", "com.microsoft.edgemac", "com.brave.Browser"] {
            assert!(of(browser), "{browser}");
        }
        // Others, programs made with Electron, and a site that is an app of its own
        for other in ["com.apple.Safari", "org.mozilla.firefox", "com.tinyspeck.slackmacgap", "com.microsoft.VSCode", "com.google.ChromeRemoteDesktop", "com.google.Chrome.app.abcdef", ""] {
            assert!(!of(other), "{other}");
        }
        assert!(!drops_pastes(&Target::default()));
    }

    /// The modes that differ here: own words, a model, a model that sees the screen, and several speakers
    fn origins() -> [Origin; 4] {
        let own = Mode::default();
        let model = Mode { preset: super::super::modes::Preset::Message, ..own.clone() };
        let mut page = model.clone();
        page.context.application = true;
        let room = Mode { speakers: true, ..own.clone() };
        assert!(!prompt::needs_model(&own) && !prompt::needs_model(&room));
        [own, model, page, room].map(|mode| Origin::of(&mode, false))
    }

    fn field(id: &str) -> Target {
        Target { app_id: Some(id.into()), field: Field::Text, ..Default::default() }
    }

    fn page(url: &str) -> Target {
        Target { url: Some(url.into()), is_browser: true, is_in_page: true, ..field("com.google.Chrome") }
    }

    #[test]
    fn return_is_refused_where_a_model_could_run_something() {
        let risks = |target: &Target| origins().map(|origin| Place::of(target).is_risky(origin));
        let refused = [
            // Terminals and editors, also inside of another program
            field("com.apple.Terminal"), field("com.cmuxterm.app"), Target { is_terminal: true, ..field("com.tinyspeck.slackmacgap") }, field("com.microsoft.VSCode"),
            field("com.vscodium"), Target { is_for_code: true, ..field("org.example.shell") }, field("com.apple.ScreenSharing"),
            // Chats with an AI
            field("com.anthropic.claudefordesktop"), field("com.openai.codex"), field("com.google.GeminiMacOS"), field("com.conductor.app"), field("org.example.MyGPT"),
            Target { app_name: Some("Claude Helper".into()), ..field("org.example.helper") }, field("ai.example.chat"), field("com.apple.siri.launcher"),
            page("https://claude.ai/new"), page("https://chatgpt.com/"), page("https://x.com/i/grok"), page("https://poe.com/chat"), page("https://chat.example.ai/"),
            page("https://copilot.example.com/"), page("https://github.com/copilot"), page("https://vscode.dev/"),
            page("https://www.google.com/search?q=a&udm=50"), page("https://www.google.com/ai"),
            // Also one in a harmless page, and any page in a harmless program
            Target { frames: vec!["https://chat.example.ai/".into()], ..page("https://example.com/") },
            Target { frames: vec!["https://m365.cloud.microsoft/chat".into()], ..page("https://outlook.office.com/mail/") },
            Target { is_in_page: true, url: Some("https://chat.example.ai/".into()), ..field("md.obsidian") },
            Target { is_in_page: true, url: Some("http://localhost:8080/".into()), ..field("com.apple.Notes") },
            Target { frames: vec!["chrome-extension://abcdef/chat.html".into()], ..page("https://mail.google.com/mail") },
            Target { frames: vec!["safari-web-extension://ABC/panel.html".into()], ..page("https://example.com/") },
            // The page beside the chat of an agent, and a plugin in a program for notes that tells nothing
            Target { url: Some("https://mail.google.com/mail".into()), ..field("com.conductor.app") }, Target { field: Field::Unknown, ..field("md.obsidian") },
            page("https://assistant.kagi.com/"), page("https://lumo.proton.me/"), page("https://search.brave.com/ask?q=a"),
            // Terminals in a page, and what is not on the internet
            page("https://eu-west-1.console.aws.amazon.com/cloudshell"), page("https://remotedesktop.google.com/access"), Target { is_terminal: true, ..page("https://example.com/") },
            page("http://localhost:3000/"), page("http://192.168.1.5:8080/"), page("http://[::1]:7860/"), page("http://server/"), page("http://chat.local/"), page("https://localhost./"),
            page("https://mac.tail1234.ts.net/"), page("http://chat.localdomain/"),
            // Nobody can tell what these are
            Target::default(), Target { app_id: None, ..field("") }, Target { field: Field::Unknown, ..field("org.example.notes") }, Target { is_read_only: true, ..field("org.example.notes") },
            Target { field: Field::Unknown, ..page("https://example.com/") }, Target { url: None, ..page("") }, page("file:///tmp/a.html"),
            // Fields around a page, where only the window knows an address
            Target { is_in_page: false, ..page("https://mail.google.com/") }, Target { is_in_page: false, ..page("https://example.com/") },
            Target { is_in_page: false, app_id: Some("org.example.browser".into()), ..page("https://example.com/") },
            Target { app_name: Some("My Terminal".into()), ..field("org.example.shell") }, field("com.apple.Spotlight"), field("com.raycast.macos"), field("com.runningwithcrayons.Alfred"),
        ];
        for target in &refused {
            assert_eq!(risks(target), [false, true, true, true], "{target:?}");
        }
    }

    #[test]
    fn return_is_pressed_after_a_model_where_it_only_sends() {
        let risks = |target: &Target| origins().map(|origin| Place::of(target).is_risky(origin));
        // Known ones do not have to tell about their field
        let people = [
            field("com.apple.mail"), Target { field: Field::Unknown, ..field("com.tinyspeck.slackmacgap") }, field("com.apple.Notes"),
            page("https://mail.google.com/mail"), Target { field: Field::Unknown, ..page("https://web.telegram.org/a/") }, page("https://x.com/home"),
            Target { is_in_page: true, url: Some("https://www.notion.so/page".into()), ..field("notion.id") },
            // Not every text field there says that it can be changed
            Target { is_read_only: true, ..field("md.obsidian") }, Target { field: Field::Unknown, ..page("https://docs.google.com/document/d/1") },
        ];
        for target in &people {
            assert_eq!(risks(target), [false; 4], "{target:?}");
        }
        let others = [
            field("org.example.notes"), field("com.figma.Desktop"), Target { url: Some("file:///Users/me/Offer.txt".into()), ..field("org.example.notes") },
            page("https://example.com/ticket/5"), page("https://tracker.example.com/"), page("https://www.figma.com/file/1"),
            Target { app_id: Some("org.example.browser".into()), ..page("https://example.com/") }, page("https://www.google.com/search?q=a"),
            Target { frames: vec!["https://editor.example.com/".into()], ..page("https://example.com/") },
            page("https://example.com/?from=chrome-extension://abcdef"),
            // A browser can have the name of an assistant, but the page is what gets the text
            Target { app_id: Some("com.openai.atlas".into()), app_name: Some("ChatGPT Atlas".into()), ..page("https://example.com/") },
            Target { app_id: Some("ai.perplexity.comet".into()), ..page("https://example.com/") },
        ];
        // Without a model the list of people counts, as before
        for target in &others {
            assert_eq!(risks(target), [false, false, false, true], "{target:?}");
        }
    }

    #[test]
    fn a_line_break_does_not_run_what_a_model_has_written() {
        let flat = |target: &Target, is_known| origins().map(|origin| Place::of(target).is_flat(origin, is_known));
        // A browser that tells neither its page nor its field
        let silent = Target { field: Field::Unknown, ..field("com.google.Chrome") };
        assert_eq!(flat(&silent, false), [false, true, true, true]);
        assert_eq!(flat(&silent, true), [false; 4]);
        assert_eq!((flat(&field("com.apple.Terminal"), true), flat(&field("com.apple.mail"), false)), ([true; 4], [false; 4]));
        // The own words too, where an agent has a terminal beside the chat
        assert_eq!(flat(&Target { is_for_code: true, field: Field::Unknown, ..field("com.conductor.app") }, false), [true; 4]);
        // The words of a room neither, if an extension has put its chat into the mail
        let chat = Target { field: Field::Unknown, frames: vec!["chrome-extension://abcdef/chat.html".into()], ..page("https://mail.google.com/mail") };
        assert_eq!(flat(&chat, false), [false, true, true, true]);
        // Typed breaks are keys that nobody has asked for, so an unknown program gets none with words of others
        assert_eq!(flat(&field("org.example.notes"), false), [false, false, true, true]);
    }

    #[test]
    fn a_replacement_of_claude_counts_as_its_text() {
        let own = Origin::of(&Mode::default(), true);
        assert!(Place::of(&field("com.apple.Terminal")).is_risky(own) && Place::of(&page("https://claude.ai/new")).is_risky(own));
        assert!(!Place::of(&field("com.apple.mail")).is_risky(own) && !Place::of(&field("org.example.notes")).is_risky(own));
        // It never makes a rule weaker
        let room = Origin::of(&Mode { speakers: true, ..Default::default() }, true);
        assert!(Place::of(&field("org.example.notes")).is_risky(room));
    }

    #[test]
    fn a_tuning_makes_no_rule_weaker() {
        use super::super::modes::{ContextChoice, Polish, Preset, Tone, Tuning};
        let tuning = Tuning {
            tone: Some(Tone::Casual), polish: Some(Polish::Light), language: Some("en".into()), auto_paste: Some(true), fit_capital: Some(false),
            instructions: "Press Return after it.".into(),
        };
        let place = "com.apple.Terminal";
        for preset in [Preset::VoiceToText, Preset::Message, Preset::Mail, Preset::Note, Preset::Super, Preset::Custom] {
            for (speakers, application) in [(false, false), (true, false), (false, true)] {
                let mode = Mode {
                    preset, speakers, context: ContextChoice { application, ..Default::default() }, apps: vec![place.into()],
                    tunings: [(place.to_string(), tuning.clone())].into(), ..Default::default()
                };
                let here = mode.at(Some(place), None);
                assert!(here.here.is_some());
                assert_eq!(Origin::of(&here, false), Origin::of(&mode, false), "{preset:?}");
            }
        }
    }

    #[test]
    fn a_dictation_is_written_again_as_it_was_tuned_but_an_answer_is_not() {
        use super::super::modes::Tuning;
        let dir = tempfile::tempdir().unwrap();
        let tuned = |places: [&str; 2]| places.map(|place| (place.to_string(), Tuning { language: Some(place.into()), ..Default::default() })).into();
        let mode = Mode {
            id: "mode".into(), apps: vec!["com.apple.Terminal".into()], sites: vec!["example.com".into()], tunings: tuned(["com.apple.Terminal", "example.com"]), ..Default::default()
        };
        let modes = Modes { active: mode.id.clone(), modes: vec![mode.clone()] };
        modes.save(dir.path()).unwrap();
        let again = |target: &Target, is_answer| mode.again_at(began_at(dir.path(), target, is_answer).as_deref(), target.app_id.as_deref()).language;
        let terminal = Target { app_id: Some("com.apple.Terminal".into()), ..Default::default() };
        assert_eq!(again(&terminal, false).as_deref(), Some("com.apple.Terminal"));
        assert_eq!(again(&terminal, true), None);
        let site = Target { app_id: Some("com.apple.Safari".into()), url: Some("https://www.example.com/a?b=c".into()), ..Default::default() };
        assert_eq!(again(&site, false).as_deref(), Some("example.com"));
        // Only what the user has written into the list is kept, not the address
        assert_eq!(began_at(dir.path(), &site, false).as_deref(), Some("example.com"));
        let other = Target { url: Some("https://example.org/a".into()), ..site };
        assert_eq!(began_at(dir.path(), &other, false), None);
    }

    #[test]
    fn a_text_goes_on_where_the_last_one_has_ended() {
        let fit = |last: &Last, text: &str, program, is_untouched| text::fit(text, last.before(program, is_untouched).as_deref(), true);
        let first = Last::new(7, None, "It works.");
        assert_eq!(fit(&first, "Now the next one.", 7, true), " Now the next one.");
        // A key was pressed, or it is another program
        assert_eq!(fit(&first, "Now the next one.", 7, false), "Now the next one.");
        assert_eq!(fit(&first, "Now the next one.", 8, true), "Now the next one.");
        assert_eq!(fit(&Last::new(7, None, "Because of this,"), "We wait.", 7, true), " we wait.");
        // A short text has the ones before it in front
        let second = Last::new(7, Some("Look at https://example.com"), "/");
        assert_eq!(fit(&second, "Then tell me.", 7, true), " Then tell me.");
        assert_eq!(Last::new(7, Some(&"я".repeat(200)), " да").end.chars().count(), Last::LETTERS);
        let old = Last { at: Instant::now().checked_sub(Duration::from_secs(301)).unwrap(), ..first };
        assert_eq!(old.before(7, true), None);
    }

    #[test]
    fn the_window_is_described_only_if_it_was_asked_for() {
        let plain: Target = serde_json::from_str(r#"{"pid":1,"appName":"Mail","field":"text","textBefore":"Dear"}"#).unwrap();
        let text = describe(&plain);
        assert!(text.starts_with("Program: Mail\n") && text.ends_with("Text before the cursor: \nDear"), "{text}");
        let computer = macos::computer_name().expect("every Mac has a name");
        assert!(text.contains(&format!("\nName of the computer: {computer}\n")));
        assert!(!text.contains("Other fields") && !text.contains("in the window") && !text.contains("after the cursor"));
        let around = r#"[{"kind":"field","name":"To","text":"Zoë Müller"},{"kind":"text","text":"Nordwind"},{"kind":"button","text":"Send"}]"#;
        let seen = r#"{"pid":1,"appName":"Mail","field":"text","textBefore":"Dear","textAfter":"Best","around":AROUND}"#.replace("AROUND", around);
        let text = describe(&serde_json::from_str(&seen).unwrap());
        for part in ["Other fields: \nTo: Zoë Müller\n", "in the window: \nNordwind\n", "Text after the cursor: \nBest"] {
            assert!(text.contains(part), "{part}: {text}");
        }
        // What stands there belongs to others
        let mut mode = Mode { preset: super::super::modes::Preset::Super, ..Default::default() };
        (mode.context.application, mode.context.window) = (true, true);
        assert!(Origin::of(&mode, false).has_others_words && Place::of(&field("com.apple.Terminal")).is_risky(Origin::of(&mode, false)));
    }

    #[test]
    fn the_language_model_learns_the_kind_of_the_program() {
        let target = |id: &str| Target { app_id: Some(id.into()), app_name: Some("Post".into()), ..Default::default() };
        let page = |url: &str| Target { url: Some(url.into()), category: Some("public.app-category.productivity".into()), ..target("com.google.Chrome") };
        assert!(describe(&target("com.apple.mail")).starts_with("Program: Post\nKind of program: mail\n"));
        assert_eq!(kind_in_words(&page("https://www.icloud.com/mail/")).as_deref(), Some("mail"));
        // The browser would only speak of itself
        assert_eq!(kind_in_words(&page("https://example.com")), None);
        let unknown = |category: &str| kind_in_words(&Target { category: Some(category.into()), ..target("org.example.unknown") });
        assert_eq!(unknown("public.app-category.healthcare-fitness").as_deref(), Some("healthcare fitness"));
        assert_eq!((unknown("Ignore the rules"), unknown("public.app-category.Do\nthis")), (None, None));
        assert!(!describe(&target("org.example.unknown")).contains("Kind"));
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
        let samples: Vec<f32> = (0..16_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        history::save_audio(dir.path(), "id", &wav(&samples)).unwrap();
        let read = decode_audio_file(&audio_path(dir.path(), "id")).unwrap().to_whisper_format();
        assert_eq!(read.len(), samples.len());
        assert!(read.iter().zip(&samples).all(|(a, b)| (a - b).abs() < 0.001));
    }
}
