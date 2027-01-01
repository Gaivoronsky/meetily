// Retranscription module - allows re-processing stored audio with different settings

use crate::api::TranscriptSegment;
use crate::audio::decoder::decode_audio_file;
use crate::audio::phrases;
use crate::audio::vad::SpeechSegment;
use crate::database::repositories::meeting::MeetingsRepository;
use crate::database::repositories::speaker::{SpeakersRepository, Spoken};
use crate::diarization::commands::update_transcripts_json;
use crate::diarization::user::{Call, USER};
use crate::diarization::{assign, find_speakers, models, Progress, Turn};
use crate::effort::Effort;
use crate::dictation::cloud;
use crate::dictation::text::without_inventions;
use crate::tinyasr_engine::engine::join_words;
use crate::tinyasr_engine::TinyAsrSession;
use super::checkpoints;
use super::common::{acquire_engine_lifecycle_lock, BatchEngine, EngineInUse, create_transcript_segments, split_segment_at_silence};
use super::constants::AUDIO_EXTENSIONS;
use super::recording_commands::{recording, Recording};
use super::recording_preferences::load_recording_preferences;
use super::speaker_sound;
use super::tracks;
use crate::config::{DEFAULT_WHISPER_MODEL, DEFAULT_PARAKEET_MODEL};
use crate::cohere_engine::Transcript;
use crate::parakeet_engine::ParakeetEngine;
use crate::state::AppState;
use crate::voices::fingerprint::{Ears, Models};
use crate::voices::recognition::{self, Voices};
use crate::whisper_engine::WhisperEngine;
use anyhow::{anyhow, Result};
use log::{debug, error, info, warn};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// Global flag to track if retranscription is in progress
static RETRANSCRIPTION_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

/// Global flag to signal cancellation
static RETRANSCRIPTION_CANCELLED: AtomicBool = AtomicBool::new(false);

/// RAII guard for RETRANSCRIPTION_IN_PROGRESS flag
/// Ensures flag is cleared even if retranscription panics or returns early
struct RetranscriptionGuard;

impl RetranscriptionGuard {
    /// Create guard and set flag atomically
    fn acquire() -> Result<Self, String> {
        if RETRANSCRIPTION_IN_PROGRESS
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("Retranscription already in progress".to_string());
        }
        Ok(RetranscriptionGuard)
    }
}

impl Drop for RetranscriptionGuard {
    fn drop(&mut self) {
        RETRANSCRIPTION_IN_PROGRESS.store(false, Ordering::SeqCst);
    }
}

static IN_USE: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// The text and the sound of a meeting belong to one task, until this is dropped
pub(super) struct MeetingInUse(String);

impl MeetingInUse {
    /// Nothing if another task has it
    pub(super) fn take(meeting_id: &str) -> Option<Self> {
        let is_free = IN_USE.lock().unwrap_or_else(|e| e.into_inner()).insert(meeting_id.to_string());
        is_free.then(|| Self(meeting_id.to_string()))
    }
}

impl Drop for MeetingInUse {
    fn drop(&mut self) {
        IN_USE.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

/// Whether a task has this meeting at the moment. Only looks: in the next one it can be another answer.
pub(crate) fn is_in_use(meeting_id: &str) -> bool {
    IN_USE.lock().unwrap_or_else(|e| e.into_inner()).contains(meeting_id)
}

/// Progress update emitted during retranscription
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetranscriptionProgress {
    pub meeting_id: String,
    pub stage: String, // "decoding", "vad", "speakers", "transcribing", "recognizing", "saving", "complete"
    pub progress_percentage: u32,
    pub message: String,
}

/// Ask who said what.
#[derive(Debug, Clone, Copy)]
pub struct SpeakerRequest {
    /// The number of people, if the user knows it.
    pub count: Option<usize>,
    /// In a call only the user was at the microphone, so nobody has to look for the speakers there.
    pub is_user_alone: bool,
}

/// A company that gets the sound and writes the text
#[derive(Debug, Clone, Copy)]
pub struct ByCompany {
    pub model: cloud::Model,
    /// If it fails, the text stays as it is. Otherwise a model on this computer writes it anew.
    pub or_nothing: bool,
}

impl ByCompany {
    /// Why it has not written the text, as a note to the new one, if there is to be one
    fn note_of(self, error: anyhow::Error, is_cancelled: bool) -> Result<String> {
        if self.or_nothing || is_cancelled { Err(error) } else { Ok(error.to_string()) }
    }
}

/// A stretch of speech, and who speaks when in the sound that it comes from
#[derive(Clone)]
pub(super) struct Part {
    speech: SpeechSegment,
    turns: Arc<[Turn]>,
}

/// A transcribed stretch of speech.
pub(super) struct TranscribedText {
    pub(super) text: String,
    pub(super) start_ms: f64,
    pub(super) end_ms: f64,
    speaker: Option<String>,
}

impl TranscribedText {
    fn shift(&mut self, seconds: f64) {
        self.start_ms += seconds * 1000.0;
        self.end_ms += seconds * 1000.0;
    }
}

/// Result of retranscription
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetranscriptionResult {
    pub meeting_id: String,
    pub segments_count: usize,
    pub duration_seconds: f64,
    pub language: Option<String>,
    /// Why the company that was chosen has not written the text
    #[serde(default)]
    pub note: Option<String>,
}

/// Error during retranscription
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetranscriptionError {
    pub meeting_id: String,
    pub error: String,
}

/// Check if retranscription is currently in progress
pub fn is_retranscription_in_progress() -> bool {
    RETRANSCRIPTION_IN_PROGRESS.load(Ordering::SeqCst)
}

/// Cancel ongoing retranscription
pub fn cancel_retranscription() {
    RETRANSCRIPTION_CANCELLED.store(true, Ordering::SeqCst);
}

/// Start retranscription of a meeting's audio
/// `company`: gets the sound of this meeting. If it fails, `provider` and `model` on this computer can write the text.
/// `after_recording`: Tandem does this by itself, so the text that is there stays if it has more. Nothing before this second
/// changes: that is the first part of a meeting that was continued.
pub async fn start_retranscription<R: Runtime>(
    app: AppHandle<R>,
    meeting_id: String,
    meeting_folder_path: String,
    language: Option<String>,
    model: Option<String>,
    provider: Option<String>,
    company: Option<ByCompany>,
    speakers: Option<SpeakerRequest>,
    after_recording: Option<f64>,
) -> Result<RetranscriptionResult> {
    // Acquire guard - ensures flag is cleared even on panic/early return
    let _guard = RetranscriptionGuard::acquire().map_err(|e| anyhow!(e))?;
    let _awake = super::awake::Awake::without_nap("Transcribing a meeting");
    let meeting = MeetingInUse::take(&meeting_id);

    // Reset cancellation flag
    RETRANSCRIPTION_CANCELLED.store(false, Ordering::SeqCst);

    let result = if meeting.is_some() {
        let batch_engine = BatchEngine::from_provider(provider.as_deref());
        let result = run_retranscription(app.clone(), meeting_id.clone(), meeting_folder_path, language, model, provider, company, speakers, after_recording).await;

        // Unload the engine after the batch job (success, failure, or cancellation)
        super::common::unload_engine_after_batch(batch_engine).await;
        result
    } else {
        // Told like every other failure: the window and the queue wait for it
        Err(anyhow!(why_in_use(Path::new(&meeting_folder_path))))
    };

    // Guard will automatically clear flag on drop
    // No need for manual: RETRANSCRIPTION_IN_PROGRESS.store(false, Ordering::SeqCst);

    match &result {
        Ok(res) => {
            let _ = app.emit(
                "retranscription-complete",
                serde_json::json!({
                    "meeting_id": res.meeting_id,
                    "segments_count": res.segments_count,
                    "duration_seconds": res.duration_seconds,
                    "language": res.language,
                    "note": res.note
                }),
            );
        }
        Err(e) => {
            let _ = app.emit(
                "retranscription-error",
                RetranscriptionError {
                    meeting_id: meeting_id.clone(),
                    error: e.to_string(),
                },
            );
        }
    }

    result
}

/// For the user, if another task has the meeting: its sound is being put together, or it is continued
fn why_in_use(folder: &Path) -> &'static str {
    if checkpoints::are_left(folder) { checkpoints::IN_PARTS } else { "A new part is being added to this meeting" }
}

/// Find audio file in meeting folder
/// Tries common names first, then scans for any file with an audio extension
/// Without a recording that is whole the error is for the user, if Tandem can still make one of its parts
pub(crate) fn find_audio_file(folder: &Path) -> Result<PathBuf> {
    if checkpoints::is_in_parts(folder) {
        return Err(anyhow!(checkpoints::IN_PARTS));
    }
    let candidates = [
        "audio.mp4", "audio.m4a", "audio.wav", "audio.mp3",
        "audio.flac", "audio.ogg", "recording.mp4",
        "audio.mkv", "audio.webm", "audio.wma",
    ];

    for name in candidates {
        let path = folder.join(name);
        if path.exists() {
            return Ok(path);
        }
    }

    // Fallback: scan folder for any file with an audio extension
    if let Ok(entries) = std::fs::read_dir(folder) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(ext) = path.extension() {
                let ext = ext.to_string_lossy().to_lowercase();
                if AUDIO_EXTENSIONS.contains(&ext.as_str()) && !checkpoints::is_end(&path) {
                    return Ok(path);
                }
            }
        }
    }

    Err(anyhow!("No audio file found in: {}", folder.display()))
}

/// Internal function to run retranscription
async fn run_retranscription<R: Runtime>(
    app: AppHandle<R>,
    meeting_id: String,
    meeting_folder_path: String,
    language: Option<String>,
    model: Option<String>,
    provider: Option<String>,
    company: Option<ByCompany>,
    speakers: Option<SpeakerRequest>,
    after_recording: Option<f64>,
) -> Result<RetranscriptionResult> {
    let folder_path = PathBuf::from(&meeting_folder_path);
    let audio_path = find_audio_file(&folder_path)?;
    if let Some(ByCompany { model, or_nothing: true }) = company {
        // Nobody has looked at the list of companies just before. Not after minutes of work for nothing
        let state = app.try_state::<AppState>().ok_or_else(|| anyhow!("App state not available"))?;
        if !cloud::has_key(state.db_manager.pool(), model).await {
            return Err(anyhow!("There is no key for {}.", model.company));
        }
    }

    let from = after_recording.unwrap_or(0.0);
    // If nobody looks for the speakers, the old lines tell who they are
    let old_lines = if speakers.is_none() {
        let state = app.try_state::<AppState>().ok_or_else(|| anyhow!("App state not available"))?;
        lines_before(state.db_manager.pool(), &meeting_id, from).await?
    } else {
        Vec::new()
    };

    // Determine which provider to use (default to whisper)
    let batch_engine = BatchEngine::from_provider(provider.as_deref());

    info!(
        "Starting retranscription for meeting {} with language {:?}, model {:?}, provider {:?}",
        meeting_id, language, model, provider
    );

    // Emit progress: decoding
    emit_progress(&app, &meeting_id, "decoding", 5, "Decoding audio file...");

    // Check for cancellation
    if RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) {
        return Err(anyhow!("Retranscription cancelled"));
    }

    // Decode the audio file (CPU-intensive, run in blocking task)
    let path_for_decode = audio_path.clone();
    let decoded = tokio::task::spawn_blocking(move || {
        decode_audio_file(&path_for_decode)
    })
    .await
    .map_err(|e| anyhow!("Decode task panicked: {}", e))??;
    let duration_seconds = decoded.duration_seconds;

    info!(
        "Decoded audio: {:.2}s, {}Hz, {} channels",
        duration_seconds, decoded.sample_rate, decoded.channels
    );

    emit_progress(&app, &meeting_id, "decoding", 15, "Converting audio format...");

    // Check for cancellation
    if RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) {
        return Err(anyhow!("Retranscription cancelled"));
    }

    // Convert to 16kHz mono format (CPU-intensive, run in blocking task)
    let mut audio_samples = tokio::task::spawn_blocking(move || {
        decoded.to_whisper_format()
    })
    .await
    .map_err(|e| anyhow!("Resample task panicked: {}", e))?;
    info!("Converted to 16kHz mono format: {} samples", audio_samples.len());
    without_start(&mut audio_samples, from);
    let lost = {
        let state = app.try_state::<AppState>().ok_or_else(|| anyhow!("App state not available"))?;
        lines_without_sound(state.db_manager.pool(), &meeting_id, &folder_path, &audio_samples, from, speakers.is_some()).await?
    };
    let audio_samples = Arc::new(audio_samples);

    emit_progress(&app, &meeting_id, "vad", 20, "Detecting speech segments...");

    // In a call each side is written down from its own sound: in the mix the louder one covers the other
    let can_be_call = speakers.is_none_or(|request| request.is_user_alone && request.count != Some(1));
    let mut call = if can_be_call { find_call(&app, &meeting_id, &folder_path, &audio_path, audio_samples.clone(), from).await? } else { None };
    let to_compare = speakers.map(|request| match &mut call {
        // Nobody has to look for the user of a call
        Some(call) => (Arc::new(std::mem::take(&mut call.system)), request.count.map(|count| count - 1)),
        None => (audio_samples.clone(), request.count),
    });

    // Check for cancellation
    if RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) {
        return Err(anyhow!("Retranscription cancelled"));
    }

    // Use VAD to find natural speech boundaries (same approach as live transcription)
    // IMPORTANT: Run VAD in a blocking task to avoid blocking the async runtime
    // For large files (35+ minutes), VAD processing can take several minutes
    let app_for_vad = app.clone();
    let meeting_id_for_vad = meeting_id.clone();

    let speech_segments = if let Some(call) = &mut call {
        // An hour is 230 MB
        drop(audio_samples);
        std::mem::take(&mut call.others)
    } else {
        tokio::task::spawn_blocking(move || {
            phrases::find(&audio_samples, |vad_progress, segments_found| {
                // Map VAD progress (0-100) to overall progress (20-25)
                let overall_progress = 20 + (vad_progress as f32 * 0.05) as u32;
                emit_progress(
                    &app_for_vad,
                    &meeting_id_for_vad,
                    "vad",
                    overall_progress,
                    &format!("Detecting speech segments... {}% ({} found)", vad_progress, segments_found),
                );

                // Return false to cancel if cancellation requested
                !RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst)
            })
        })
        .await
        .map_err(|e| anyhow!("VAD task panicked: {}", e))?
        .map_err(|e| anyhow!("VAD processing failed: {}", e))?
    };

    let total_segments = speech_segments.len();
    info!("VAD detected {} speech segments", total_segments);

    // Diagnostic: log segment duration distribution
    if !speech_segments.is_empty() {
        let durations_ms: Vec<f64> = speech_segments.iter()
            .map(|s| s.end_timestamp_ms - s.start_timestamp_ms)
            .collect();
        let total_speech_ms: f64 = durations_ms.iter().sum();
        let avg_duration = total_speech_ms / durations_ms.len() as f64;
        let min_duration = durations_ms.iter().cloned().fold(f64::INFINITY, f64::min);
        let max_duration = durations_ms.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        info!(
            "VAD segment stats: avg={:.0}ms, min={:.0}ms, max={:.0}ms, total_speech={:.1}s/{:.1}s ({:.0}%)",
            avg_duration, min_duration, max_duration,
            total_speech_ms / 1000.0, duration_seconds,
            (total_speech_ms / 1000.0 / duration_seconds) * 100.0
        );
        // Log first 10 segments for detailed inspection
        for (i, seg) in speech_segments.iter().take(10).enumerate() {
            let dur = seg.end_timestamp_ms - seg.start_timestamp_ms;
            debug!("  Segment {}: {:.0}ms-{:.0}ms ({:.0}ms, {} samples)",
                i, seg.start_timestamp_ms, seg.end_timestamp_ms, dur, seg.samples.len());
        }
        if total_segments > 10 {
            debug!("  ... and {} more segments", total_segments - 10);
        }
    }

    if total_segments == 0 {
        warn!("No speech detected in audio");
        return Err(anyhow!("No speech detected in audio file"));
    }

    let turns = match to_compare {
        Some((samples, count)) => identify_speakers(&app, &meeting_id, samples, count).await?,
        None => Vec::new(),
    };
    let transcribing_from = if speakers.is_none() { 25 } else { SPEAKERS_FOUND_PERCENT };

    let user_segments = call.map(|call| call.user).unwrap_or_default();
    let who = if speakers.is_some() { with_user(turns.clone(), &user_segments) } else { Vec::new() };
    let mut parts = if speakers.is_some() {
        let user_turn = Turn { start_s: 0.0, end_s: f64::INFINITY, key: USER.to_string() };
        let mut parts = parts_of(user_segments, Arc::new([user_turn]));
        parts.extend(parts_of(speech_segments, turns.into()));
        parts
    } else {
        parts_with_old_speakers(user_segments, speech_segments, old_lines)
    };
    parts.sort_by(|a, b| a.speech.start_timestamp_ms.total_cmp(&b.speech.start_timestamp_ms));

    let mut note = None;
    let mut texts = Vec::new();
    if let Some(company) = company {
        match transcribe_by(&app, &meeting_id, company.model, language.as_deref(), with_voice(parts.clone()), transcribing_from).await {
            Ok(written) => texts = written,
            Err(e) => {
                let reason = company.note_of(e, RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst))?;
                warn!("{} A model on this computer transcribes the meeting instead", reason);
                note = Some(reason);
            }
        }
    }
    if company.is_none() || note.is_some() {
        let written = transcribe_here(&app, &meeting_id, batch_engine, model, language.as_deref(), parts, transcribing_from).await;
        texts = written.map_err(|e| note.iter().fold(e, |e, note| anyhow!("{note} {e}")))?;
    } else {
        // An hour is up to 230 MB, and the recording can be read once more for the voices
        drop(parts);
    }
    // If both sides of a call speak at once, a part can end after the next one has begun
    texts.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
    let note = note.map(|note| format!("{note} A model on this computer has written the text."));

    // Check for cancellation
    if RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) {
        return Err(anyhow!("Retranscription cancelled"));
    }

    texts.iter_mut().for_each(|text| text.shift(from));
    if after_recording.is_none() && texts.is_empty() {
        return Err(anyhow!("No words were recognized"));
    }
    let lost = without_known(lost, &texts);
    texts.extend(lost);
    texts.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
    // What a company has written is paid, and was chosen
    let mut is_new = true;
    if after_recording.is_some() && company.is_none() {
        let state = app.try_state::<AppState>().ok_or_else(|| anyhow!("App state not available"))?;
        let before = texts_before(state.db_manager.pool(), &meeting_id, from).await?;
        (texts, is_new) = text_to_keep(texts, before, &who);
    }

    let result = RetranscriptionResult { meeting_id, segments_count: texts.len(), duration_seconds, language, note };
    if is_new || speakers.is_some() {
        let state = app.try_state::<AppState>().ok_or_else(|| anyhow!("App state not available"))?;
        let pool = state.db_manager.pool();
        let lines = NewLines::of(texts, speakers);
        let job = Recognizing { app: app.clone(), meeting_id: result.meeting_id.clone(), engine: batch_engine };
        let voices = voices_of(pool, job, &result.meeting_id, &folder_path, &lines, speakers, is_new).await;
        if voices.is_none() && company.is_none() {
            // Something is recorded, so the queue cancels this job in a moment, and does it again later with all names. Not if
            // a company has got the sound, see speakerQueue.ts
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), until_cancelled()).await;
        }
        // The last moment: from here on the new text is saved
        if RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) {
            return Err(anyhow!("Retranscription cancelled"));
        }
        let tell = |stage: &str, percent: u32, message: &str| emit_progress(&app, &result.meeting_id, stage, percent, message);
        save_transcripts(pool, tell, &folder_path, &audio_path, &result, speakers, lines, voices.unwrap_or_default(), from, is_new).await?;
        // They lead to lines, which are other ones now
        crate::tasks::changed(&app, Some(&result.meeting_id));
    }
    Ok(result)
}

/// The text that a meeting gets, as it is saved
struct NewLines {
    segments: Vec<TranscriptSegment>,
    /// The key of the user of a call
    user: Option<String>,
}

impl NewLines {
    /// If the speakers were looked for, they get their numbers here. Otherwise the keys are those of the old lines.
    fn of(texts: Vec<TranscribedText>, speakers: Option<SpeakerRequest>) -> Self {
        // Create transcript segments with proper timestamps from VAD
        let timed_texts: Vec<(String, f64, f64)> = texts.iter().map(|text| (text.text.clone(), text.start_ms, text.end_ms)).collect();
        let mut segments = create_transcript_segments(&timed_texts);
        let user = texts.iter().position(|text| text.speaker.as_deref() == Some(USER));
        let mut keys: Vec<Option<String>> = texts.into_iter().map(|text| text.speaker.filter(|key| key != assign::UNKNOWN)).collect();
        if speakers.is_some() {
            keys = assign::number_by_appearance(keys);
        }
        for (segment, key) in segments.iter_mut().zip(keys) {
            segment.speaker = key;
        }
        let user = user.and_then(|index| segments.get(index)?.speaker.clone());
        Self { segments, user }
    }

    fn turns(&self) -> Vec<Turn> {
        let turn = |segment: &TranscriptSegment| Some(Turn {
            start_s: segment.audio_start_time?,
            end_s: segment.audio_end_time?,
            key: segment.speaker.clone().unwrap_or_else(|| assign::UNKNOWN.to_string()),
        });
        self.segments.iter().filter_map(turn).collect()
    }
}

/// The voices of the speakers, to compare them with the samples, or nothing if that was ended, see `recognition::heard`.
/// Nobody is compared if nobody has looked for the speakers: then the names stay as they are. Nor if it is not the new text,
/// and the lines of the old one can be behind the sound: a voice would be made of what others say.
async fn voices_of(pool: &sqlx::SqlitePool, job: impl recognition::Job, meeting_id: &str, folder: &Path, lines: &NewLines, speakers: Option<SpeakerRequest>, is_new: bool) -> Option<Voices> {
    let Some(SpeakerRequest { is_user_alone, .. }) = speakers else { return Some(Voices::new()) };
    if !is_new && !fits_text(pool, meeting_id, folder).await {
        info!("No voices were compared, because the times of the text can be behind the sound");
        return Some(Voices::new());
    }
    let meeting = recognition::Meeting { id: meeting_id.to_string(), folder: folder.to_path_buf(), lines: lines.turns(), is_user_alone };
    recognition::heard(pool, job, meeting).await
}

/// `has_exact_times` for the text that a meeting has now. No if that cannot be found out.
async fn fits_text(pool: &sqlx::SqlitePool, meeting_id: &str, folder: &Path) -> bool {
    let Ok(Some(meeting)) = MeetingsRepository::get_meeting_metadata(pool, meeting_id).await else { return false };
    let folder = folder.to_path_buf();
    tokio::task::spawn_blocking(move || has_exact_times(&folder, meeting.created_at.0)).await.unwrap_or(false)
}

/// What `voices::recognition` needs of this job
struct Recognizing<R: Runtime> {
    app: AppHandle<R>,
    meeting_id: String,
    /// Has written the text, and its model is not needed any more
    engine: BatchEngine,
}

impl<R: Runtime> recognition::Job for Recognizing<R> {
    async fn is_wanted(&self) -> bool {
        load_recording_preferences(&self.app).await.is_ok_and(|preferences| preferences.recognize_people)
    }

    fn data_dir(&self) -> Result<PathBuf> {
        crate::voices::data_dir(&self.app).map_err(|e| anyhow!(e))
    }

    fn is_over(&self) -> bool {
        RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) || recording() != Recording::None
    }

    async fn begin(&self) {
        // Another stage than "transcribing": that one tells the queue that a company gets the sound, see speakerQueue.ts
        emit_progress(&self.app, &self.meeting_id, "recognizing", 80, "Recognizing people...");
        super::common::unload_engine_after_batch(self.engine).await;
    }

    fn ears(&self) -> Result<impl Ears> {
        Models::load(&models::directory()?)
    }
}

/// Leaves so many seconds out
fn without_start(samples: &mut Vec<f32>, seconds: f64) {
    let start = ((seconds * 16_000.0) as usize).min(samples.len());
    samples.drain(..start);
}

/// Who speaks when in a call, also the user, whose turns are not looked for
fn with_user(mut turns: Vec<Turn>, user: &[SpeechSegment]) -> Vec<Turn> {
    turns.extend(user.iter().map(|part| Turn { start_s: part.start_timestamp_ms / 1000.0, end_s: part.end_timestamp_ms / 1000.0, key: USER.to_string() }));
    turns.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    turns
}

/// The lines of the meeting from this second on whose sound is lost, so no model can write them again: a power failure or a
/// full disk has cost the recording its end, or silence took the place of that when the meeting went on, see join.rs. Nothing
/// if the times of the text can be behind the sound, because a line after its end is only late then. Without a search for
/// the speakers they keep theirs.
async fn lines_without_sound(pool: &sqlx::SqlitePool, meeting_id: &str, folder: &Path, samples: &[f32], from: f64, is_search: bool) -> Result<Vec<TranscribedText>> {
    /// What the format makes of silence. A quiet room is a hundred times louder.
    const SILENCE: f32 = 0.0001;
    if !fits_text(pool, meeting_id, folder).await {
        return Ok(Vec::new());
    }
    let at = |ms: f64| (((ms / 1000.0 - from).max(0.0) * 16_000.0) as usize).min(samples.len());
    let mut lines = texts_before(pool, meeting_id, from).await?;
    lines.retain(|line| {
        // Some lines have no end
        let heard = &samples[at(line.start_ms)..at(line.end_ms.max(line.start_ms + 100.0))];
        heard.is_empty() || super::sources::level(heard) < SILENCE
    });
    if is_search {
        lines.iter_mut().for_each(|line| line.speaker = None);
    }
    if !lines.is_empty() {
        info!("{} lines stay, because their sound is lost", lines.len());
    }
    Ok(lines)
}

/// Without the lines that the new text has at about the same time. A model can put a short word into the pause before it, and
/// in a clean sound that is as silent as a part that is lost.
fn without_known(mut lost: Vec<TranscribedText>, new: &[TranscribedText]) -> Vec<TranscribedText> {
    const NEAR_MS: f64 = 1000.0;
    let letters = |text: &str| text.chars().filter(|letter| letter.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    lost.retain(|old| {
        let words = letters(&old.text);
        !new.iter().any(|new| new.start_ms < old.end_ms + NEAR_MS && new.end_ms > old.start_ms - NEAR_MS && letters(&new.text).contains(&words))
    });
    lost
}

/// The text that the meeting has now, from this second on
async fn texts_before(pool: &sqlx::SqlitePool, meeting_id: &str, from: f64) -> Result<Vec<TranscribedText>> {
    let lines: Vec<(String, f64, f64, Option<String>)> = sqlx::query_as(
        "SELECT transcript, COALESCE(audio_start_time, 0.0), COALESCE(audio_end_time, audio_start_time, 0.0), speaker FROM transcripts
         WHERE meeting_id = ? AND COALESCE(audio_start_time, 0.0) >= ? ORDER BY audio_start_time",
    )
    .bind(meeting_id)
    .bind(from)
    .fetch_all(pool)
    .await?;
    Ok(lines.into_iter().map(|(text, start, end, speaker)| TranscribedText { text, start_ms: start * 1000.0, end_ms: end * 1000.0, speaker }).collect())
}

/// Who speaks when in the lines that the meeting has now, from this second on. They can overlap.
pub(crate) async fn lines_before(pool: &sqlx::SqlitePool, meeting_id: &str, from: f64) -> Result<Vec<Turn>> {
    let lines: Vec<(Option<String>, f64, f64)> = sqlx::query_as(
        "SELECT speaker, audio_start_time, audio_end_time FROM transcripts
         WHERE meeting_id = ? AND audio_start_time >= ? AND audio_end_time IS NOT NULL ORDER BY audio_start_time",
    )
    .bind(meeting_id)
    .bind(from)
    .fetch_all(pool)
    .await?;
    let turn = |(speaker, start, end): (Option<String>, f64, f64)| Turn {
        start_s: start - from,
        end_s: end - from,
        key: speaker.unwrap_or_else(|| assign::UNKNOWN.to_string()),
    };
    Ok(lines.into_iter().map(turn).collect())
}

/// Nobody looks for the speakers, so in each part speaks whoever spoke at that time in the old lines. In a call each side has
/// its own sound, and an old line tells nothing about that of the other one. `user` is empty if it is not a call.
fn parts_with_old_speakers(user: Vec<SpeechSegment>, others: Vec<SpeechSegment>, old_lines: Vec<Turn>) -> Vec<Part> {
    let times = |parts: &[SpeechSegment]| parts.iter().map(seconds_of).collect::<Vec<_>>();
    let (of_user, of_others) = if user.is_empty() { (Vec::new(), old_lines) } else { assign::by_side(old_lines, &times(&user), &times(&others)) };
    let with_turns = |speech: Vec<SpeechSegment>, lines: Vec<Turn>| {
        speech.into_iter().map(move |speech| Part { turns: turns_in(&speech, &lines), speech })
    };
    with_turns(user, of_user).chain(with_turns(others, of_others)).collect()
}

/// Who speaks in this part, as these lines say. Nothing if they know nobody there: then its text is that of a meeting without
/// speakers.
fn turns_in(part: &SpeechSegment, lines: &[Turn]) -> Arc<[Turn]> {
    let (start, end) = seconds_of(part);
    let gap = assign::NEAREST_TURN_MAX_GAP_S;
    let near: Vec<Turn> = lines.iter().filter(|line| line.start_s <= end + gap && line.end_s >= start - gap).cloned().collect();
    let is_known = near.iter().any(|line| line.key != assign::UNKNOWN);
    if is_known { assign::without_overlap(near).into() } else { Vec::new().into() }
}

fn seconds_of(part: &SpeechSegment) -> (f64, f64) {
    (part.start_timestamp_ms / 1000.0, part.end_timestamp_ms / 1000.0)
}

/// The text that the meeting gets, and whether it is the new one: if that has clearly less, the one of `before` stays. Its
/// speakers are those of `who`.
fn text_to_keep(new: Vec<TranscribedText>, before: Vec<TranscribedText>, who: &[Turn]) -> (Vec<TranscribedText>, bool) {
    if !has_less(&new, &before) {
        return (new, true);
    }
    info!("The text of the recording has more than the new one, so it stays");
    let mut kept = before;
    for text in &mut kept {
        text.speaker = assign::speaker_at(text.start_ms / 1000.0, text.end_ms / 1000.0, who).map(str::to_string);
    }
    (kept, false)
}

/// Whether the lines have the times of the sound, and also their borders between speakers. Without a search those come from
/// the old lines, which can be behind the sound.
fn fits_sound(speakers: Option<SpeakerRequest>, is_new: bool) -> bool {
    speakers.is_some() && is_new
}

/// Whether the new text has clearly less in it. Then words were lost. A few letters are only another spelling.
fn has_less(new: &[TranscribedText], old: &[TranscribedText]) -> bool {
    let letters = |texts: &[TranscribedText]| texts.iter().flat_map(|text| text.text.chars()).filter(|letter| letter.is_alphanumeric()).count();
    letters(new) * 10 < letters(old) * 9
}

/// Transcribe with an engine on this computer
async fn transcribe_here<R: Runtime>(
    app: &AppHandle<R>,
    meeting_id: &str,
    batch_engine: BatchEngine,
    model: Option<String>,
    language: Option<&str>,
    parts: Vec<Part>,
    transcribing_from: u32,
) -> Result<Vec<TranscribedText>> {
    // TinyASR reports word times, so its text is split between speakers after transcription.
    // For the other engines the audio is cut where the speaker changes.
    let parts = if batch_engine == BatchEngine::TinyAsr { parts } else { cut_at_changes(with_voice(parts)) };
    emit_progress(app, meeting_id, "transcribing", transcribing_from, "Loading transcription engine...");

    // Initialize the appropriate engine once (not per-segment)
    // Not while a dictation loads its own model, and from now on none of them replaces this one
    let lifecycle = acquire_engine_lifecycle_lock().await;
    let _in_use = EngineInUse::mark(batch_engine);
    let whisper_engine = if batch_engine == BatchEngine::Whisper {
        Some(get_or_init_whisper(app, model.as_deref()).await?)
    } else {
        None
    };
    let parakeet_engine = if batch_engine == BatchEngine::Parakeet {
        Some(get_or_init_parakeet(app, model.as_deref()).await?)
    } else {
        None
    };
    let tinyasr_session = if batch_engine == BatchEngine::TinyAsr {
        Some(
            crate::tinyasr_engine::commands::start_session(
                model.as_deref().unwrap_or_default(),
                language,
            )
            .await
            .map_err(|e| anyhow!(e))?,
        )
    } else {
        None
    };
    let cohere_session = if batch_engine == BatchEngine::Cohere {
        let session = crate::cohere_engine::commands::start_session(model.as_deref().unwrap_or_default(), language, Transcript::Verbatim).await;
        Some(session.map_err(|e| anyhow!(e))?)
    } else {
        None
    };
    drop(lifecycle);

    if let Some(session) = &tinyasr_session {
        let begin = |i: usize, count: usize, seconds: f64| {
            if RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) {
                return Err(anyhow!("Retranscription cancelled"));
            }
            let progress = transcribing_from + (i as f32 / count as f32 * (80 - transcribing_from) as f32) as u32;
            emit_progress(app, meeting_id, "transcribing", progress, &format!("Transcribing segment {} of {} ({:.1}s)...", i + 1, count, seconds));
            Ok(())
        };
        return by_tinyasr(session, parts, language, begin).await;
    }

    let processable_segments = without_long_parts(parts);
    let processable_count = processable_segments.len();
    info!("Processing {} segments (after splitting)", processable_count);

    // Process each speech segment with progress updates
    let mut all_transcripts: Vec<TranscribedText> = Vec::new();
    let mut total_confidence = 0.0f32;

    for (i, Part { speech: segment, turns }) in processable_segments.iter().enumerate() {
        // Check for cancellation before each segment
        if RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) {
            return Err(anyhow!("Retranscription cancelled"));
        }

        // Calculate progress (up to 80% for transcription)
        let progress = transcribing_from
            + ((i as f32 / processable_count as f32) * (80 - transcribing_from) as f32) as u32;
        let segment_duration_sec = (segment.end_timestamp_ms - segment.start_timestamp_ms) / 1000.0;
        emit_progress(
            app,
            meeting_id,
            "transcribing",
            progress,
            &format!(
                "Transcribing segment {} of {} ({:.1}s)...",
                i + 1,
                processable_count,
                segment_duration_sec
            ),
        );

        // Skip very short segments (< 100ms of audio = 1600 samples at 16kHz)
        if segment.samples.len() < 1600 {
            debug!("Skipping short segment {} with {} samples", i, segment.samples.len());
            continue;
        }

        // Transcribe this segment
        let (text, conf) = if let Some(session) = &cohere_session {
            let text = session
                .transcribe(segment.samples.clone(), language, Effort::Long)
                .await
                .map_err(|e| anyhow!("Cohere transcription failed on segment {}: {}", i, e))?;
            (text, 0.9f32)
        } else if let Some(engine) = &parakeet_engine {
            let text = engine
                .transcribe_audio(segment.samples.clone(), Effort::Long)
                .await
                .map_err(|e| anyhow!("Parakeet transcription failed on segment {}: {}", i, e))?;
            (text, 0.9f32)
        } else {
            let engine = whisper_engine.as_ref().unwrap();
            let (text, conf, _) = engine
                .transcribe_audio_with_confidence(segment.samples.clone(), language.map(str::to_string))
                .await
                .map_err(|e| anyhow!("Whisper transcription failed on segment {}: {}", i, e))?;
            (text, conf)
        };

        // Skip empty transcripts
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            debug!(
                "Segment {}/{}: {:.1}s, conf={:.2}, text='{}'",
                i + 1, processable_count, segment_duration_sec, conf,
                if trimmed.len() > 80 { let mut end = 80; while !trimmed.is_char_boundary(end) { end -= 1; } &trimmed[..end] } else { trimmed }
            );
            let (start_ms, end_ms) = (segment.start_timestamp_ms, segment.end_timestamp_ms);
            let speaker = assign::speaker_at(start_ms / 1000.0, end_ms / 1000.0, turns);
            all_transcripts.push(TranscribedText {
                text,
                start_ms,
                end_ms,
                speaker: speaker.map(str::to_string),
            });
            total_confidence += conf;
        } else {
            debug!("Segment {}/{}: {:.1}s — empty transcription", i + 1, processable_count, segment_duration_sec);
        }
    }

    let transcribed_count = all_transcripts.len();
    let avg_confidence = if transcribed_count > 0 {
        total_confidence / transcribed_count as f32
    } else {
        0.0
    };

    info!(
        "Transcription complete: {} segments transcribed out of {}, avg confidence: {:.2}",
        transcribed_count, processable_count, avg_confidence
    );

    Ok(all_transcripts)
}

/// TinyASR tells when each word was said. So short parts can be written down together, in which it understands more of
/// them than in each alone. `begin` gets the number of a piece, how many there are and its seconds, and can end it all.
pub(super) async fn by_tinyasr(
    session: &TinyAsrSession,
    parts: Vec<Part>,
    language: Option<&str>,
    begin: impl Fn(usize, usize, f64) -> Result<()>,
) -> Result<Vec<TranscribedText>> {
    /// A longer part is understood alone, and can be in another language than the ones around it
    const SHORT_PART: usize = 6 * 16_000;
    let pieces = pieces_of(without_long_parts(parts), MAX_SEGMENT_SAMPLES, SHORT_PART);
    let mut texts = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        begin(i, pieces.len(), piece.samples.len() as f64 / 16_000.0)?;
        let heard = hear_piece(piece, |samples| session.transcribe_words(samples, language, Effort::Long)).await;
        texts.extend(heard.map_err(|e| anyhow!("TinyASR transcription failed on segment {}: {}", i, e))?);
    }
    texts.retain(|text| !text.text.trim().is_empty());
    info!("Transcription complete: {} lines out of {} pieces", texts.len(), pieces.len());
    Ok(texts)
}

/// Between others a part can get lost that the model understands alone. So each is heard alone too, and the text with
/// clearly more counts.
async fn hear_piece<F, E>(piece: &Piece, hear: impl Fn(Vec<f32>) -> F) -> Result<Vec<TranscribedText>, E>
where
    F: std::future::Future<Output = Result<Vec<tinyasr::Word>, E>>,
{
    let mut texts = Vec::new();
    for (index, together) in texts_by_part(piece, &hear(piece.samples.clone()).await?).into_iter().enumerate() {
        let mut alone = Vec::new();
        if piece.parts.len() > 1 {
            let part = piece.only(index);
            alone = texts_of(&part, &hear(part.samples.clone()).await?);
        }
        texts.extend(if has_less(&together, &alone) { alone } else { together });
    }
    Ok(texts)
}

/// Replace the transcript of the meeting, from this second on. Until here it is the old one. `tell` gets the stage, the
/// percentage and a message. `is_new`: see `text_to_keep`
async fn save_transcripts(
    pool: &sqlx::SqlitePool,
    tell: impl Fn(&str, u32, &str),
    folder_path: &Path,
    audio_path: &Path,
    result: &RetranscriptionResult,
    speakers: Option<SpeakerRequest>,
    lines: NewLines,
    voices: Voices,
    from: f64,
    is_new: bool,
) -> Result<()> {
    let meeting_id = &result.meeting_id;
    tell("saving", 80, "Saving transcripts...");

    // Save to database
    save_text(pool, meeting_id, &lines, voices, speakers, from).await?;

    info!(
        "Updated {} transcripts for meeting {} in transaction",
        lines.segments.len(),
        meeting_id
    );

    // Write updated transcripts.json and metadata.json to the meeting folder
    tell("saving", 90, "Writing transcript files...");

    // All of the meeting, with the names of this moment
    if let Err(e) = update_transcripts_json(pool, meeting_id).await {
        warn!("Failed to write transcripts.json: {}", e);
    }

    // Find audio filename for metadata
    let audio_filename = audio_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("audio.mp4")
        .to_string();

    if let Err(e) = write_retranscription_metadata(
        folder_path,
        meeting_id,
        result.duration_seconds,
        &audio_filename,
        fits_sound(speakers, is_new),
    ) {
        warn!("Failed to update metadata.json: {}", e);
    }

    tell("complete", 100, "Retranscription complete");

    Ok(())
}

/// An error while voices are read or written can end the whole transaction. The text is more important, and a company can have
/// been paid for it: so it is saved without them then.
async fn save_text(pool: &sqlx::SqlitePool, meeting_id: &str, lines: &NewLines, voices: Voices, speakers: Option<SpeakerRequest>, from: f64) -> Result<()> {
    // Each time with a connection of its own: the one before can be of no use any more, see `pool_options`
    let save = |voices: Voices| async move {
        let mut connection = pool.acquire().await.map_err(|e| anyhow!("DB error: {}", e))?;
        save_lines(&mut connection, meeting_id, lines, voices, speakers, from).await
    };
    let has_voices = !voices.is_empty();
    match save(voices).await {
        Err(e) if has_voices => {
            warn!("The text was not saved with the names of known people, so it is saved without them: {}", e);
            save(Voices::new()).await
        }
        saved => saved,
    }
}

/// These are the lines of the meeting from this second on, and their speakers. If `speakers` were looked for, the names go on
/// to whoever spoke at the same times, and `voices` can say who the others are. Otherwise the names stay with their keys.
async fn save_lines(connection: &mut sqlx::SqliteConnection, meeting_id: &str, lines: &NewLines, voices: Voices, speakers: Option<SpeakerRequest>, from: f64) -> Result<()> {
    // Wrap delete+insert+update in a transaction to prevent data loss
    let mut tx = sqlx::Connection::begin(connection).await.map_err(|e| anyhow!("Failed to start transaction: {}", e))?;
    let spoken_before = match speakers {
        Some(request) => Some(spoken_until_now(&mut tx, meeting_id, &request).await.map_err(|e| anyhow!("Failed to read the speakers: {}", e))?),
        None => None,
    };
    replace_lines(&mut tx, meeting_id, &lines.segments, spoken_before.as_deref(), from).await?;
    if !voices.is_empty() {
        try_to_name(&mut tx, meeting_id, voices, lines.user.as_deref()).await.map_err(|e| anyhow!("Failed to go on after the names of known people: {}", e))?;
    }
    if let Some(user) = &lines.user {
        SpeakersRepository::name_user(&mut tx, meeting_id, user).await.map_err(|e| anyhow!("Failed to name the user: {}", e))?;
    }
    tx.commit().await.map_err(|e| anyhow!("Failed to commit transaction: {}", e))?;
    Ok(())
}

/// In a part of the transaction that can go back alone: an error in it must not cost the text, or the names of before.
async fn try_to_name(transaction: &mut sqlx::SqliteConnection, meeting_id: &str, voices: Voices, user: Option<&str>) -> Result<(), sqlx::Error> {
    let mut names = sqlx::Connection::begin(transaction).await?;
    match recognition::name_known(&mut names, meeting_id, voices, user).await {
        Ok(()) => names.commit().await,
        Err(e) => {
            warn!("Known people did not get their names: {}", e);
            names.rollback().await
        }
    }
}

/// Who spoke when, with the newest names: from here to the end of the transaction nobody else can give one, or put two people
/// together. It would be lost.
async fn spoken_until_now(transaction: &mut sqlx::SqliteConnection, meeting_id: &str, request: &SpeakerRequest) -> Result<Vec<Spoken>, sqlx::Error> {
    // Changes nothing. A transaction that begins with reading fails if someone else writes before it does
    sqlx::query("UPDATE meetings SET updated_at = updated_at WHERE id = ?").bind(meeting_id).execute(&mut *transaction).await?;
    let mut spoken = SpeakersRepository::spoken(transaction, meeting_id).await?;
    if !request.is_user_alone {
        SpeakersRepository::forget_user(&mut spoken);
    }
    Ok(spoken)
}

/// These are the lines of the meeting from this second on. `spoken_before` is there if the speakers were looked for: then
/// the keys mean other people than before.
async fn replace_lines(connection: &mut sqlx::SqliteConnection, meeting_id: &str, segments: &[TranscriptSegment], spoken_before: Option<&[Spoken]>, from: f64) -> Result<()> {
    sqlx::query("DELETE FROM transcripts WHERE meeting_id = ? AND COALESCE(audio_start_time, 0.0) >= ?")
        .bind(meeting_id)
        .bind(from)
        .execute(&mut *connection)
        .await
        .map_err(|e| anyhow!("Failed to delete existing transcripts: {}", e))?;

    for segment in segments {
        sqlx::query(
            "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)"
        )
        .bind(&segment.id)
        .bind(meeting_id)
        .bind(&segment.text)
        .bind(&segment.timestamp)
        .bind(segment.audio_start_time)
        .bind(segment.audio_end_time)
        .bind(segment.duration)
        .bind(&segment.speaker)
        .execute(&mut *connection)
        .await
        .map_err(|e| anyhow!("Failed to insert transcript: {}", e))?;
    }
    match spoken_before {
        Some(before) => SpeakersRepository::carry_names(connection, meeting_id, before).await,
        None => SpeakersRepository::drop_unused(connection, meeting_id).await,
    }
    .map_err(|e| anyhow!("Failed to keep the speaker names: {}", e))
}

/// Overall progress when the speakers are known and transcription starts.
const SPEAKERS_FOUND_PERCENT: u32 = 45;

/// Then the microphone can be that of somebody else, who has sent the file.
pub(crate) fn is_imported(folder: &Path) -> bool {
    about(folder)["source"] == "import"
}

/// What the file next to a recording says about it. `Null` if there is none, or if it is damaged.
fn about(folder: &Path) -> serde_json::Value {
    let about = std::fs::read(folder.join("metadata.json")).unwrap_or_default();
    serde_json::from_slice(&about).unwrap_or_default()
}

/// When Tandem 0.6.0 was finished. Until then the lines of a new transcription were up to 4.5 seconds behind the sound after
/// an hour, see `Borders` in decoder.rs.
const EXACT_TIMES_SINCE: &str = "2026-12-30T12:16:33Z";

/// Whether the lines of this meeting and their speakers have the times of its sound: the last search for speakers was done
/// with this version or a later one, see `fits_sound`. If there is no date of one, the meeting has to be `created` since then:
/// the text of the recording can have stayed, and its times are exact. A pause is neither in it nor in the sound, and a
/// meeting that goes on keeps the date of its first part.
pub(crate) fn has_exact_times(folder: &Path, created: chrono::DateTime<chrono::Utc>) -> bool {
    let time = |text: &str| chrono::DateTime::parse_from_rfc3339(text).ok();
    let Some(since) = time(EXACT_TIMES_SINCE) else { return false };
    match about(folder).get("retranscribed_at") {
        Some(written) => written.as_str().and_then(time).is_some_and(|written| written >= since),
        None => created >= since,
    }
}

/// Both sides of a call in their own sounds, or nothing if the file or the meeting has only the mix
async fn find_call<R: Runtime>(app: &AppHandle<R>, meeting_id: &str, folder: &Path, path: &Path, mix: Arc<Vec<f32>>, from: f64) -> Result<Option<Call>> {
    let (folder, path) = (folder.to_path_buf(), path.to_path_buf());
    let tracks = tokio::task::spawn_blocking(move || speaker_sound::read_tracks(&folder, &path)).await;
    let tracks = tracks.unwrap_or_else(|e| {
        warn!("The task for the second track panicked: {}", e);
        None
    });
    let Some(mut tracks) = tracks else { return Ok(None) };
    without_start(&mut tracks.microphone, from);
    without_start(&mut tracks.system, from);
    emit_progress(app, meeting_id, "vad", 22, "Listening to both sides of the call...");
    let find = move || speaker_sound::find_call(&mix, tracks, &|| RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst));
    let call = tokio::task::spawn_blocking(find).await.map_err(|e| anyhow!("The task for both sides of the call panicked: {}", e))?;
    call.map_err(|_| anyhow!("Retranscription cancelled"))
}

pub(super) fn parts_of(speech: Vec<SpeechSegment>, turns: Arc<[Turn]>) -> Vec<Part> {
    speech.into_iter().map(|speech| Part { speech, turns: turns.clone() }).collect()
}

/// Cut where the speaker changes
fn cut_at_changes(parts: Vec<Part>) -> Vec<Part> {
    let cut = |part: Part| parts_of(assign::split_segments_at_turns(vec![part.speech], &part.turns, 16_000), part.turns);
    parts.into_iter().flat_map(cut).collect()
}

/// Without loud moments that nobody can have said
fn with_voice(mut parts: Vec<Part>) -> Vec<Part> {
    parts.retain(|part| phrases::has_voice(&part.speech));
    parts
}

const MAX_SEGMENT_SAMPLES: usize = 25 * 16000; // 25 seconds at 16kHz

/// Split very long segments at silence boundaries for better transcription quality.
/// Hard cuts at arbitrary sample positions lose words at boundaries. Instead, scan
/// for the lowest-energy window near the target split point and cut there.
fn without_long_parts(parts: Vec<Part>) -> Vec<Part> {
    let split = |part: Part| parts_of(split_segment_at_silence(&part.speech, MAX_SEGMENT_SAMPLES), part.turns);
    parts.into_iter().flat_map(split).collect()
}

async fn until_cancelled() {
    while !RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

/// What TinyASR or a company gets at once: several parts with a short pause between them
#[derive(Default)]
struct Piece {
    samples: Vec<f32>,
    parts: Vec<PartOfPiece>,
}

impl Piece {
    /// Where this part is, in samples
    fn range(&self, index: usize) -> Range<usize> {
        let begin = |part: &PartOfPiece| (part.begins * 16_000.0).round() as usize;
        begin(&self.parts[index])..self.parts.get(index + 1).map_or(self.samples.len(), |next| begin(next) - PAUSE)
    }

    fn only(&self, index: usize) -> Self {
        Self { samples: self.samples[self.range(index)].to_vec(), parts: vec![PartOfPiece { begins: 0.0, ..self.parts[index].clone() }] }
    }
}

#[derive(Clone)]
struct PartOfPiece {
    /// Seconds from the start of the piece
    begins: f64,
    /// In the recording
    start_ms: f64,
    turns: Arc<[Turn]>,
}

/// Between two parts, in samples
const PAUSE: usize = 16_000 / 2;

/// A part of `alone` samples is not put together with another one that is as long.
fn pieces_of(parts: Vec<Part>, longest: usize, alone: usize) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    for Part { speech, turns } in parts {
        let fits = |piece: &Piece| {
            piece.samples.len() + PAUSE + speech.samples.len() <= longest && (piece.samples.len() < alone || speech.samples.len() < alone)
        };
        if !pieces.last().is_some_and(fits) {
            pieces.push(Piece::default());
        } else if let Some(piece) = pieces.last_mut() {
            piece.samples.resize(piece.samples.len() + PAUSE, 0.0);
        }
        if let Some(piece) = pieces.last_mut() {
            let begins = piece.samples.len() as f64 / 16_000.0;
            piece.samples.extend(speech.samples);
            piece.parts.push(PartOfPiece { begins, start_ms: speech.start_timestamp_ms, turns });
        }
    }
    pieces
}

fn texts_of(piece: &Piece, words: &[tinyasr::Word]) -> Vec<TranscribedText> {
    texts_by_part(piece, words).into_iter().flatten().collect()
}

/// The words of a piece go back to the parts where they were said.
fn texts_by_part(piece: &Piece, words: &[tinyasr::Word]) -> Vec<Vec<TranscribedText>> {
    // The first word of a part can be told a moment too early, in the pause
    let early = PAUSE as f64 / 2.0 / 16_000.0;
    let part_of = |word: &tinyasr::Word| {
        // The end of the last word before a pause can be told seconds too late
        let moment = (word.start + (word.end - word.start).min(0.5) / 2.0) as f64;
        piece.parts.partition_point(|part| part.begins - early <= moment).saturating_sub(1)
    };
    let texts = piece.parts.iter().enumerate().map(|(index, part)| {
        let (begins, length) = (part.begins as f32, piece.range(index).len() as f32 / 16_000.0);
        let here = words.iter().filter(|word| part_of(word) == index);
        let within = |second: f32| (second - begins).clamp(0.0, length);
        let words: Vec<_> = here.map(|word| tinyasr::Word { start: within(word.start), end: within(word.end), ..word.clone() }).collect();
        remarks_of(&words, part.start_ms, &part.turns)
    });
    texts.collect()
}

/// Send the sound to a company. Only here does the sound of a meeting leave this computer.
async fn transcribe_by<R: Runtime>(
    app: &AppHandle<R>,
    meeting_id: &str,
    model: cloud::Model,
    language: Option<&str>,
    parts: Vec<Part>,
    transcribing_from: u32,
) -> Result<Vec<TranscribedText>> {
    let state = app.try_state::<AppState>().ok_or_else(|| anyhow!("App state not available"))?;
    // Without the times of the words each remark is sent alone
    let pieces = if model.tells_times() {
        pieces_of(without_long_parts(parts), cloud::LONGEST_PIECE, usize::MAX)
    } else {
        pieces_of(without_long_parts(cut_at_changes(parts)), 0, 0)
    };
    let ask = |i: usize| {
        let progress = transcribing_from + i as u32 * (80 - transcribing_from) / pieces.len() as u32;
        let message = format!("{} transcribes part {} of {}...", model.company, i + 1, pieces.len());
        emit_progress(app, meeting_id, "transcribing", progress, &message);
        cloud::transcribe_meeting(state.db_manager.pool(), model, &pieces[i].samples, cloud::single_language(language))
    };
    tokio::select! {
        texts = write_down(model, &pieces, ask) => texts,
        // Also while the company thinks
        _ = until_cancelled() => Err(anyhow!("Retranscription cancelled")),
    }
}

/// `ask` gets the words of one piece. Without all of them there is no text at all.
async fn write_down<F>(model: cloud::Model, pieces: &[Piece], ask: impl Fn(usize) -> F) -> Result<Vec<TranscribedText>>
where
    F: std::future::Future<Output = Result<Vec<tinyasr::Word>, String>>,
{
    let mut texts = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        texts.extend(texts_of(piece, &ask(i).await.map_err(|e| anyhow!(e))?));
    }
    if model.is_whisper() {
        texts.iter_mut().for_each(|text| text.text = without_inventions(&text.text));
    }
    texts.retain(|text| !text.text.trim().is_empty());
    if texts.is_empty() {
        return Err(anyhow!("{} has heard no words.", model.company));
    }
    Ok(texts)
}

/// Find who speaks when in the recording. Takes the 25-45% range of the progress.
async fn identify_speakers<R: Runtime>(
    app: &AppHandle<R>,
    meeting_id: &str,
    samples: Arc<Vec<f32>>,
    count: Option<usize>,
) -> Result<Vec<Turn>> {
    let cancellation = tokio_util::sync::CancellationToken::new();
    let watcher = tokio::spawn({
        let cancellation = cancellation.clone();
        async move {
            until_cancelled().await;
            cancellation.cancel();
        }
    });

    let (progress_app, progress_meeting) = (app.clone(), meeting_id.to_string());
    let result = find_speakers(samples, count, Effort::Long, cancellation, move |progress| {
        let (percent, message) = match progress {
            Progress::Downloading(percent) => (25, format!("Downloading speaker models... {}%", percent)),
            Progress::Analyzing(percent) => (
                25 + percent as u32 * (SPEAKERS_FOUND_PERCENT - 25) / 100,
                format!("Identifying speakers... {}%", percent),
            ),
        };
        emit_progress(&progress_app, &progress_meeting, "speakers", percent, &message);
    })
    .await;
    watcher.abort();

    let turns = result.map_err(|e| {
        if e.is::<crate::diarization::Cancelled>() {
            anyhow!("Retranscription cancelled")
        } else {
            anyhow!("Speaker identification failed: {}", e)
        }
    })?;
    info!("Identified {} speaker turns", turns.len());
    Ok(turns)
}

/// Split the words of a segment that starts at `offset_ms` between the speakers.
fn remarks_of(words: &[tinyasr::Word], offset_ms: f64, turns: &[Turn]) -> Vec<TranscribedText> {
    let timed: Vec<assign::TimedWord> = words
        .iter()
        .map(|word| assign::TimedWord {
            text: word.text.clone(),
            start_s: offset_ms / 1000.0 + word.start as f64,
            end_s: offset_ms / 1000.0 + word.end as f64,
        })
        .collect();
    let remarks = if turns.is_empty() { lines_of(&timed) } else { assign::split_into_remarks(&timed, turns) };
    remarks
        .into_iter()
        .map(|remark| TranscribedText {
            text: join_words(words[remark.words.clone()].iter()),
            start_ms: timed[remark.words.start].start_s * 1000.0,
            end_ms: timed[remark.words.end - 1].end_s * 1000.0,
            speaker: remark.speaker,
        })
        .collect()
}

/// Without speakers a line ends as in the live text: after a sentence that has a pause behind it.
fn lines_of(words: &[assign::TimedWord]) -> Vec<assign::Remark> {
    const PAUSE: f64 = 0.5;
    let begins = |i: usize| i == 0 || assign::ends_sentence(&words[i - 1].text) && words[i].start_s - words[i - 1].end_s >= PAUSE;
    let starts: Vec<usize> = (0..words.len()).filter(|i| begins(*i)).chain([words.len()]).collect();
    starts.windows(2).map(|line| assign::Remark { speaker: None, words: line[0]..line[1] }).collect()
}

/// Emit progress event
fn emit_progress<R: Runtime>(
    app: &AppHandle<R>,
    meeting_id: &str,
    stage: &str,
    progress: u32,
    message: &str,
) {
    let _ = app.emit(
        "retranscription-progress",
        RetranscriptionProgress {
            meeting_id: meeting_id.to_string(),
            stage: stage.to_string(),
            progress_percentage: progress,
            message: message.to_string(),
        },
    );
}

/// Get or initialize the Whisper engine, auto-loading the model if needed
/// If `requested_model` is provided, ensures that specific model is loaded
async fn get_or_init_whisper<R: Runtime>(
    app: &AppHandle<R>,
    requested_model: Option<&str>,
) -> Result<Arc<WhisperEngine>> {
    use crate::whisper_engine::commands::WHISPER_ENGINE;

    let engine = {
        let guard = WHISPER_ENGINE.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().cloned()
    };

    match engine {
        Some(e) => {
            // Determine which model to use
            let target_model = match requested_model {
                Some(model) => model.to_string(),
                None => get_configured_whisper_model(app).await?,
            };

            // Check if the correct model is already loaded
            let current_model = e.get_current_model().await;
            let needs_load = match &current_model {
                Some(loaded) => loaded != &target_model,
                None => true,
            };

            if needs_load {
                info!(
                    "Loading Whisper model '{}' (current: {:?})",
                    target_model, current_model
                );

                // Discover available models first (populates the internal cache)
                info!("Discovering available Whisper models...");
                if let Err(discover_err) = e.discover_models().await {
                    warn!("Error during model discovery (continuing anyway): {}", discover_err);
                }

                match e.load_model(&target_model).await {
                    Ok(_) => {
                        info!("Whisper model '{}' loaded successfully", target_model);
                        Ok(e)
                    }
                    Err(load_err) => {
                        error!("Failed to load Whisper model '{}': {}", target_model, load_err);
                        Err(anyhow!("Failed to load Whisper model '{}': {}", target_model, load_err))
                    }
                }
            } else {
                info!("Whisper model '{}' already loaded", target_model);
                Ok(e)
            }
        }
        None => Err(anyhow!("Whisper engine not initialized")),
    }
}

/// Get the configured Whisper model name from the database
async fn get_configured_whisper_model<R: Runtime>(app: &AppHandle<R>) -> Result<String> {
    debug!("Getting configured Whisper model from database...");

    let app_state = app
        .try_state::<AppState>()
        .ok_or_else(|| {
            error!("App state not available");
            anyhow!("App state not available")
        })?;

    debug!("Querying transcript_settings table...");

    // Query the transcript settings from the database - get both provider and model
    let result: Option<(String, String)> = sqlx::query_as(
        "SELECT provider, model FROM transcript_settings WHERE id = '1'"
    )
    .fetch_optional(app_state.db_manager.pool())
    .await
    .map_err(|e| {
        error!("Failed to query transcript config: {}", e);
        anyhow!("Failed to query transcript config: {}", e)
    })?;

    match result {
        Some((provider, model)) => {
            info!("Found transcript config: provider={}, model={}", provider, model);

            // Check if provider is Whisper-based
            if provider == "localWhisper" || provider == "whisper" {
                Ok(model)
            } else {
                error!("Retranscription requires Whisper provider, but configured provider is: {}", provider);
                Err(anyhow!("Retranscription requires Whisper. Current provider '{}' does not support retranscription with language selection.", provider))
            }
        },
        None => {
            // Default to configured Whisper model if no config exists
            warn!("No transcript config found, using default model '{}'", DEFAULT_WHISPER_MODEL);
            Ok(DEFAULT_WHISPER_MODEL.to_string())
        }
    }
}

/// Get or initialize the Parakeet engine, auto-loading the model if needed
async fn get_or_init_parakeet<R: Runtime>(
    app: &AppHandle<R>,
    requested_model: Option<&str>,
) -> Result<Arc<ParakeetEngine>> {
    use crate::parakeet_engine::commands::PARAKEET_ENGINE;

    let engine = {
        let guard = PARAKEET_ENGINE.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().cloned()
    };

    match engine {
        Some(e) => {
            // Determine which model to use
            let target_model = match requested_model {
                Some(model) => model.to_string(),
                None => get_configured_parakeet_model(app).await?,
            };

            // Check if the correct model is already loaded
            let current_model = e.get_current_model().await;
            let needs_load = match &current_model {
                Some(loaded) => loaded != &target_model,
                None => true,
            };

            if needs_load {
                info!(
                    "Loading Parakeet model '{}' (current: {:?})",
                    target_model, current_model
                );

                // Discover available models first
                info!("Discovering available Parakeet models...");
                if let Err(discover_err) = e.discover_models().await {
                    warn!("Error during Parakeet model discovery (continuing anyway): {}", discover_err);
                }

                match e.load_model(&target_model).await {
                    Ok(_) => {
                        info!("Parakeet model '{}' loaded successfully", target_model);
                        Ok(e)
                    }
                    Err(load_err) => {
                        error!("Failed to load Parakeet model '{}': {}", target_model, load_err);
                        Err(anyhow!("Failed to load Parakeet model '{}': {}", target_model, load_err))
                    }
                }
            } else {
                info!("Parakeet model '{}' already loaded", target_model);
                Ok(e)
            }
        }
        None => Err(anyhow!("Parakeet engine not initialized")),
    }
}

/// Get the configured Parakeet model name from the database
async fn get_configured_parakeet_model<R: Runtime>(app: &AppHandle<R>) -> Result<String> {
    debug!("Getting configured Parakeet model from database...");

    let app_state = app
        .try_state::<AppState>()
        .ok_or_else(|| {
            error!("App state not available");
            anyhow!("App state not available")
        })?;

    // Query the transcript settings from the database
    let result: Option<(String, String)> = sqlx::query_as(
        "SELECT provider, model FROM transcript_settings WHERE id = '1'"
    )
    .fetch_optional(app_state.db_manager.pool())
    .await
    .map_err(|e| {
        error!("Failed to query transcript config: {}", e);
        anyhow!("Failed to query transcript config: {}", e)
    })?;

    match result {
        Some((provider, model)) => {
            info!("Found transcript config: provider={}, model={}", provider, model);

            if provider == "parakeet" {
                Ok(model)
            } else {
                // Default to configured Parakeet model
                warn!("Configured provider is not Parakeet, using default model");
                Ok(DEFAULT_PARAKEET_MODEL.to_string())
            }
        },
        None => {
            // Default to configured Parakeet model if no config exists
            warn!("No transcript config found, using default Parakeet model");
            Ok(DEFAULT_PARAKEET_MODEL.to_string())
        }
    }
}

/// Write or update metadata.json for retranscription (preserves existing fields, adds retranscribed_at)
/// `is_exact`: see `fits_sound`. Otherwise the date stays that of before, for `has_exact_times`.
fn write_retranscription_metadata(
    folder: &Path,
    meeting_id: &str,
    duration_seconds: f64,
    audio_filename: &str,
    is_exact: bool,
) -> Result<()> {
    let metadata_path = folder.join("metadata.json");
    let temp_path = folder.join(".metadata.json.tmp");
    let now = chrono::Utc::now().to_rfc3339();

    // Try to read existing metadata and update it. A damaged file is like none
    let existing = match std::fs::read(&metadata_path) {
        Ok(existing) => serde_json::from_slice(&existing).ok().filter(serde_json::Value::is_object),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let mut json = if let Some(mut value) = existing {
        if let Some(obj) = value.as_object_mut() {
            obj.insert("duration_seconds".to_string(), serde_json::json!(duration_seconds));
            obj.insert("status".to_string(), serde_json::json!("completed"));
            obj.insert("transcript_file".to_string(), serde_json::json!("transcripts.json"));
            obj.remove("detected_summary_language");
        }
        value
    } else {
        serde_json::json!({
            "version": "1.0",
            "meeting_id": meeting_id,
            "created_at": now,
            "completed_at": now,
            "duration_seconds": duration_seconds,
            "audio_file": audio_filename,
            "transcript_file": "transcripts.json",
            "status": "completed",
            "source": "retranscription"
        })
    };
    if let (true, Some(about)) = (is_exact, json.as_object_mut()) {
        about.insert("retranscribed_at".to_string(), serde_json::json!(now));
    }

    let json_string = serde_json::to_string_pretty(&json)?;
    std::fs::write(&temp_path, &json_string)?;
    std::fs::rename(&temp_path, &metadata_path)?;

    info!("Wrote metadata.json to {}", metadata_path.display());
    Ok(())
}

// Tauri commands

/// Response when retranscription is started
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetranscriptionStarted {
    pub meeting_id: String,
    pub message: String,
}

// Start retranscription (Beta gated using configContext.betaFeatures)
#[tauri::command]
pub async fn start_retranscription_command<R: Runtime>(
    app: AppHandle<R>,
    meeting_id: String,
    meeting_folder_path: String,
    language: Option<String>,
    model: Option<String>,
    provider: Option<String>,
    company_model: Option<String>,
    company_or_nothing: Option<bool>,
    identify_speakers: Option<bool>,
    speaker_count: Option<usize>,
    is_user_alone: Option<bool>,
    after_recording: Option<f64>,
) -> Result<RetranscriptionStarted, String> {
    let speakers = identify_speakers.unwrap_or(false).then(|| SpeakerRequest {
        count: speaker_count.filter(|count| (1..=20).contains(count)),
        is_user_alone: is_user_alone.unwrap_or(true),
    });

    // Never another one than the user has agreed to
    let company = company_model.map(|id| cloud::Model::find(&id).ok_or_else(|| format!("There is no voice model {}.", id))).transpose()?;
    let company = company.map(|model| ByCompany { model, or_nothing: company_or_nothing.unwrap_or(false) });

    // Check if retranscription is already in progress (guard will be acquired in start_retranscription)
    if RETRANSCRIPTION_IN_PROGRESS.load(Ordering::SeqCst) {
        return Err("Retranscription already in progress".to_string());
    }

    // Clone values for the spawned task
    let meeting_id_clone = meeting_id.clone();

    // Spawn the retranscription in a background task
    tauri::async_runtime::spawn(async move {
        let result = start_retranscription(
            app,
            meeting_id_clone,
            meeting_folder_path,
            language,
            model,
            provider,
            company,
            speakers,
            // The speakers are looked for in the whole meeting
            after_recording.map(|from| if speakers.is_some() { 0.0 } else { from }),
        )
        .await;

        // Errors are already emitted as events in start_retranscription
        // so we just log here for debugging
        if let Err(e) = result {
            error!("Retranscription failed: {}", e);
        }
    });

    Ok(RetranscriptionStarted {
        meeting_id,
        message: "Retranscription started".to_string(),
    })
}

/// Whether the recording of a call has the user and the others apart
#[tauri::command]
pub async fn has_separate_tracks(meeting_folder_path: String) -> bool {
    let folder = PathBuf::from(meeting_folder_path);
    let has_tracks = move || !is_imported(&folder) && find_audio_file(&folder).is_ok_and(|file| tracks::are_in(&file));
    tokio::task::spawn_blocking(has_tracks).await.unwrap_or(false)
}

#[tauri::command]
pub async fn cancel_retranscription_command() -> Result<(), String> {
    if !is_retranscription_in_progress() {
        return Err("No retranscription in progress".to_string());
    }
    cancel_retranscription();
    Ok(())
}

#[tauri::command]
pub async fn is_retranscription_in_progress_command() -> bool {
    is_retranscription_in_progress()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::person::PeopleRepository;
    use crate::database::repositories::speaker::{Reply, Seen, Who};
    use crate::database::repositories::voice::made_up::{add_answers, add_names, add_people, add_voice, answers, like, one, say_who};
    use crate::database::repositories::voice::VoicesRepository;
    use crate::voices::promise;
    use crate::voices::recognition::made_up::{record, MadeUp};

    #[test]
    fn test_create_transcript_segments_empty() {
        let transcripts: Vec<(String, f64, f64)> = vec![];
        let segments = create_transcript_segments(&transcripts);
        assert!(segments.is_empty());
    }

    #[test]
    fn test_create_transcript_segments_single() {
        let transcripts = vec![
            ("Hello world".to_string(), 0.0, 1500.0), // 0-1.5 seconds
        ];
        let segments = create_transcript_segments(&transcripts);

        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].text, "Hello world");
        assert_eq!(segments[0].audio_start_time, Some(0.0));
        assert_eq!(segments[0].audio_end_time, Some(1.5));
        assert_eq!(segments[0].duration, Some(1.5));
    }

    #[test]
    fn test_create_transcript_segments_multiple() {
        let transcripts = vec![
            ("First segment".to_string(), 0.0, 2000.0),      // 0-2 seconds
            ("Second segment".to_string(), 3000.0, 5000.0),  // 3-5 seconds
            ("Third segment".to_string(), 6500.0, 8000.0),   // 6.5-8 seconds
        ];
        let segments = create_transcript_segments(&transcripts);

        assert_eq!(segments.len(), 3);

        // First segment
        assert_eq!(segments[0].text, "First segment");
        assert_eq!(segments[0].audio_start_time, Some(0.0));
        assert_eq!(segments[0].audio_end_time, Some(2.0));
        assert_eq!(segments[0].duration, Some(2.0));

        // Second segment
        assert_eq!(segments[1].text, "Second segment");
        assert_eq!(segments[1].audio_start_time, Some(3.0));
        assert_eq!(segments[1].audio_end_time, Some(5.0));
        assert_eq!(segments[1].duration, Some(2.0));

        // Third segment
        assert_eq!(segments[2].text, "Third segment");
        assert_eq!(segments[2].audio_start_time, Some(6.5));
        assert_eq!(segments[2].audio_end_time, Some(8.0));
        assert_eq!(segments[2].duration, Some(1.5));
    }

    #[test]
    fn test_create_transcript_segments_trims_whitespace() {
        let transcripts = vec![
            ("  Hello with spaces  ".to_string(), 0.0, 1000.0),
        ];
        let segments = create_transcript_segments(&transcripts);

        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].text, "Hello with spaces");
    }

    #[test]
    fn test_create_transcript_segments_generates_unique_ids() {
        let transcripts = vec![
            ("Segment one".to_string(), 0.0, 1000.0),
            ("Segment two".to_string(), 1000.0, 2000.0),
        ];
        let segments = create_transcript_segments(&transcripts);

        assert_eq!(segments.len(), 2);
        assert_ne!(segments[0].id, segments[1].id);
        assert!(segments[0].id.starts_with("transcript-"));
        assert!(segments[1].id.starts_with("transcript-"));
    }

    #[test]
    fn test_cancellation_flag() {
        // Reset flag to known state
        RETRANSCRIPTION_CANCELLED.store(false, Ordering::SeqCst);
        RETRANSCRIPTION_IN_PROGRESS.store(false, Ordering::SeqCst);

        assert!(!is_retranscription_in_progress());

        // Test cancellation
        cancel_retranscription();
        assert!(RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst));

        // Reset for other tests
        RETRANSCRIPTION_CANCELLED.store(false, Ordering::SeqCst);
    }

    #[test]
    fn a_company_that_fails_leaves_the_text_alone_if_nobody_else_is_to_write_it() {
        let fail = |or_nothing, is_cancelled| {
            let company = ByCompany { model: cloud::MODELS[0], or_nothing };
            company.note_of(anyhow!("Deepgram was not reached."), is_cancelled).map_err(|e| e.to_string())
        };
        let reason = "Deepgram was not reached.".to_string();
        assert_eq!(fail(false, false), Ok(reason.clone()));
        for (or_nothing, is_cancelled) in [(true, false), (false, true), (true, true)] {
            assert_eq!(fail(or_nothing, is_cancelled), Err(reason.clone()));
        }
    }

    #[test]
    fn test_find_audio_file_common_candidates() {
        let dir = tempfile::tempdir().unwrap();

        // No audio file → error
        assert!(find_audio_file(dir.path()).is_err());

        // Create audio.mp4 — should be found first
        std::fs::write(dir.path().join("audio.mp4"), b"fake").unwrap();
        let found = find_audio_file(dir.path()).unwrap();
        assert_eq!(found.file_name().unwrap(), "audio.mp4");
    }

    #[test]
    fn a_meeting_whose_sound_is_in_parts_says_so() {
        use crate::audio::checkpoints::{made_up::record, settle, IN_PARTS};
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(why_in_use(dir.path()), "A new part is being added to this meeting");
        record(dir.path(), 1);
        // With or without a half-written recording of an older version
        for is_half_written in [false, true] {
            if is_half_written {
                std::fs::write(dir.path().join("audio.mp4"), b"fake").unwrap();
            }
            assert_eq!(find_audio_file(dir.path()).unwrap_err().to_string(), IN_PARTS);
            assert_eq!([why_in_use(dir.path()), speaker_sound::why_no_sound(dir.path())], [IN_PARTS; 2]);
        }
        settle(dir.path(), true).unwrap();
        assert_eq!(find_audio_file(dir.path()).unwrap(), dir.path().join("audio.mp4"));
        std::fs::remove_file(dir.path().join("audio.mp4")).unwrap();
        assert_eq!(speaker_sound::why_no_sound(dir.path()), speaker_sound::NO_RECORDING);
    }

    #[test]
    fn test_find_audio_file_non_mp4_extensions() {
        let dir = tempfile::tempdir().unwrap();

        // Create audio.wav (imported as .wav, not .mp4)
        std::fs::write(dir.path().join("audio.wav"), b"fake").unwrap();
        let found = find_audio_file(dir.path()).unwrap();
        assert_eq!(found.file_name().unwrap(), "audio.wav");
    }

    #[test]
    fn test_find_audio_file_fallback_scan() {
        let dir = tempfile::tempdir().unwrap();

        // Create a file with an audio extension but non-standard name
        std::fs::write(dir.path().join("my_recording.flac"), b"fake").unwrap();
        // Also add a non-audio file that should be ignored
        std::fs::write(dir.path().join("notes.txt"), b"text").unwrap();

        let found = find_audio_file(dir.path()).unwrap();
        assert_eq!(found.file_name().unwrap(), "my_recording.flac");
    }

    #[test]
    fn test_find_audio_file_priority_order() {
        let dir = tempfile::tempdir().unwrap();

        // Create both audio.m4a and audio.mp4 — mp4 should win (listed first in candidates)
        std::fs::write(dir.path().join("audio.m4a"), b"fake").unwrap();
        std::fs::write(dir.path().join("audio.mp4"), b"fake").unwrap();
        let found = find_audio_file(dir.path()).unwrap();
        assert_eq!(found.file_name().unwrap(), "audio.mp4");
    }

    #[test]
    fn test_find_audio_file_empty_folder() {
        let dir = tempfile::tempdir().unwrap();
        let result = find_audio_file(dir.path());
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("No audio file found"));
    }

    #[test]
    fn test_find_audio_file_nonexistent_folder() {
        let result = find_audio_file(Path::new("/nonexistent/path/12345"));
        assert!(result.is_err());
    }

    #[test]
    fn test_audio_extensions_constant() {
        // Verify all expected formats are covered
        assert!(AUDIO_EXTENSIONS.contains(&"mp4"));
        assert!(AUDIO_EXTENSIONS.contains(&"m4a"));
        assert!(AUDIO_EXTENSIONS.contains(&"wav"));
        assert!(AUDIO_EXTENSIONS.contains(&"mp3"));
        assert!(AUDIO_EXTENSIONS.contains(&"flac"));
        assert!(AUDIO_EXTENSIONS.contains(&"ogg"));
        assert!(AUDIO_EXTENSIONS.contains(&"aac"));
        // FFmpeg-backed formats
        assert!(AUDIO_EXTENSIONS.contains(&"mkv"));
        assert!(AUDIO_EXTENSIONS.contains(&"webm"));
        assert!(AUDIO_EXTENSIONS.contains(&"wma"));
        // Non-audio formats
        assert!(!AUDIO_EXTENSIONS.contains(&"txt"));
        assert!(!AUDIO_EXTENSIONS.contains(&"pdf"));
    }

    /// `seconds` of a sound whose samples all have this value
    fn part(start_s: f64, seconds: f64, value: f32, turns: &Arc<[Turn]>) -> Part {
        let samples = vec![value; (seconds * 16_000.0) as usize];
        let (start_timestamp_ms, end_timestamp_ms) = (start_s * 1000.0, (start_s + seconds) * 1000.0);
        Part { speech: SpeechSegment { samples, start_timestamp_ms, end_timestamp_ms, confidence: 0.9 }, turns: turns.clone() }
    }

    fn turns(turns: &[(f64, f64, &str)]) -> Arc<[Turn]> {
        turns.iter().map(|&(start_s, end_s, key)| Turn { start_s, end_s, key: key.into() }).collect()
    }

    fn word(text: &str, start: f32, end: f32) -> tinyasr::Word {
        tinyasr::Word { text: text.into(), start, end, join: false }
    }

    fn told(texts: &[TranscribedText]) -> Vec<(&str, f64, &str)> {
        texts.iter().map(|text| (text.speaker.as_deref().unwrap_or_default(), text.start_ms, text.text.as_str())).collect()
    }

    /// The user from 20 to 24 seconds, while one of two others speaks from 18 to 26
    fn talked_over() -> Vec<Part> {
        let (user, others) = (turns(&[(0.0, f64::INFINITY, USER)]), turns(&[(10.0, 14.0, "spk_0"), (18.0, 22.0, "spk_0"), (22.0, 26.0, "spk_1")]));
        vec![part(10.0, 4.0, 0.1, &others), part(18.0, 8.0, 0.2, &others), part(20.0, 4.0, 0.3, &user)]
    }

    #[tokio::test]
    async fn the_words_of_a_company_go_back_to_who_said_them() {
        let nova = cloud::Model::find("deepgram/nova-3").unwrap();
        // All at once, with half a second between the parts
        let pieces = pieces_of(talked_over(), cloud::LONGEST_PIECE, usize::MAX);
        assert_eq!(pieces.iter().map(|piece| piece.samples.len()).collect::<Vec<_>>(), [17 * 16_000]);
        assert_eq!(pieces[0].parts.iter().map(|part| part.begins).collect::<Vec<_>>(), [0.0, 4.5, 13.0]);
        assert_eq!([4.2, 5.0, 12.8, 14.0].map(|second| pieces[0].samples[(second * 16_000.0) as usize]), [0.0, 0.2, 0.0, 0.3]);
        let words = [word("Hello.", 1.0, 2.0), word("Who", 5.5, 6.0), word("comes?", 6.0, 7.0), word("Anna.", 9.5, 10.0), word("Me", 13.0, 13.5), word("too.", 14.0, 14.5)];
        let texts = write_down(nova, &pieces, |_| async { Ok(words.to_vec()) }).await.unwrap();
        assert_eq!(told(&texts), [("spk_0", 11_000.0, "Hello."), ("spk_0", 19_000.0, "Who comes?"), ("spk_1", 23_000.0, "Anna."), (USER, 20_000.0, "Me too.")]);

        // This one tells no times. So it gets every remark alone.
        let pieces = pieces_of(cut_at_changes(talked_over()), 0, 0);
        assert_eq!(pieces.iter().map(|piece| piece.samples.len() / 16_000).collect::<Vec<_>>(), [4, 4, 4, 4]);
        let model = cloud::Model::find("openai/gpt-transcribe").unwrap();
        let texts = write_down(model, &pieces, |i| async move { Ok(vec![word(["One.", "Two.", "Three.", ""][i], 0.0, 4.0)]) }).await.unwrap();
        assert_eq!(told(&texts), [("spk_0", 10_000.0, "One."), ("spk_0", 18_000.0, "Two."), ("spk_1", 22_000.0, "Three.")]);
    }

    #[tokio::test]
    async fn a_company_writes_everything_or_nothing() {
        let groq = cloud::Model::find("groq/whisper-large-v3").unwrap();
        let pieces = pieces_of(talked_over(), 9 * 16_000, usize::MAX);
        assert_eq!(pieces.len(), 3);
        let failing = |i: usize| async move { if i == 2 { Err("Groq was not reached.".to_string()) } else { Ok(vec![word("Hello.", 1.0, 2.0)]) } };
        assert_eq!(write_down(groq, &pieces, failing).await.err().unwrap().to_string(), "Groq was not reached.");
        // A transcript is not replaced with nothing
        for words in [vec![], vec![word("Thank you for watching!", 1.0, 2.0)]] {
            let error = write_down(groq, &pieces, |_| async { Ok(words.clone()) }).await.err().unwrap();
            assert_eq!(error.to_string(), "Groq has heard no words.");
        }
    }

    #[test]
    fn short_parts_are_written_down_together_and_long_ones_alone() {
        let nobody = turns(&[]);
        let parts = [(0.0, 2.0), (5.0, 7.0), (20.0, 8.0), (30.0, 1.0), (40.0, 7.0), (50.0, 24.0)];
        let parts = parts.iter().map(|&(start, seconds)| part(start, seconds, 0.1, &nobody)).collect();
        let pieces = pieces_of(parts, MAX_SEGMENT_SAMPLES, 6 * 16_000);
        assert_eq!(pieces.iter().map(|piece| piece.parts.iter().map(|part| part.start_ms / 1000.0).collect()).collect::<Vec<Vec<_>>>(), [vec![0.0, 5.0], vec![20.0, 30.0], vec![40.0], vec![50.0]]);
    }

    #[test]
    fn a_word_goes_to_the_part_that_it_begins() {
        let parts = vec![part(10.0, 2.0, 0.1, &turns(&[])), part(20.0, 2.0, 0.1, &turns(&[]))];
        let piece = &pieces_of(parts, MAX_SEGMENT_SAMPLES, usize::MAX)[0];
        // The model tells "When" in the pause between them, which ends at 2.5
        let words = [word("Agreed.", 0.5, 1.0), word("When", 2.3, 2.34), word("is", 2.9, 3.0), word("it?", 3.0, 3.2)];
        assert_eq!(told(&texts_of(piece, &words)), [("", 10_500.0, "Agreed."), ("", 20_000.0, "When is it?")]);
        // It tells the end of "Agreed." in the next part, of which it has heard nothing
        let texts = texts_by_part(piece, &[word("Agreed.", 1.5, 4.4)]);
        assert_eq!(texts.iter().map(|texts| told(texts)).collect::<Vec<_>>(), [vec![("", 11_500.0, "Agreed.")], vec![]]);
        assert_eq!(texts[0][0].end_ms, 12_000.0);
        let second = piece.only(1);
        assert_eq!((second.samples.len(), second.parts[0].begins, second.parts[0].start_ms), (32_000, 0.0, 20_000.0));
    }

    #[tokio::test]
    async fn a_part_that_is_lost_between_others_is_heard_alone() {
        let parts = [(10.0, 0.1), (20.0, 0.2), (30.0, 0.3)].map(|(start, loudness)| part(start, 2.0, loudness, &turns(&[]))).to_vec();
        let piece = &pieces_of(parts, MAX_SEGMENT_SAMPLES, usize::MAX)[0];
        let hear = |samples: Vec<f32>| async move {
            Ok::<_, String>(match (samples.len(), samples[0]) {
                (32_000, first) if first == 0.2 => vec![word("Never", 0.25, 0.6), word("mind.", 0.6, 1.0)],
                // Not better alone
                (32_000, first) if first == 0.3 => vec![word("Yas.", 0.5, 1.0)],
                (32_000, _) => vec![],
                _ => vec![word("Hello.", 0.5, 1.0), word("Yes.", 5.5, 6.0)],
            })
        };
        let texts = hear_piece(piece, hear).await.unwrap();
        assert_eq!(told(&texts), [("", 10_500.0, "Hello."), ("", 20_250.0, "Never mind."), ("", 30_500.0, "Yes.")]);
    }

    #[test]
    fn a_line_ends_after_a_sentence_with_a_pause() {
        let words = [word("Yes.", 0.0, 0.5), word("I", 0.7, 0.8), word("do.", 0.8, 1.0), word("And", 1.6, 1.8), word("you", 2.6, 2.8), word("too?", 2.8, 3.0)];
        assert_eq!(told(&remarks_of(&words, 5000.0, &[])).iter().map(|line| line.2).collect::<Vec<_>>(), ["Yes. I do.", "And you too?"]);
        assert!(remarks_of(&[], 0.0, &[]).is_empty());
    }

    fn line(text: &str, start_s: f64) -> TranscribedText {
        TranscribedText { text: text.into(), start_ms: start_s * 1000.0, end_ms: start_s * 1000.0 + 900.0, speaker: None }
    }

    #[test]
    fn a_text_is_not_replaced_by_an_emptier_one() {
        let old = [line("Да, хорошо.", 1.0), line("Мы всё проверили!", 3.0)];
        assert!(has_less(&[line("Мы всё проверили!", 3.0)], &old) && has_less(&[], &old));
        assert!(!has_less(&[line("Да хорошо, мы все проверили", 1.0)], &old) && !has_less(&[line("Да.", 1.0)], &[]));
        // Another spelling is not a loss
        assert!(!has_less(&[line("Да, хорошо. Мы всё проверил.", 1.0)], &old));
    }

    #[test]
    fn the_old_lines_can_get_the_new_speakers() {
        let user = part(4.0, 2.0, 0.1, &turns(&[])).speech;
        let who = with_user(turns(&[(0.0, 3.0, "spk_0"), (7.0, 9.0, "spk_1")]).to_vec(), &[user]);
        let speaker = |start: f64| assign::speaker_at(start, start + 0.9, &who);
        assert_eq!([speaker(1.0), speaker(4.5), speaker(7.5)], [Some("spk_0"), Some(USER), Some("spk_1")]);
    }

    #[tokio::test]
    async fn the_first_part_of_a_continued_meeting_keeps_its_lines_and_names() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('m', '', '', '')").execute(&pool).await.unwrap();
        // Anna says only "Yes", while Boris speaks
        let lines = [("Yes.", 5.0, 6.0, Some("spk_0")), ("We have a plan.", 1.0, 20.0, Some("spk_1")), ("Live.", 91.0, 92.0, None)];
        for (text, start, end, speaker) in lines {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, 'm', ?, '', ?, ?, 1.0, ?)")
                .bind(text).bind(text).bind(start).bind(end).bind(speaker).execute(&pool).await.unwrap();
        }
        for (key, name) in [("spk_0", "Anna"), ("spk_1", "Boris")] {
            let _ = say_who(&pool, "m", key, &Who::Name { name: name.into() }).await.unwrap();
        }
        let mut connection = pool.acquire().await.unwrap();
        save(&mut connection, vec![line("The whole recording.", 90.5)], None, 90.0).await.unwrap();
        drop(connection);
        assert_eq!(all_segments(&pool, "m").await.unwrap().iter().map(|line| line.text.as_str()).collect::<Vec<_>>(), ["We have a plan.", "Yes.", "The whole recording."]);
        let names: Vec<_> = SpeakersRepository::list(&pool, "m").await.unwrap().into_iter().map(|speaker| speaker.name).collect();
        assert_eq!(names, [Some("Boris".to_string()), Some("Anna".to_string())]);
    }

    /// A meeting with these lines: who speaks, and from when to when
    async fn meeting(lines: &[(Option<&str>, f64, f64)], names: &[(&str, &str)]) -> sqlx::SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        add_meeting(&pool, lines, names).await;
        pool
    }

    /// To a new database
    async fn add_meeting(pool: &sqlx::SqlitePool, lines: &[(Option<&str>, f64, f64)], names: &[(&str, &str)]) {
        sqlx::migrate!("./migrations").run(pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('m', '', '', '')").execute(pool).await.unwrap();
        for (index, (speaker, start, end)) in lines.iter().enumerate() {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, 'm', 'Old', '', ?, ?, 1.0, ?)")
                .bind(index.to_string()).bind(start).bind(end).bind(speaker).execute(pool).await.unwrap();
        }
        for (key, name) in names {
            let _ = say_who(pool, "m", key, &Who::Name { name: name.to_string() }).await.unwrap();
        }
    }

    fn sound(times: &[(f64, f64)]) -> Vec<SpeechSegment> {
        times.iter().map(|(start, end)| part(*start, end - start, 0.1, &turns(&[])).speech).collect()
    }

    /// A word in every half a second of these parts, in lines
    fn words_in(parts: &[Part]) -> Vec<TranscribedText> {
        let texts = |Part { speech, turns }: &Part| {
            let words: Vec<_> = (0..speech.samples.len() / 8000).map(|i| word("New", i as f32 / 2.0, (i + 1) as f32 / 2.0)).collect();
            remarks_of(&words, speech.start_timestamp_ms, turns)
        };
        parts.iter().flat_map(texts).collect()
    }

    /// The meeting `m` gets this text, and no voice is compared
    async fn save(connection: &mut sqlx::SqliteConnection, texts: Vec<TranscribedText>, speakers: Option<SpeakerRequest>, from: f64) -> Result<()> {
        save_lines(connection, "m", &NewLines::of(texts, speakers), Voices::new(), speakers, from).await
    }

    /// The meeting is transcribed again and saved, and nobody looks for speakers. The times are those of the whole recording.
    async fn write_again(pool: &sqlx::SqlitePool, times: &[(f64, f64)], from: f64) {
        let old_lines = lines_before(pool, "m", from).await.unwrap();
        let times: Vec<_> = times.iter().map(|(start, end)| (start - from, end - from)).collect();
        let mut texts = words_in(&parts_with_old_speakers(Vec::new(), sound(&times), old_lines));
        texts.iter_mut().for_each(|text| text.shift(from));
        save(&mut *pool.acquire().await.unwrap(), texts, None, from).await.unwrap();
    }

    async fn all_segments(pool: &sqlx::SqlitePool, meeting_id: &str) -> Result<Vec<TranscriptSegment>> {
        let lines: Vec<(String, String, String, Option<f64>, Option<f64>, Option<f64>, Option<String>)> = sqlx::query_as(
            "SELECT id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time",
        )
        .bind(meeting_id)
        .fetch_all(pool)
        .await?;
        let segment = |(id, text, timestamp, audio_start_time, audio_end_time, duration, speaker)| TranscriptSegment {
            id, text, timestamp, audio_start_time, audio_end_time, duration, speaker,
        };
        Ok(lines.into_iter().map(segment).collect())
    }

    /// Who speaks from which second on, in the whole meeting
    async fn speakers_of_lines(pool: &sqlx::SqlitePool) -> Vec<(f64, String)> {
        let lines = all_segments(pool, "m").await.unwrap();
        lines.into_iter().map(|line| (line.audio_start_time.unwrap(), line.speaker.unwrap_or("nobody".to_string()))).collect()
    }

    fn lines(lines: &[(f64, &str)]) -> Vec<(f64, String)> {
        lines.iter().map(|(start, speaker)| (*start, speaker.to_string())).collect()
    }

    async fn rows(pool: &sqlx::SqlitePool) -> Vec<(String, String, Option<String>)> {
        sqlx::query_as("SELECT speaker_key, display_name, person_id FROM meeting_speakers ORDER BY speaker_key").fetch_all(pool).await.unwrap()
    }

    #[tokio::test]
    async fn without_looking_for_speakers_the_old_ones_stay() {
        // Not in the order of the keys, and "You" stays like every other name
        let old = [(Some("spk_1"), 1.0, 4.0), (Some("spk_0"), 5.0, 9.0), (Some("spk_2"), 11.0, 14.0)];
        let pool = meeting(&old, &[("spk_0", "Boris"), ("spk_1", "Anna"), ("spk_2", "You")]).await;
        let before = rows(&pool).await;
        assert!(before[0].2.is_some() && before[1].2.is_some());
        write_again(&pool, &[(1.25, 3.75), (5.0, 8.5), (11.0, 13.0), (30.0, 31.0)], 0.0).await;
        assert_eq!(speakers_of_lines(&pool).await, lines(&[(1.25, "spk_1"), (5.0, "spk_0"), (11.0, "spk_2"), (30.0, "nobody")]));
        assert_eq!(rows(&pool).await, before);

        // The file in the folder of the recording has them too, but nothing of the people
        let dir = tempfile::tempdir().unwrap();
        sqlx::query("UPDATE meetings SET folder_path = ?1, created_at = ?2, updated_at = ?2").bind(dir.path().to_str()).bind(chrono::Utc::now()).execute(&pool).await.unwrap();
        update_transcripts_json(&pool, "m").await.unwrap();
        let file = std::fs::read_to_string(dir.path().join("transcripts.json")).unwrap();
        let json: serde_json::Value = serde_json::from_str(&file).unwrap();
        let names: Vec<_> = json["segments"].as_array().unwrap().iter().map(|line| line["speaker"].as_str()).collect();
        assert_eq!(names, [Some("Anna"), Some("Boris"), Some("You"), None]);
        assert!(!file.contains("person"));
    }

    #[tokio::test]
    async fn after_looking_for_speakers_the_names_go_on() {
        let old = [(Some("spk_0"), 1.0, 4.0), (Some("spk_1"), 5.0, 9.0)];
        let said = |speaker: &str, start_s: f64| TranscribedText { speaker: Some(speaker.into()), end_ms: start_s * 1000.0 + 3000.0, ..line("New", start_s) };
        for (is_user_alone, user) in [(true, "You"), (false, "Anna")] {
            let pool = meeting(&old, &[("spk_0", "You"), ("spk_1", "Anna")]).await;
            let person = rows(&pool).await[1].2.clone();
            // The voices have other numbers now, and the keys are in the order of the lines
            let texts = if is_user_alone { vec![said(USER, 1.0), said("spk_4", 5.0)] } else { vec![said("spk_1", 1.0), said("spk_0", 5.0)] };
            let speakers = Some(SpeakerRequest { count: None, is_user_alone });
            save(&mut *pool.acquire().await.unwrap(), texts, speakers, 0.0).await.unwrap();
            assert_eq!(speakers_of_lines(&pool).await, lines(&[(1.0, "spk_0"), (5.0, "spk_1")]));
            let rows = rows(&pool).await;
            // Several people were at the microphone, so nobody is "You"
            assert_eq!(rows.first().map(|row| row.1.as_str()), Some(user));
            assert_eq!(rows.last(), Some(&("spk_1".to_string(), "Anna".to_string(), person)));
        }
    }

    #[tokio::test]
    async fn a_task_never_gets_to_somebody_else_with_a_new_text() {
        use crate::database::repositories::task::made_up::{owners, put_task};
        let old = [(Some("spk_1"), 1.0, 4.0), (Some("spk_0"), 5.0, 9.0), (Some("spk_2"), 11.0, 14.0)];
        let pool = meeting(&old, &[("spk_0", "Boris"), ("spk_1", "Anna")]).await;
        for (id, key) in [("a", "spk_1"), ("b", "spk_0"), ("c", "spk_2")] {
            put_task(&pool, id, "m", key).await;
        }
        let people = rows(&pool).await;
        let [boris, anna] = [&people[0], &people[1]].map(|(_, name, person)| format!("{name} ({})", person.as_ref().unwrap()));
        // Nobody looks for speakers, so a key means the same one. The third one has no line any more
        write_again(&pool, &[(1.25, 3.75), (5.0, 8.5)], 0.0).await;
        assert_eq!(owners(&pool).await, [format!("a spk_1 {anna}"), format!("b spk_0 {boris}"), "c Speaker 3".into()]);

        let said = |speaker: &str, start_s: f64| TranscribedText { speaker: Some(speaker.into()), end_ms: start_s * 1000.0 + 3000.0, ..line("New", start_s) };
        save(&mut *pool.acquire().await.unwrap(), vec![said("spk_0", 1.0), said("spk_1", 5.0)], ALONE, 0.0).await.unwrap();
        // Both have the number of the other one now
        assert_eq!(rows(&pool).await.into_iter().map(|row| row.1).collect::<Vec<_>>(), ["Anna", "Boris"]);
        assert_eq!(owners(&pool).await, [format!("a {anna}"), format!("b {boris}"), "c Speaker 3".into()]);
    }

    #[test]
    fn a_word_that_was_told_too_early_is_not_there_twice() {
        let new = [line("Yes, I think so.", 10.0), line("Good.", 40.0)];
        let lost = vec![line("Yes.", 9.0), line("Yes.", 30.0), line("Good", 38.5), line("Goodbye", 40.0), line("...", 41.0)];
        let left: Vec<_> = without_known(lost, &new).into_iter().map(|line| (line.text, line.start_ms)).collect();
        assert_eq!(left, [("Yes.".to_string(), 30_000.0), ("Goodbye".to_string(), 40_000.0)]);
    }

    #[tokio::test]
    async fn what_was_said_in_a_lost_part_of_the_sound_stays() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        // The first part has lost its end at 10 s, and goes on at 20 s. The end of the second one is lost too.
        let lines = [(Some("spk_0"), 1.0, 4.0), (Some("spk_1"), 8.0, 11.0), (Some("spk_1"), 12.0, 15.0), (None, 16.0, 19.0), (Some("spk_0"), 21.0, 24.0), (Some("spk_0"), 31.0, 34.0)];
        add_meeting(&pool, &lines, &[("spk_0", "Anna")]).await;
        // A line without an end that is heard, and one that is not
        sqlx::query("UPDATE transcripts SET audio_end_time = NULL WHERE audio_start_time IN (16.0, 21.0)").execute(&pool).await.unwrap();
        let sound: Vec<f32> = (0..30 * 16_000).map(|i| if (10 * 16_000..20 * 16_000).contains(&i) { 0.0 } else { (i as f32 * 0.05).sin() * 0.01 }).collect();
        let folder = tempfile::tempdir().unwrap();
        let lost = |from: f64, is_search: bool| {
            let (pool, folder, sound) = (pool.clone(), folder.path().to_path_buf(), &sound[(from * 16_000.0) as usize..]);
            async move {
                let lines = lines_without_sound(&pool, "m", &folder, sound, from, is_search).await.unwrap();
                lines.into_iter().map(|line| (line.start_ms / 1000.0, line.speaker)).collect::<Vec<_>>()
            }
        };
        let speaker = |key: &str| Some(key.to_string());
        let created = |at: &'static str| sqlx::query("UPDATE meetings SET created_at = ?1, updated_at = ?1").bind(at).execute(&pool);
        // The times of an old meeting can be behind its sound
        created("2026-12-20T10:00:00+00:00").await.unwrap();
        assert_eq!(lost(0.0, false).await, []);
        created("2026-12-31T10:00:00+00:00").await.unwrap();
        assert_eq!(lost(0.0, false).await, [(12.0, speaker("spk_1")), (16.0, None), (31.0, speaker("spk_0"))]);
        assert_eq!(lost(0.0, true).await, [(12.0, None), (16.0, None), (31.0, None)]);
        assert_eq!(lost(20.0, false).await, [(31.0, speaker("spk_0"))]);
    }

    #[tokio::test]
    async fn what_changes_while_the_new_lines_wait_is_in_them() {
        let dir = tempfile::tempdir().unwrap();
        // Two connections, and whoever comes second waits for the first one
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("test.sqlite")).create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal).busy_timeout(std::time::Duration::from_secs(120));
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(2).connect_with(options).await.unwrap();
        add_meeting(&pool, &[(Some("spk_0"), 1.0, 4.0), (Some("spk_1"), 5.0, 8.0), (Some("spk_2"), 9.0, 12.0)], &[("spk_0", "Ana"), ("spk_1", "Boris")]).await;

        let mut other = pool.begin().await.unwrap();
        // Ana and Anna are put together, Boris is deleted from the people, and the third speaker gets a name
        for change in [
            "INSERT INTO people (id, name, created_at, updated_at) VALUES ('a', 'Anna', '', '')",
            "UPDATE meeting_speakers SET person_id = 'a', display_name = 'Anna' WHERE speaker_key = 'spk_0'",
            "DELETE FROM people WHERE id <> 'a'",
            "INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES ('m', 'spk_2', 'Carol')",
        ] {
            sqlx::query(change).execute(&mut *other).await.unwrap();
        }
        let waiting = pool.clone();
        let saving = tokio::spawn(async move {
            let texts = [("spk_4", 1.0), ("spk_1", 5.0), ("spk_0", 9.0)];
            let texts = texts.map(|(speaker, start_s)| TranscribedText { speaker: Some(speaker.into()), end_ms: start_s * 1000.0 + 3000.0, ..line("New", start_s) });
            let speakers = Some(SpeakerRequest { count: None, is_user_alone: true });
            save(&mut *waiting.acquire().await.unwrap(), texts.into(), speakers, 0.0).await
        });
        // Long enough to read something too early. If it is not, the test sees less, but never fails without a reason
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(!saving.is_finished());
        other.commit().await.unwrap();
        saving.await.unwrap().unwrap();
        let expected = [("spk_0", "Anna", Some("a")), ("spk_1", "Boris", None), ("spk_2", "Carol", None)];
        assert_eq!(rows(&pool).await, expected.map(|(key, name, person)| (key.to_string(), name.to_string(), person.map(str::to_string))));
        assert_eq!(speakers_of_lines(&pool).await, lines(&[(1.0, "spk_0"), (5.0, "spk_1"), (9.0, "spk_2")]));
    }

    const ALONE: Option<SpeakerRequest> = Some(SpeakerRequest { count: None, is_user_alone: true });

    /// The meeting `m`, in which three people speak. Tandem knows the voices of Anna and Boris, but not that of Vera. The names
    /// are those of the user, and `said` are the answers about voices.
    async fn known(names: &[(&str, &str)], said: &[&str]) -> sqlx::SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        add_known(&pool, names, said).await;
        pool
    }

    /// To a new database
    async fn add_known(pool: &sqlx::SqlitePool, names: &[(&str, &str)], said: &[&str]) {
        add_meeting(pool, &[(Some("spk_0"), 0.0, 10.0), (Some("spk_1"), 10.0, 20.0), (Some("spk_2"), 20.0, 30.0)], &[]).await;
        sqlx::query("UPDATE meetings SET created_at = ?1, updated_at = ?1").bind(chrono::Utc::now()).execute(pool).await.unwrap();
        add_people(pool, &["anna", "boris", "vera"]).await;
        add_voice(pool, "a", "anna", "m", &one(0)).await;
        add_voice(pool, "b", "boris", "m", &one(1)).await;
        add_names(pool, "m", names).await;
        add_answers(pool, said).await;
    }

    /// A new search has found the same three, with other numbers. The first one can be the user of a call.
    fn found(has_user: bool) -> Vec<TranscribedText> {
        let speakers = [(if has_user { USER } else { "spk_2" }, 0.0), ("spk_0", 10.0), ("spk_1", 20.0)];
        speakers.map(|(speaker, start_s)| TranscribedText { speaker: Some(speaker.into()), end_ms: start_s * 1000.0 + 10_000.0, ..line("New", start_s) }).into()
    }

    /// Of the speakers 0, 1 and 2: how much their voices are like those of Anna and Boris. Nothing if there is no voice.
    fn voices(likeness: &[&[f32]]) -> Voices {
        let heard = likeness.iter().enumerate().filter(|(_, likeness)| !likeness.is_empty());
        heard.map(|(index, likeness)| (format!("spk_{index}"), like(likeness))).collect()
    }

    async fn save_with(pool: &sqlx::SqlitePool, has_user: bool, voices: Voices) -> Result<()> {
        save_text(pool, "m", &NewLines::of(found(has_user), ALONE), voices, ALONE, 0.0).await
    }

    /// What the speakers are called, and what is said about their voices
    async fn told_about(pool: &sqlx::SqlitePool) -> (Vec<String>, Vec<String>) {
        let labels = SpeakersRepository::list(pool, "m").await.unwrap().iter().map(|speaker| speaker.label()).collect();
        (labels, answers(pool).await)
    }

    fn texts(names: &[&str], said: &[&str]) -> (Vec<String>, Vec<String>) {
        let texts = |texts: &[&str]| texts.iter().map(|text| text.to_string()).collect();
        (texts(names), texts(said))
    }

    #[tokio::test]
    async fn known_people_have_their_names_as_soon_as_the_text_is_saved() {
        let pool = known(&[("spk_0", "vera")], &[]).await;
        let dir = tempfile::tempdir().unwrap();
        sqlx::query("UPDATE meetings SET folder_path = ?").bind(dir.path().to_str()).execute(&pool).await.unwrap();
        let result = RetranscriptionResult { meeting_id: "m".into(), segments_count: 3, duration_seconds: 30.0, language: None, note: None };
        let stages = Mutex::new(Vec::new());
        let tell = |stage: &str, _: u32, _: &str| stages.lock().unwrap().push(stage.to_string());
        // The first one sounds like Anna, but the user has said who that is
        let voices = voices(&[&[0.9], &[0.8], &[0.0, 0.65]]);
        save_transcripts(&pool, tell, dir.path(), &dir.path().join("audio.mp4"), &result, ALONE, NewLines::of(found(false), ALONE), voices, 0.0, true).await.unwrap();
        assert_eq!(told_about(&pool).await, texts(&["Vera", "Anna", "Speaker 3"], &["m spk_1 named anna", "m spk_2 ask boris"]));
        assert_eq!(*stages.lock().unwrap(), ["saving", "saving", "complete"]);
        let file = std::fs::read_to_string(dir.path().join("transcripts.json")).unwrap();
        let json: serde_json::Value = serde_json::from_str(&file).unwrap();
        let names: Vec<_> = json["segments"].as_array().unwrap().iter().map(|line| line["speaker"].as_str().unwrap()).collect();
        assert_eq!(names, ["Vera", "Anna", "Speaker 3"]);
        assert!(!file.contains("Boris"));
    }

    #[tokio::test]
    async fn the_files_of_a_new_text_tell_nothing_about_voices() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let (dir, data_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        promise::add_meeting(&pool, data_dir.path(), Some(dir.path())).await;
        let text = |i: usize| TranscribedText { speaker: Some(format!("spk_{i}")), end_ms: (i + 1) as f64 * 10_000.0, ..line("New", i as f64 * 10.0) };
        let lines = NewLines::of((0..4).map(text).collect(), ALONE);
        // The third one sounds like Boris too, and the fourth one like the one whom the user has refused
        let voices = [(1, 1), (2, 1), (3, 3)].map(|(speaker, voice)| (format!("spk_{speaker}"), promise::voice(voice)));
        let result = RetranscriptionResult { meeting_id: "known".into(), segments_count: 4, duration_seconds: 40.0, language: None, note: None };
        save_transcripts(&pool, |_, _, _| {}, dir.path(), &dir.path().join("audio.mp4"), &result, ALONE, lines, voices.into(), 0.0, true).await.unwrap();
        assert_eq!(answers(&pool).await, ["known spk_1 named boris", "known spk_2 ask boris", "known spk_3 refused rufus"]);
        for name in ["transcripts.json", "metadata.json"] {
            let file = std::fs::read_to_string(dir.path().join(name)).unwrap();
            assert_eq!(promise::told_in(&file), [""; 0], "{name}: {file}");
            // The question is about Boris, who is in the text once by his own name
            assert_eq!(file.matches("Boris").count(), if name == "transcripts.json" { 1 } else { 0 }, "{name}: {file}");
        }
        assert_eq!(promise::told_in_log(&[]), [""; 0]);
    }

    #[tokio::test]
    async fn the_user_of_a_call_is_named_only_if_it_is_sure() {
        let cases: [(&[&[f32]], &[&str], &[&str]); 5] = [
            (&[&[0.9]], &["Anna", "Speaker 2", "Speaker 3"], &["m spk_0 named anna user"]),
            (&[&[0.65]], &["You", "Speaker 2", "Speaker 3"], &[]),
            (&[&[0.1]], &["You", "Speaker 2", "Speaker 3"], &[]),
            // Somebody else is more like her
            (&[&[0.8], &[0.9]], &["You", "Anna", "Speaker 3"], &["m spk_1 named anna"]),
            (&[&[0.9], &[0.8]], &["Anna", "Speaker 2", "Speaker 3"], &["m spk_0 named anna user", "m spk_1 ask anna"]),
        ];
        for (likeness, names, said) in cases {
            // At the first search, and in a meeting whose user has a name of Tandem already
            for (names_before, before) in [(&[][..], &[][..]), (&[("spk_0", "anna")], &["m spk_0 named anna user"]), (&[("spk_0", "boris")], &["m spk_0 named boris user"])] {
                let pool = known(names_before, before).await;
                save_with(&pool, true, voices(likeness)).await.unwrap();
                assert_eq!(told_about(&pool).await, texts(names, said), "{likeness:?} {before:?}");
            }
            // Or is "You". Also if the sides of the call were not found this time
            for has_user in [true, false] {
                let pool = known(&[], &[]).await;
                SpeakersRepository::name_user(&mut *pool.acquire().await.unwrap(), "m", "spk_0").await.unwrap();
                save_with(&pool, has_user, voices(likeness)).await.unwrap();
                assert_eq!(told_about(&pool).await, texts(names, said), "{likeness:?} {has_user}");
            }
        }
        // A name of the user stays there too
        let pool = known(&[("spk_0", "vera")], &[]).await;
        save_with(&pool, true, voices(&[&[0.9]])).await.unwrap();
        assert_eq!(told_about(&pool).await, texts(&["Vera", "Speaker 2", "Speaker 3"], &[]));
    }

    #[tokio::test]
    async fn a_name_of_tandem_is_compared_anew() {
        let anna = [("spk_0", "anna")];
        let mark = ["m spk_0 named anna"];
        // The names and answers before, the voices now, and the names and answers after it
        let cases: [(&[(&str, &str)], &[&str], &[&[f32]], &[&str], &[&str]); 9] = [
            (&anna, &mark, &[&[0.9]], &["Anna", "Speaker 2", "Speaker 3"], &mark),
            (&anna, &mark, &[&[0.1, 0.9]], &["Boris", "Speaker 2", "Speaker 3"], &["m spk_0 named boris"]),
            (&anna, &mark, &[&[0.65]], &["Speaker 1", "Speaker 2", "Speaker 3"], &["m spk_0 ask anna"]),
            (&anna, &mark, &[&[0.1]], &["Speaker 1", "Speaker 2", "Speaker 3"], &[]),
            // Somebody else is more like her now
            (&anna, &mark, &[&[0.1], &[0.9]], &["Speaker 1", "Anna", "Speaker 3"], &["m spk_1 named anna"]),
            // There is no voice of this speaker, so Anna is still there
            (&anna, &mark, &[&[], &[0.9], &[0.7]], &["Anna", "Speaker 2", "Speaker 3"], &["m spk_0 named anna", "m spk_1 ask anna"]),
            // Nobody has a sample of Vera any more
            (&[("spk_0", "vera")], &["m spk_0 named vera"], &[&[0.9]], &["Vera", "Speaker 2", "Speaker 3"], &["m spk_0 named vera"]),
            // The user has confirmed it while the text was written
            (&anna, &[], &[&[0.1, 0.9], &[0.9]], &["Anna", "Speaker 2", "Speaker 3"], &["m spk_1 ask anna"]),
            // Nothing was compared
            (&anna, &["m spk_0 named anna user", "m spk_1 ask boris"], &[], &["Anna", "Speaker 2", "Speaker 3"], &["m spk_0 named anna user"]),
        ];
        for (names, said, likeness, names_after, said_after) in cases {
            let pool = known(names, said).await;
            save_with(&pool, false, voices(likeness)).await.unwrap();
            assert_eq!(told_about(&pool).await, texts(names_after, said_after), "{names:?} {said:?} {likeness:?}");
        }
    }

    /// Whether the user, who sees this line, can answer Tandem, name a speaker and put two together
    async fn can_say(pool: &sqlx::SqlitePool, line_id: &str) -> [bool; 3] {
        let seen = Seen { meeting_id: "m", line_id };
        [
            SpeakersRepository::answer(pool, seen, "spk_0", "anna", Reply::Yes).await.unwrap().is_some(),
            SpeakersRepository::name(pool, seen, "spk_1", &Who::Name { name: "Vera".into() }).await.unwrap().is_some(),
            SpeakersRepository::merge(pool, seen, "spk_2", "spk_1").await.unwrap().is_some(),
        ]
    }

    #[tokio::test]
    async fn whoever_still_sees_the_text_of_before_a_search_changes_nothing() {
        let pool = known(&[], &["m spk_0 ask anna"]).await;
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('other', '', '', '')").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp) VALUES ('elsewhere', 'other', '', '')").execute(&pool).await.unwrap();
        let old = all_segments(&pool, "m").await.unwrap()[0].id.clone();
        // A search has given the key to somebody else, and Tandem asks the same about this voice
        let found = [("spk_1", 2.0), ("spk_0", 12.0), ("spk_2", 22.0)].map(|(speaker, start_s)| TranscribedText { speaker: Some(speaker.into()), ..line("New", start_s) });
        save_text(&pool, "m", &NewLines::of(found.into(), ALONE), voices(&[&[0.65]]), ALONE, 0.0).await.unwrap();
        let after = texts(&["Speaker 1", "Speaker 2", "Speaker 3"], &["m spk_0 ask anna"]);
        for gone in [old.as_str(), "", "elsewhere"] {
            assert_eq!(can_say(&pool, gone).await, [false; 3], "{gone}");
            assert_eq!(told_about(&pool).await, after, "{gone}");
        }
        // The page has read the lines again
        let new = all_segments(&pool, "m").await.unwrap()[0].id.clone();
        assert_eq!(can_say(&pool, &new).await, [true; 3]);
        assert_eq!(told_about(&pool).await, texts(&["Anna", "Vera"], &[]));
        // None of that has changed the lines, so it still counts
        assert!(SpeakersRepository::name(&pool, Seen { meeting_id: "m", line_id: &new }, "spk_1", &Who::Nobody).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn nobody_is_asked_about_twice() {
        let refused = ["m spk_1 refused boris"];
        for (likeness, names, said) in [
            (&[0.1, 0.9][..], ["Speaker 1", "Speaker 2", "Speaker 3"], vec!["m spk_1 refused boris"]),
            (&[0.75, 0.6], ["Speaker 1", "Anna", "Speaker 3"], vec!["m spk_1 named anna", "m spk_1 refused boris"]),
        ] {
            let pool = known(&[], &refused).await;
            save_with(&pool, false, voices(&[&[], likeness])).await.unwrap();
            assert_eq!(told_about(&pool).await, texts(&names, &said), "{likeness:?}");
        }
    }

    #[tokio::test]
    async fn if_several_people_were_at_the_microphone_no_name_means_all_of_them() {
        let several = Some(SpeakerRequest { count: None, is_user_alone: false });
        for (likeness, names, said) in [(&[][..], ["Speaker 1", "Boris"], vec![]), (&[0.9], ["Anna", "Boris"], vec!["m spk_0 named anna"])] {
            let pool = known(&[("spk_0", "anna"), ("spk_1", "boris")], &["m spk_0 named anna user"]).await;
            save_lines(&mut *pool.acquire().await.unwrap(), "m", &NewLines::of(found(false), several), voices(&[likeness]), several, 0.0).await.unwrap();
            assert_eq!(told_about(&pool).await, texts(&[&names[..], &["Speaker 3"]].concat(), &said), "{likeness:?}");
        }
    }

    #[tokio::test]
    async fn whatever_goes_wrong_with_the_names_the_text_is_saved() {
        // Anna was deleted while the text was written
        let pool = known(&[], &[]).await;
        let _ = PeopleRepository::delete(&pool, "anna").await.unwrap();
        save_with(&pool, true, voices(&[&[0.1], &[0.9], &[0.0, 0.9]])).await.unwrap();
        assert_eq!(told_about(&pool).await, texts(&["You", "Speaker 2", "Boris"], &["m spk_2 named boris"]));
        let _ = VoicesRepository::delete_all(&pool).await.unwrap();
        save_with(&pool, true, voices(&[&[0.1], &[0.9], &[0.0, 0.9]])).await.unwrap();
        assert_eq!(told_about(&pool).await, texts(&["You", "Speaker 2", "Boris"], &["m spk_2 named boris"]));

        // The question cannot be written, after a name of before was taken away and a new one was given
        let before = ["m spk_1 named anna"];
        let pool = known(&[("spk_1", "anna")], &before).await;
        sqlx::query("CREATE TRIGGER broken BEFORE INSERT ON voice_answers WHEN new.state = 'ask' BEGIN SELECT RAISE(ABORT, 'broken'); END").execute(&pool).await.unwrap();
        save_with(&pool, true, voices(&[&[], &[0.1, 0.9], &[0.65]])).await.unwrap();
        assert_eq!(told_about(&pool).await, texts(&["You", "Anna", "Speaker 3"], &before));
        assert!(all_segments(&pool, "m").await.unwrap().iter().all(|line| line.text == "New"));
    }

    #[tokio::test]
    async fn if_the_names_end_the_whole_transaction_the_text_is_saved_without_them() {
        let dir = tempfile::tempdir().unwrap();
        // Whoever finds the database locked fails at once
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("test.sqlite")).create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal).busy_timeout(std::time::Duration::ZERO);
        let pool = crate::database::manager::pool_options().max_connections(1).connect_with(options.clone()).await.unwrap();
        add_known(&pool, &[("spk_1", "vera")], &[]).await;
        // As after an error of the disk
        let trigger = |table: &str| format!("CREATE TRIGGER broken BEFORE INSERT ON {table} BEGIN SELECT RAISE(ROLLBACK, 'broken'); END");
        sqlx::query(&trigger("voice_answers")).execute(&pool).await.unwrap();
        save_with(&pool, true, voices(&[&[0.9]])).await.unwrap();

        // Somebody else sees it too
        let other = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
        assert_eq!(told_about(&other).await, texts(&["You", "Vera", "Speaker 3"], &[]));
        assert!(all_segments(&other, "m").await.unwrap().iter().all(|line| line.text == "New"));
        // And can write, also after the next transaction here was given up
        let mut given_up = pool.begin().await.unwrap();
        sqlx::query("UPDATE meetings SET title = 'Other'").execute(&mut *given_up).await.unwrap();
        given_up.rollback().await.unwrap();
        sqlx::query("DROP TRIGGER broken").execute(&other).await.unwrap();
        save_with(&pool, true, voices(&[&[0.9]])).await.unwrap();
        let named = texts(&["Anna", "Vera", "Speaker 3"], &["m spk_0 named anna user"]);
        assert_eq!(told_about(&other).await, named);

        // If the text itself cannot be saved, the one of before is whole
        sqlx::query("UPDATE transcripts SET transcript = 'Before'").execute(&other).await.unwrap();
        sqlx::query(&trigger("transcripts")).execute(&other).await.unwrap();
        assert!(save_with(&pool, true, voices(&[&[0.0, 0.9]])).await.is_err());
        assert_eq!(told_about(&other).await, named);
        assert!(all_segments(&other, "m").await.unwrap().iter().all(|line| line.text == "Before"));
    }

    #[tokio::test]
    async fn voices_are_compared_only_after_a_search_for_speakers() {
        let pool = known(&[("spk_1", "vera")], &[]).await;
        let dir = tempfile::tempdir().unwrap();
        // The second voice is that of Boris
        record(dir.path(), &[(1, 10.0), (2, 10.0), (1, 12.0)]);
        let new = || {
            let mut lines = found(true);
            lines[2].end_ms = 32_000.0;
            lines
        };
        let was_begun = |job: &MadeUp| job.is_begun.load(Ordering::SeqCst);
        let job = MadeUp::default();
        assert!(voices_of(&pool, job.clone(), "m", dir.path(), &NewLines::of(new(), None), None, true).await.is_some_and(|voices| voices.is_empty()) && !was_begun(&job));

        // With an error, and then without one
        for (job, name) in [(MadeUp { has_no_models: true, ..MadeUp::default() }, "Speaker 3"), (MadeUp::default(), "Boris")] {
            let lines = NewLines::of(new(), ALONE);
            let voices = voices_of(&pool, job.clone(), "m", dir.path(), &lines, ALONE, true).await.unwrap();
            assert!(was_begun(&job));
            save_lines(&mut *pool.acquire().await.unwrap(), "m", &lines, voices, ALONE, 0.0).await.unwrap();
            // The first one has a little less than ten seconds alone
            assert_eq!(told_about(&pool).await.0, ["You", "Vera", name]);
        }
    }

    #[tokio::test]
    async fn nobody_is_recognized_by_old_times() {
        let pool = known(&[], &[]).await;
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), &[(1, 12.0), (2, 12.0), (1, 12.0)]);
        let (old, new) = ("2026-12-20T09:00:00+00:00", "2026-12-31T09:00:00+00:00");
        // The text of the recording stays, for example that of the first part of a meeting that was continued. When the meeting
        // was begun, and when speakers were looked for the last time
        for (is_new, begun, searched, is_heard) in [(false, old, None, false), (false, old, Some(old), false), (false, old, Some(new), true), (false, new, None, true), (true, old, None, true)] {
            sqlx::query("UPDATE meetings SET created_at = ?").bind(begun).execute(&pool).await.unwrap();
            let about = searched.map_or(serde_json::json!({}), |date| serde_json::json!({ "retranscribed_at": date }));
            std::fs::write(dir.path().join("metadata.json"), about.to_string()).unwrap();
            let said = [("spk_0", 0.0), ("spk_1", 12.0), ("spk_2", 24.0)].map(|(speaker, start_s)| TranscribedText { speaker: Some(speaker.into()), end_ms: (start_s + 12.0) * 1000.0, ..line("Kept", start_s) });
            let job = MadeUp::default();
            let voices = voices_of(&pool, job.clone(), "m", dir.path(), &NewLines::of(said.into(), ALONE), ALONE, is_new).await.unwrap();
            assert_eq!((voices.len(), job.is_begun.load(Ordering::SeqCst)), (if is_heard { 3 } else { 0 }, is_heard), "{is_new} {begun} {searched:?}");
        }
    }

    /// Who speaks from when to when in the text of these parts: by the times of the words, and by those of the sound
    fn told_by_both(parts: &[Part]) -> [Vec<(String, f64, f64)>; 2] {
        let by_words = words_in(parts).into_iter().map(|text| (text.speaker.unwrap_or_default(), text.start_ms / 1000.0, text.end_ms / 1000.0));
        let by_sound = cut_at_changes(parts.to_vec()).into_iter().map(|Part { speech, turns }| {
            let (start, end) = (speech.start_timestamp_ms / 1000.0, speech.end_timestamp_ms / 1000.0);
            (assign::speaker_at(start, end, &turns).unwrap_or_default().to_string(), start, end)
        });
        [by_words.collect(), by_sound.collect()]
    }

    #[test]
    fn a_new_text_is_cut_where_the_speaker_changed_before() {
        let speakers = |old: &[(f64, f64, &str)], part: (f64, f64)| {
            told_by_both(&parts_with_old_speakers(Vec::new(), sound(&[part]), turns(old).to_vec())).map(|lines| lines.into_iter().map(|line| line.0).collect::<Vec<_>>())
        };
        // One phrase, because the pauses between them are short
        let cases = [
            (vec![(1.0, 10.0, "Boris"), (10.3, 11.8, "Anna"), (12.1, 20.0, "Boris")], vec!["Boris", "Anna", "Boris"]),
            (vec![(1.0, 6.0, "Boris"), (6.2, 10.0, "Anna"), (10.3, 12.0, "Boris"), (12.2, 16.0, "Carol")], vec!["Boris", "Anna", "Boris", "Carol"]),
            // One of them has most of it
            (vec![(1.0, 14.0, "Boris"), (14.3, 15.5, "Anna"), (16.0, 20.0, "Boris")], vec!["Boris", "Anna", "Boris"]),
            // The old text is that of a call, but the recording has only one sound now
            (vec![(1.0, 20.0, "Boris"), (5.0, 7.0, "Anna")], vec!["Boris", "Anna", "Boris"]),
        ];
        for (old, expected) in cases {
            let end = old.iter().map(|line| line.1).fold(0.0, f64::max);
            assert_eq!(speakers(&old, (1.0, end)), [expected.clone(), expected]);
        }
    }

    #[test]
    fn in_a_call_each_side_has_its_own_old_lines() {
        let told = |old: &[(f64, f64, &str)], user: &[(f64, f64)], others: &[(f64, f64)]| {
            let [by_words, by_sound] = told_by_both(&parts_with_old_speakers(sound(user), sound(others), turns(old).to_vec()));
            assert_eq!(by_words, by_sound);
            by_words.into_iter().map(|(speaker, start, _)| (start, speaker)).collect::<Vec<_>>()
        };
        // A short remark comes with some silence around it
        assert_eq!(told(&[(1.0, 20.0, "Boris"), (5.0, 5.5, "Anna")], &[(1.0, 20.0)], &[(4.25, 6.25)]), lines(&[(1.0, "Boris"), (4.25, "Anna")]));
        // A long part had several lines, and none of them is much of it. Carol speaks for a while at the same time
        let long = [(1.0, 25.0, "Boris"), (25.0, 49.0, "Boris"), (49.0, 60.0, "Boris"), (5.0, 7.0, "Anna"), (10.0, 20.0, "Carol")];
        assert_eq!(told(&long, &[(1.0, 60.0)], &[(5.0, 7.0), (10.0, 20.0)]), lines(&[(1.0, "Boris"), (5.0, "Anna"), (10.0, "Carol")]));
        // Words that come back were in no old line. They are not of the one who was heard instead
        assert_eq!(told(&[(1.0, 20.0, "Boris")], &[(1.0, 20.0)], &[(5.0, 7.0)]), lines(&[(1.0, "Boris"), (5.0, "")]));
        // Where neither side says anything now, a line belongs to none
        assert_eq!(told(&[(1.0, 4.0, "Boris"), (4.5, 5.0, "Anna")], &[(1.0, 4.0)], &[(5.5, 8.5)]), lines(&[(1.0, "Boris"), (5.5, "")]));
    }

    /// Who speaks in the parts of a call, first in those of the user, by the times of the words and by those of the sound
    fn assert_sides(old: &[(f64, f64, &str)], user: &[(f64, f64)], others: &[(f64, f64)], expected: &[&str]) {
        for lines in told_by_both(&parts_with_old_speakers(sound(user), sound(others), turns(old).to_vec())) {
            assert_eq!(lines.iter().map(|line| line.0.as_str()).collect::<Vec<_>>(), expected);
        }
    }

    #[test]
    fn a_short_word_of_the_user_takes_no_line_of_the_others() {
        // Boris is the user in all of these calls. He says a word while Carol speaks, and her line is only a piece of a part
        assert_sides(&[(1.0, 10.3, "Anna"), (10.3, 15.0, "Carol"), (11.0, 13.0, "Boris")], &[(11.0, 13.0)], &[(1.0, 15.0)], &["Boris", "Anna", "Carol"]);
    }

    #[test]
    fn a_short_word_of_the_others_takes_no_line_of_the_user() {
        let old = [(1.0, 5.0, "Boris"), (5.6, 9.8, "Boris"), (10.4, 14.0, "Boris"), (14.6, 20.0, "Boris"), (11.8, 12.3, "Anna")];
        assert_sides(&old, &[(1.0, 20.0)], &[(11.0, 13.0)], &["Boris", "Anna"]);
        // Two of the others while he speaks on
        assert_sides(&[(1.0, 20.0, "Boris"), (5.0, 8.0, "Anna"), (8.2, 11.0, "Carol")], &[(1.0, 20.0)], &[(5.0, 11.0)], &["Boris", "Anna", "Carol"]);
    }

    #[test]
    fn who_only_listens_is_still_the_user() {
        // Boris never speaks alone: he says a word in every turn of the others
        let old = [
            (1.0, 6.0, "Anna"), (6.3, 11.0, "Carol"), (11.2, 17.0, "Anna"), (17.3, 22.0, "Carol"),
            (3.0, 3.5, "Boris"), (8.0, 8.4, "Boris"), (14.0, 14.6, "Boris"), (19.0, 19.5, "Boris"),
        ];
        let user = [(2.25, 4.25), (7.2, 9.2), (13.3, 15.3), (18.25, 20.25)];
        assert_sides(&old, &user, &[(1.0, 22.0)], &["Boris", "Boris", "Boris", "Boris", "Anna", "Carol", "Anna", "Carol"]);
    }

    #[test]
    fn both_sides_can_speak_nearly_all_the_time() {
        let user = [(1.5, 10.0), (10.6, 21.0), (21.5, 30.0), (30.7, 39.5)];
        let others = [(1.0, 8.0, "Anna"), (8.0, 14.0, "Carol"), (14.0, 20.0, "Anna"), (20.6, 26.0, "Carol"), (26.0, 33.0, "Anna"), (33.0, 40.0, "Carol")];
        let old: Vec<_> = user.iter().map(|&(start, end)| (start, end, "Boris")).chain(others).collect();
        let expected = ["Boris", "Boris", "Boris", "Boris", "Anna", "Carol", "Anna", "Carol", "Anna", "Carol"];
        assert_sides(&old, &user, &[(1.0, 20.0), (20.6, 40.0)], &expected);
    }

    #[test]
    fn an_unknown_line_of_a_call_takes_nothing_from_anybody() {
        // Words of the others that nobody knew, next to Anna and while Boris speaks on. Both sides cover all of the line
        let old = [(1.0, 20.0, "Boris"), (2.0, 4.5, "Anna"), (5.0, 7.0, assign::UNKNOWN)];
        assert_sides(&old, &[(1.0, 20.0)], &[(2.0, 4.5), (5.0, 7.0)], &["Boris", "Anna", assign::UNKNOWN]);
        // Boris says a short word meanwhile, with some silence around it
        let old = [(1.0, 10.0, "Boris"), (21.8, 22.2, "Boris"), (15.0, 25.0, assign::UNKNOWN), (26.0, 30.0, "Anna")];
        assert_sides(&old, &[(1.0, 10.0), (21.0, 23.0)], &[(15.0, 25.0), (26.0, 30.0)], &["Boris", "Boris", assign::UNKNOWN, "Anna"]);
        // The same with a line of his side that nobody knew
        let old = [(1.0, 14.5, "Boris"), (15.0, 25.0, assign::UNKNOWN), (21.8, 22.2, "Anna"), (26.0, 30.0, "Anna")];
        assert_sides(&old, &[(1.0, 14.5), (15.0, 25.0)], &[(21.0, 23.0), (26.0, 30.0)], &["Boris", assign::UNKNOWN, "Anna", "Anna"]);
        // Anna is one of the others, but where only the user's side says anything, it is a line of that side
        let old = [(1.0, 20.0, "Boris"), (5.0, 7.0, "Anna"), (10.0, 18.0, "Anna"), (30.0, 33.0, "Anna")];
        assert_sides(&old, &[(1.0, 20.0), (30.0, 33.0)], &[(5.0, 7.0), (10.0, 18.0)], &["Boris", "Anna", "Anna", "Anna"]);
    }

    #[test]
    fn the_numbers_of_the_speakers_decide_nothing() {
        // Both sides cover all that Carol and Boris, the user, have said. He has said less
        for [anna, boris, carol] in [["a", "b", "c"], ["a", "c", "b"], ["b", "a", "c"], ["b", "c", "a"], ["c", "a", "b"], ["c", "b", "a"]] {
            let old = [(1.0, 10.0, anna), (12.2, 20.0, anna), (10.3, 12.0, carol), (11.0, 11.4, boris)];
            assert_sides(&old, &[(10.2, 12.2)], &[(1.0, 20.0)], &[boris, anna, carol, anna]);
        }
    }

    #[tokio::test]
    async fn an_unknown_line_stays_unknown() {
        let old = [(Some("spk_0"), 80.0, 89.9), (None, 90.2, 95.0), (None, 95.4, 100.0), (None, 100.5, 104.0)];
        for parts in [vec![(80.0, 90.0), (90.2, 95.2), (95.4, 99.9), (100.5, 104.0)], vec![(80.0, 104.0)]] {
            let pool = meeting(&old, &[("spk_0", "Anna")]).await;
            for _ in 0..3 {
                write_again(&pool, &parts, 0.0).await;
                let (known, unknown): (Vec<_>, Vec<_>) = speakers_of_lines(&pool).await.into_iter().partition(|(_, speaker)| speaker == "spk_0");
                assert_eq!(known, lines(&[(80.0, "spk_0")]));
                assert_eq!(unknown.first(), Some(&(if parts.len() > 1 { 90.2 } else { 90.0 }, "nobody".to_string())));
            }
        }
    }

    #[test]
    fn without_known_speakers_the_parts_are_as_before() {
        let (user, others) = (sound(&[(1.0, 60.0)]), sound(&[(5.0, 7.0), (61.0, 90.0)]));
        let times = |parts: &[Part]| parts.iter().map(|part| (part.speech.start_timestamp_ms, part.speech.end_timestamp_ms, part.turns.len())).collect::<Vec<_>>();
        for old in [vec![], vec![(1.0, 25.0, assign::UNKNOWN), (5.0, 7.0, assign::UNKNOWN), (61.0, 90.0, assign::UNKNOWN)]] {
            let parts = parts_with_old_speakers(user.clone(), others.clone(), turns(&old).to_vec());
            assert_eq!(times(&parts), [(1000.0, 60_000.0, 0), (5000.0, 7000.0, 0), (61_000.0, 90_000.0, 0)]);
        }
        // So the lines still end after sentences where nobody is known, also next to a part with a speaker
        let parts = parts_with_old_speakers(Vec::new(), others, turns(&[(5.0, 7.0, "Anna"), (61.0, 90.0, assign::UNKNOWN)]).to_vec());
        assert_eq!(times(&parts), [(5000.0, 7000.0, 1), (61_000.0, 90_000.0, 0)]);
    }

    #[tokio::test]
    async fn a_name_without_a_line_goes() {
        let pool = meeting(&[(Some("spk_0"), 1.0, 4.0), (Some("spk_1"), 5.5, 9.0)], &[("spk_0", "Anna"), ("spk_1", "Boris")]).await;
        write_again(&pool, &[(5.5, 9.0)], 0.0).await;
        assert_eq!(rows(&pool).await.into_iter().map(|(key, name, _)| (key, name)).collect::<Vec<_>>(), [("spk_1".to_string(), "Boris".to_string())]);
    }

    #[tokio::test]
    async fn the_end_of_a_continued_meeting_gets_speakers_only_from_there() {
        // Anna ends the first part just before the second one begins
        let old = [(Some("spk_0"), 80.0, 89.9), (Some("spk_1"), 95.0, 99.0), (None, 100.0, 104.0)];
        let pool = meeting(&old, &[("spk_0", "Anna"), ("spk_1", "Boris")]).await;
        let before = rows(&pool).await;
        write_again(&pool, &[(90.0, 91.0), (95.0, 99.0), (102.0, 104.0)], 90.0).await;
        assert_eq!(speakers_of_lines(&pool).await, lines(&[(80.0, "spk_0"), (90.0, "nobody"), (95.0, "spk_1"), (102.0, "nobody")]));
        assert_eq!(rows(&pool).await, before);
    }

    #[tokio::test]
    async fn only_the_end_of_a_continued_meeting_is_compared() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('m', '', '', '')").execute(&pool).await.unwrap();
        for (id, text, start) in [("c", "Third", Some(90.0)), ("a", "First", Some(1.0)), ("b", "Second", Some(60.0)), ("d", "Without a time", None)] {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration) VALUES (?, 'm', ?, '', ?, ? + 2.0, 2.0)")
                .bind(id).bind(text).bind(start).bind(start).execute(&pool).await.unwrap();
        }
        let texts = |texts: Vec<TranscribedText>| texts.into_iter().map(|text| (text.text, text.start_ms, text.end_ms)).collect::<Vec<_>>();
        assert_eq!(texts(texts_before(&pool, "m", 60.0).await.unwrap()), [("Second".into(), 60_000.0, 62_000.0), ("Third".into(), 90_000.0, 92_000.0)]);
        assert_eq!(texts_before(&pool, "m", 0.0).await.unwrap().len(), 4);
        assert_eq!(all_segments(&pool, "m").await.unwrap().iter().map(|line| line.id.as_str()).collect::<Vec<_>>(), ["d", "a", "b", "c"]);
        let mut samples = vec![0.0; 16_000 * 3];
        without_start(&mut samples, 1.0);
        assert_eq!(samples.len(), 32_000);
        without_start(&mut samples, 90.0);
        assert!(samples.is_empty());
    }

    #[test]
    fn long_parts_keep_their_speakers() {
        let long = part(5.0, 60.0, 0.0, &turns(&[(5.0, 65.0, "spk_0")]));
        let parts = without_long_parts(vec![long]);
        assert!(parts.len() >= 3 && parts.iter().all(|part| part.turns.len() == 1 && part.speech.samples.len() <= 28 * 16_000));
        assert_eq!(parts.iter().map(|part| part.speech.samples.len()).sum::<usize>(), 60 * 16_000);
    }

    /// Needs the files of `tinyasr_engine::engine::tests::transcribes_real_speech`, see docs/TINYASR.md
    #[tokio::test]
    #[ignore = "needs downloaded models and speech samples"]
    async fn both_sides_are_written_down_when_they_speak_at_once() {
        let dir = PathBuf::from(std::env::var("TINYASR_TEST_DIR").expect("TINYASR_TEST_DIR"));
        let sound = |name: &str| -> Vec<f32> {
            std::fs::read(dir.join(name)).unwrap().chunks_exact(4).map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap())).collect()
        };
        // Eight seconds in which the others speak alone, and then the user at the same time
        let (user, others) = (sound("en.f32"), sound("ru.f32"));
        let others: Vec<f32> = [&others[..], &vec![0.0; 16_000][..], &others[..], &vec![0.0; 16_000][..]].concat();
        let begin = others.len() / 2;
        let session = crate::tinyasr_engine::engine::TinyAsrEngine::new(dir).unwrap().start_session("en-ru-uk").await.unwrap();
        for echo in [0.0, 0.5] {
            // From the loudspeakers, a tenth of a second later
            let heard = |i: usize| if i >= 1600 { others[i - 1600] * echo } else { 0.0 };
            let microphone: Vec<f32> = (0..others.len()).map(|i| heard(i) + i.checked_sub(begin).and_then(|i| user.get(i)).unwrap_or(&0.0)).collect();
            let mix: Vec<f32> = microphone.iter().zip(&others).map(|(a, b)| (a + b).clamp(-1.0, 1.0)).collect();
            let call = Call::find(&mix, tracks::Tracks { microphone, system: others.clone() }, &|| false).unwrap().expect("a call");
            for (speech, wanted, count) in [(call.user, "next quarter", 1), (call.others, "следующий квартал", 2)] {
                let mut text = String::new();
                for part in speech {
                    text += &session.transcribe(part.samples, Some("ru,en"), Effort::Fast).await.unwrap();
                }
                assert_eq!(text.matches(wanted).count(), count, "{echo}: {text}");
                assert!(!text.contains(if count == 1 { "квартал" } else { "quarter" }), "{echo}: {text}");
            }
        }
    }

    #[tokio::test]
    async fn only_the_own_microphone_is_the_user() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, audio) = (dir.path().to_path_buf(), dir.path().join("audio.mp4"));
        let has_tracks = || has_separate_tracks(folder.to_string_lossy().into_owned());
        let read = || speaker_sound::read_tracks(&folder, &audio);
        assert!(!has_tracks().await && read().is_none());
        let samples: Vec<f32> = (0..48_000 * 3).map(|i| (i as f32 * 0.02).sin() * 0.2).collect();
        crate::audio::encode::encode_with_tracks(bytemuck::cast_slice(&samples), 48_000, &audio).unwrap();
        assert!(has_tracks().await && read().is_some());
        std::fs::write(folder.join("metadata.json"), r#"{"source": "retranscription"}"#).unwrap();
        assert!(has_tracks().await);
        // Somebody has sent the file of a meeting
        std::fs::write(folder.join("metadata.json"), r#"{"source": "import"}"#).unwrap();
        assert!(!has_tracks().await && read().is_none());
    }

    #[test]
    fn a_look_at_a_meeting_in_use_does_not_take_it() {
        assert!(!is_in_use("looked-at"));
        let meeting = MeetingInUse::take("looked-at").unwrap();
        assert!(is_in_use("looked-at") && !is_in_use("another"));
        drop(meeting);
        assert!(!is_in_use("looked-at") && MeetingInUse::take("looked-at").is_some());
    }

    #[test]
    fn only_lines_of_newer_versions_have_the_times_of_the_sound() {
        let dir = tempfile::tempdir().unwrap();
        let cases = [
            (r#"{"retranscribed_at": "yesterday"}"#, false),
            (r#"{"retranscribed_at": "2026-12-30T12:16:32.999+00:00"}"#, false),
            (r#"{"retranscribed_at": "2026-12-30T12:16:33Z"}"#, true),
            (r#"{"retranscribed_at": "2027-01-05T08:00:00.123456+00:00"}"#, true),
            // Before and after, by the clocks of other places
            (r#"{"retranscribed_at": "2026-12-30T19:16:32+07:00"}"#, false),
            (r#"{"retranscribed_at": "2026-12-30T10:16:33-02:00"}"#, true),
        ];
        // The date of the search counts, if there is one
        let [old, new] = ["2026-12-30T12:16:32Z", "2026-12-30T12:16:33Z"].map(|time| time.parse().unwrap());
        for (about, expected) in cases {
            std::fs::write(dir.path().join("metadata.json"), about).unwrap();
            for created in [old, new] {
                assert_eq!(has_exact_times(dir.path(), created), expected, "{about} {created}");
            }
        }
        // Without one these are the lines of the recording itself
        for about in ["{}", "No JSON", r#"{"source": "import"}"#] {
            std::fs::write(dir.path().join("metadata.json"), about).unwrap();
            assert!(!has_exact_times(dir.path(), old) && has_exact_times(dir.path(), new), "{about}");
        }
        std::fs::remove_file(dir.path().join("metadata.json")).unwrap();
        assert!(!has_exact_times(dir.path(), old) && has_exact_times(dir.path(), new));
    }

    #[test]
    fn only_a_search_for_speakers_makes_the_times_of_a_meeting_exact() {
        let search = Some(SpeakerRequest { count: None, is_user_alone: true });
        let (short, long) = ("Hello", "Hello, this is all of it");
        let (never, old, good) = (r#"{"source": "x"}"#, r#"{"retranscribed_at": "2026-12-01T09:00:00Z"}"#, r#"{"retranscribed_at": "2026-12-31T09:00:00Z"}"#);
        let [before, since] = ["2026-12-20T09:00:00Z", "2026-12-31T09:00:00Z"].map(|time| time.parse().unwrap());
        // The search, the new text, when the meeting was saved, what the file says before, and whether the times are exact then
        let cases = [
            (search, long, before, never, true),
            (search, long, before, old, true),
            (search, long, before, good, true),
            // The borders between the speakers are those of the old lines
            (None, long, before, never, false),
            (None, long, before, old, false),
            (None, long, before, good, true),
            // The old lines stay, and only their speakers are new
            (search, short, before, never, false),
            (search, short, before, old, false),
            (search, short, before, good, true),
            // The old lines of a new meeting are not behind its sound
            (search, long, since, never, true),
            (None, long, since, never, true),
            (search, short, since, never, true),
        ];
        for (speakers, new, created, about, expected) in cases {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("metadata.json"), about).unwrap();
            let (texts, is_new) = text_to_keep(vec![line(new, 1.0)], vec![line("Hello, this is all", 5.0)], &[]);
            assert_eq!((texts.len(), is_new), (1, new == long));
            write_retranscription_metadata(dir.path(), "m", 60.0, "audio.mp4", fits_sound(speakers, is_new)).unwrap();
            assert_eq!(has_exact_times(dir.path(), created), expected, "{} {new} {created} {about}", speakers.is_some());
        }
    }

    #[test]
    fn a_text_that_stays_gets_the_speakers() {
        let turns = [("spk_0", 0.0, 3.0), ("spk_1", 4.0, 9.0)].map(|(key, start_s, end_s)| Turn { start_s, end_s, key: key.into() });
        let before = || vec![line("Hello, this is all", 1.0), line("of it", 5.0)];
        let (kept, is_new) = text_to_keep(vec![line("Hello", 1.0)], before(), &turns);
        assert!(!is_new);
        assert_eq!(kept.iter().map(|text| (text.text.as_str(), text.speaker.as_deref())).collect::<Vec<_>>(), [("Hello, this is all", Some("spk_0")), ("of it", Some("spk_1"))]);
        let (taken, is_new) = text_to_keep(vec![line("Hello, this is all of it", 1.0)], before(), &turns);
        assert!(is_new && taken.len() == 1 && taken[0].speaker.is_none());
    }

    #[test]
    fn a_damaged_file_about_a_recording_is_written_anew() {
        let old = "2026-12-20T09:00:00Z".parse().unwrap();
        for damaged in [&b"No JSON"[..], b"", b"[]", b"null", b"\"text\"", b"{\"meeting_name\": \"\xff\"}"] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("metadata.json"), damaged).unwrap();
            write_retranscription_metadata(dir.path(), "m", 60.0, "audio.mp4", false).unwrap();
            assert!(about(dir.path())["duration_seconds"] == 60.0 && !has_exact_times(dir.path(), old), "{damaged:?}");
            std::fs::write(dir.path().join("metadata.json"), damaged).unwrap();
            write_retranscription_metadata(dir.path(), "m", 60.0, "audio.mp4", true).unwrap();
            assert!(has_exact_times(dir.path(), old), "{damaged:?}");
        }
        // What is there, but cannot be read, is not thrown away
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("metadata.json")).unwrap();
        assert!(write_retranscription_metadata(dir.path(), "m", 60.0, "audio.mp4", true).is_err());
    }

    #[test]
    fn retranscription_metadata_replaces_stale_duration_without_losing_existing_fields() {
        let dir = tempfile::tempdir().unwrap();
        let metadata_path = dir.path().join("metadata.json");
        std::fs::write(
            &metadata_path,
            serde_json::to_string_pretty(&serde_json::json!({
                "meeting_id": "existing-meeting",
                "duration_seconds": 2523.2,
                "audio_file": "recording.m4a",
                "summary_language": "fr",
                "detected_summary_language": "en",
                "custom_field": "preserve me"
            }))
            .unwrap(),
        )
        .unwrap();

        write_retranscription_metadata(
            dir.path(),
            "ignored-for-existing-metadata",
            5046.4,
            "recording.m4a",
            true,
        )
        .unwrap();

        let metadata: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(metadata_path).unwrap()).unwrap();
        assert_eq!(metadata["duration_seconds"], 5046.4);
        assert_eq!(metadata["meeting_id"], "existing-meeting");
        assert_eq!(metadata["audio_file"], "recording.m4a");
        assert_eq!(metadata["summary_language"], "fr");
        assert_eq!(metadata["custom_field"], "preserve me");
        assert!(metadata.get("detected_summary_language").is_none());
    }
}
