// Retranscription module - allows re-processing stored audio with different settings

use crate::audio::decoder::decode_audio_file;
use crate::audio::vad::{get_speech_chunks_with_progress, SpeechSegment};
use crate::database::repositories::speaker::SpeakersRepository;
use crate::diarization::user::{Call, USER};
use crate::diarization::{assign, find_speakers, Progress, Turn};
use crate::dictation::cloud;
use crate::dictation::text::without_inventions;
use crate::tinyasr_engine::engine::join_words;
use super::common::{acquire_engine_lifecycle_lock, BatchEngine, EngineInUse, create_transcript_segments, split_segment_at_silence, write_transcripts_json};
use super::constants::AUDIO_EXTENSIONS;
use super::tracks::{self, Tracks};
use crate::config::{DEFAULT_WHISPER_MODEL, DEFAULT_PARAKEET_MODEL};
use crate::cohere_engine::Transcript;
use crate::parakeet_engine::ParakeetEngine;
use crate::state::AppState;
use crate::whisper_engine::WhisperEngine;
use anyhow::{anyhow, Result};
use log::{debug, error, info, warn};
use serde::{Deserialize, Serialize};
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

/// VAD redemption time in milliseconds - bridges natural pauses in speech
/// Batch processing needs longer redemption (2000ms) than the live pipeline
/// (500ms) because the entire file is processed at once by VAD with no
/// latency requirement, and short redemption fragments speech at every
/// natural sentence/topic pause (500ms-2s)
const VAD_REDEMPTION_TIME_MS: u32 = 2000;

/// Progress update emitted during retranscription
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetranscriptionProgress {
    pub meeting_id: String,
    pub stage: String, // "decoding", "transcribing", "saving"
    pub progress_percentage: u32,
    pub message: String,
}

/// Ask who said what.
#[derive(Debug, Clone, Copy)]
pub struct SpeakerRequest {
    /// The number of people, if the user knows it.
    pub count: Option<usize>,
    /// In a call only the user was at the microphone, so that voice needs no comparison.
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
struct Part {
    speech: SpeechSegment,
    turns: Arc<[Turn]>,
}

/// A transcribed stretch of speech.
struct TranscribedText {
    text: String,
    start_ms: f64,
    end_ms: f64,
    speaker: Option<String>,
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
pub async fn start_retranscription<R: Runtime>(
    app: AppHandle<R>,
    meeting_id: String,
    meeting_folder_path: String,
    language: Option<String>,
    model: Option<String>,
    provider: Option<String>,
    company: Option<ByCompany>,
    speakers: Option<SpeakerRequest>,
) -> Result<RetranscriptionResult> {
    // Acquire guard - ensures flag is cleared even on panic/early return
    let _guard = RetranscriptionGuard::acquire().map_err(|e| anyhow!(e))?;
    let _meeting = MeetingInUse::take(&meeting_id).ok_or_else(|| anyhow!("A new part is being added to this meeting"))?;

    // Reset cancellation flag
    RETRANSCRIPTION_CANCELLED.store(false, Ordering::SeqCst);

    let batch_engine = BatchEngine::from_provider(provider.as_deref());
    let result = run_retranscription(app.clone(), meeting_id.clone(), meeting_folder_path, language, model, provider, company, speakers).await;

    // Unload the engine after the batch job (success, failure, or cancellation)
    super::common::unload_engine_after_batch(batch_engine).await;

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

/// Find audio file in meeting folder
/// Tries common names first, then scans for any file with an audio extension
pub(super) fn find_audio_file(folder: &Path) -> Result<PathBuf> {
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
                if AUDIO_EXTENSIONS.contains(&ext.as_str()) {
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
    let audio_samples = tokio::task::spawn_blocking(move || {
        decoded.to_whisper_format()
    })
    .await
    .map_err(|e| anyhow!("Resample task panicked: {}", e))?;
    info!("Converted to 16kHz mono format: {} samples", audio_samples.len());
    let audio_samples = Arc::new(audio_samples);

    emit_progress(&app, &meeting_id, "vad", 20, "Detecting speech segments...");

    // In a call each side is written down from its own sound: in the mix the louder one covers the other
    let can_be_call = speakers.is_none_or(|request| request.is_user_alone && request.count != Some(1));
    let mut call = if can_be_call { find_call(&app, &meeting_id, &folder_path, &audio_path, audio_samples.clone()).await? } else { None };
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
            get_speech_chunks_with_progress(
                &audio_samples,
                VAD_REDEMPTION_TIME_MS,
                |vad_progress, segments_found| {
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
                },
            )
        })
        .await
        .map_err(|e| anyhow!("VAD task panicked: {}", e))?
        .map_err(|e| anyhow!("VAD processing failed: {}", e))?
    };

    let total_segments = speech_segments.len();
    info!("VAD detected {} speech segments (redemption_time={}ms)", total_segments, VAD_REDEMPTION_TIME_MS);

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

    let user_turns = speakers.map(|_| Turn { start_s: 0.0, end_s: f64::INFINITY, key: USER.to_string() });
    let user_segments = call.map(|call| call.user).unwrap_or_default();
    let mut parts = parts_of(user_segments, user_turns.into_iter().collect());
    parts.extend(parts_of(speech_segments, turns.into()));
    parts.sort_by(|a, b| a.speech.start_timestamp_ms.total_cmp(&b.speech.start_timestamp_ms));

    let mut note = None;
    let mut texts = Vec::new();
    if let Some(company) = company {
        match transcribe_by(&app, &meeting_id, company.model, language.as_deref(), parts.clone(), transcribing_from).await {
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
    }
    // If both sides of a call speak at once, a part can end after the next one has begun
    texts.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
    let note = note.map(|note| format!("{note} A model on this computer has written the text."));

    // Check for cancellation
    if RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) {
        return Err(anyhow!("Retranscription cancelled"));
    }

    let result = RetranscriptionResult { meeting_id, segments_count: texts.len(), duration_seconds, language, note };
    save_transcripts(&app, &folder_path, &audio_path, &result, speakers, texts).await?;
    Ok(result)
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
    let parts = if batch_engine == BatchEngine::TinyAsr { parts } else { cut_at_changes(parts) };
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
        let (text, conf) = if let Some(session) = &tinyasr_session {
            let words = session
                .transcribe_words(segment.samples.clone(), language)
                .await
                .map_err(|e| anyhow!("TinyASR transcription failed on segment {}: {}", i, e))?;
            if !turns.is_empty() {
                for remark in remarks_of(&words, segment.start_timestamp_ms, turns) {
                    all_transcripts.push(remark);
                    total_confidence += 0.9;
                }
                continue;
            }
            (join_words(words.iter()), 0.9f32)
        } else if let Some(session) = &cohere_session {
            let text = session
                .transcribe(segment.samples.clone(), language)
                .await
                .map_err(|e| anyhow!("Cohere transcription failed on segment {}: {}", i, e))?;
            (text, 0.9f32)
        } else if let Some(engine) = &parakeet_engine {
            let text = engine
                .transcribe_audio(segment.samples.clone())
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

/// Replace the transcript of the meeting. Until here it is the old one.
async fn save_transcripts<R: Runtime>(
    app: &AppHandle<R>,
    folder_path: &Path,
    audio_path: &Path,
    result: &RetranscriptionResult,
    speakers: Option<SpeakerRequest>,
    all_transcripts: Vec<TranscribedText>,
) -> Result<()> {
    let meeting_id = &result.meeting_id;
    emit_progress(app, meeting_id, "saving", 80, "Saving transcripts...");

    // Create transcript segments with proper timestamps from VAD
    let timed_texts: Vec<(String, f64, f64)> =
        all_transcripts.iter().map(|t| (t.text.clone(), t.start_ms, t.end_ms)).collect();
    let mut segments = create_transcript_segments(&timed_texts);
    let user = all_transcripts.iter().position(|text| text.speaker.as_deref() == Some(USER));
    let speaker_keys =
        assign::number_by_appearance(all_transcripts.into_iter().map(|t| t.speaker).collect());
    for (segment, speaker) in segments.iter_mut().zip(speaker_keys) {
        segment.speaker = speaker;
    }
    let user = user.and_then(|index| segments.get(index)?.speaker.clone());

    // Save to database
    let app_state = app
        .try_state::<AppState>()
        .ok_or_else(|| anyhow!("App state not available"))?;

    // Wrap delete+insert+update in a transaction to prevent data loss
    let pool = app_state.db_manager.pool();
    let mut conn = pool.acquire().await.map_err(|e| anyhow!("DB error: {}", e))?;
    // Not in the transaction: one that begins with reading fails if someone else writes before it does
    let mut spoken_before = SpeakersRepository::spoken(&mut conn, meeting_id)
        .await
        .map_err(|e| anyhow!("Failed to read the speakers: {}", e))?;
    if speakers.is_some_and(|request| !request.is_user_alone) {
        SpeakersRepository::forget_user(&mut spoken_before);
    }
    let mut tx = sqlx::Connection::begin(&mut *conn)
        .await
        .map_err(|e| anyhow!("Failed to start transaction: {}", e))?;

    sqlx::query("DELETE FROM transcripts WHERE meeting_id = ?")
        .bind(meeting_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| anyhow!("Failed to delete existing transcripts: {}", e))?;

    for segment in &segments {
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
        .execute(&mut *tx)
        .await
        .map_err(|e| anyhow!("Failed to insert transcript: {}", e))?;
    }
    SpeakersRepository::carry_names(&mut tx, meeting_id, &spoken_before)
        .await
        .map_err(|e| anyhow!("Failed to keep the speaker names: {}", e))?;
    if let Some(user) = user {
        SpeakersRepository::name_user(&mut tx, meeting_id, &user)
            .await
            .map_err(|e| anyhow!("Failed to name the user: {}", e))?;
    }

    tx.commit().await
        .map_err(|e| anyhow!("Failed to commit transaction: {}", e))?;

    info!(
        "Updated {} transcripts for meeting {} in transaction",
        segments.len(),
        meeting_id
    );

    // Write updated transcripts.json and metadata.json to the meeting folder
    emit_progress(app, meeting_id, "saving", 90, "Writing transcript files...");

    let meeting_speakers = SpeakersRepository::list(pool, meeting_id).await.unwrap_or_default();
    if let Err(e) = write_transcripts_json(folder_path, &segments, &meeting_speakers) {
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
    ) {
        warn!("Failed to update metadata.json: {}", e);
    }

    emit_progress(app, meeting_id, "complete", 100, "Retranscription complete");

    Ok(())
}

/// Overall progress when the speakers are known and transcription starts.
const SPEAKERS_FOUND_PERCENT: u32 = 45;

/// Then the microphone can be that of somebody else, who has sent the file.
fn is_imported(folder: &Path) -> bool {
    let about = std::fs::read(folder.join("metadata.json")).unwrap_or_default();
    serde_json::from_slice::<serde_json::Value>(&about).is_ok_and(|about| about["source"] == "import")
}

/// The microphone of the user and the system apart, if the file has them. Without them all voices are compared.
async fn read_tracks(folder: PathBuf, path: PathBuf) -> Option<Tracks> {
    let read = move || if is_imported(&folder) { Ok(None) } else { Tracks::read(&path) };
    let tracks = tokio::task::spawn_blocking(read).await;
    tracks.map_err(anyhow::Error::from).and_then(|tracks| tracks).unwrap_or_else(|e| {
        warn!("The second track of the recording cannot be read: {}", e);
        None
    })
}

/// Both sides of a call in their own sounds, or nothing if the file or the meeting has only the mix
async fn find_call<R: Runtime>(app: &AppHandle<R>, meeting_id: &str, folder: &Path, path: &Path, mix: Arc<Vec<f32>>) -> Result<Option<Call>> {
    let Some(tracks) = read_tracks(folder.to_path_buf(), path.to_path_buf()).await else { return Ok(None) };
    emit_progress(app, meeting_id, "vad", 22, "Listening to both sides of the call...");
    let find = move || Call::find(&mix, tracks, &|| RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst));
    let call = tokio::task::spawn_blocking(find).await.map_err(|e| anyhow!("The task for both sides of the call panicked: {}", e))?;
    if RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) {
        return Err(anyhow!("Retranscription cancelled"));
    }
    Ok(call.unwrap_or_else(|e| {
        warn!("The mixed sound is used, because the sides of the call were not found: {}", e);
        None
    }))
}

fn parts_of(speech: Vec<SpeechSegment>, turns: Arc<[Turn]>) -> Vec<Part> {
    speech.into_iter().map(|speech| Part { speech, turns: turns.clone() }).collect()
}

/// Cut where the speaker changes
fn cut_at_changes(parts: Vec<Part>) -> Vec<Part> {
    let cut = |part: Part| parts_of(assign::split_segments_at_turns(vec![part.speech], &part.turns, 16_000), part.turns);
    parts.into_iter().flat_map(cut).collect()
}

/// Split very long segments at silence boundaries for better transcription quality.
/// Hard cuts at arbitrary sample positions lose words at boundaries. Instead, scan
/// for the lowest-energy window near the target split point and cut there.
fn without_long_parts(parts: Vec<Part>) -> Vec<Part> {
    const MAX_SEGMENT_SAMPLES: usize = 25 * 16000; // 25 seconds at 16kHz
    let split = |part: Part| parts_of(split_segment_at_silence(&part.speech, MAX_SEGMENT_SAMPLES), part.turns);
    parts.into_iter().flat_map(split).collect()
}

async fn until_cancelled() {
    while !RETRANSCRIPTION_CANCELLED.load(Ordering::SeqCst) {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

/// What a company gets at once: several parts with a short pause between them
#[derive(Default)]
struct Piece {
    samples: Vec<f32>,
    parts: Vec<PartOfPiece>,
}

struct PartOfPiece {
    /// Seconds from the start of the piece
    begins: f64,
    /// In the recording
    start_ms: f64,
    turns: Arc<[Turn]>,
}

fn pieces_of(parts: Vec<Part>, longest: usize) -> Vec<Piece> {
    const PAUSE: usize = 16_000 / 2;
    let mut pieces: Vec<Piece> = Vec::new();
    for Part { speech, turns } in parts {
        if pieces.last().is_none_or(|piece| piece.samples.len() + PAUSE + speech.samples.len() > longest) {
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

/// The words of a piece go back to the parts where they were said.
fn texts_of(piece: &Piece, words: &[tinyasr::Word]) -> Vec<TranscribedText> {
    let part_of = |word: &tinyasr::Word| {
        let middle = (word.start + word.end) as f64 / 2.0;
        piece.parts.partition_point(|part| part.begins <= middle).saturating_sub(1)
    };
    let texts = piece.parts.iter().enumerate().flat_map(|(index, part)| {
        let begins = part.begins as f32;
        let here = words.iter().filter(|word| part_of(word) == index);
        let words: Vec<_> = here.map(|word| tinyasr::Word { start: word.start - begins, end: word.end - begins, ..word.clone() }).collect();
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
        pieces_of(without_long_parts(parts), cloud::LONGEST_PIECE)
    } else {
        pieces_of(without_long_parts(cut_at_changes(parts)), 0)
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
    let result = find_speakers(samples, count, cancellation, move |progress| {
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
    assign::split_into_remarks(&timed, turns)
        .into_iter()
        .map(|remark| TranscribedText {
            text: join_words(words[remark.words.clone()].iter()),
            start_ms: timed[remark.words.start].start_s * 1000.0,
            end_ms: timed[remark.words.end - 1].end_s * 1000.0,
            speaker: remark.speaker,
        })
        .collect()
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
fn write_retranscription_metadata(
    folder: &Path,
    meeting_id: &str,
    duration_seconds: f64,
    audio_filename: &str,
) -> Result<()> {
    let metadata_path = folder.join("metadata.json");
    let temp_path = folder.join(".metadata.json.tmp");
    let now = chrono::Utc::now().to_rfc3339();

    // Try to read existing metadata and update it
    let json = if metadata_path.exists() {
        let existing = std::fs::read_to_string(&metadata_path)?;
        let mut value: serde_json::Value = serde_json::from_str(&existing)?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("duration_seconds".to_string(), serde_json::json!(duration_seconds));
            obj.insert("retranscribed_at".to_string(), serde_json::json!(now));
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
            "retranscribed_at": now,
            "duration_seconds": duration_seconds,
            "audio_file": audio_filename,
            "transcript_file": "transcripts.json",
            "status": "completed",
            "source": "retranscription"
        })
    };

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
    fn test_vad_redemption_time_constant() {
        // Batch processing uses 2000ms to bridge natural pauses in full-file VAD
        assert_eq!(VAD_REDEMPTION_TIME_MS, 2000);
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
        let pieces = pieces_of(talked_over(), cloud::LONGEST_PIECE);
        assert_eq!(pieces.iter().map(|piece| piece.samples.len()).collect::<Vec<_>>(), [17 * 16_000]);
        assert_eq!(pieces[0].parts.iter().map(|part| part.begins).collect::<Vec<_>>(), [0.0, 4.5, 13.0]);
        assert_eq!([4.2, 5.0, 12.8, 14.0].map(|second| pieces[0].samples[(second * 16_000.0) as usize]), [0.0, 0.2, 0.0, 0.3]);
        let words = [word("Hello.", 1.0, 2.0), word("Who", 5.5, 6.0), word("comes?", 6.0, 7.0), word("Anna.", 9.5, 10.0), word("Me", 13.0, 13.5), word("too.", 14.0, 14.5)];
        let texts = write_down(nova, &pieces, |_| async { Ok(words.to_vec()) }).await.unwrap();
        assert_eq!(told(&texts), [("spk_0", 11_000.0, "Hello."), ("spk_0", 19_000.0, "Who comes?"), ("spk_1", 23_000.0, "Anna."), (USER, 20_000.0, "Me too.")]);

        // This one tells no times. So it gets every remark alone.
        let pieces = pieces_of(cut_at_changes(talked_over()), 0);
        assert_eq!(pieces.iter().map(|piece| piece.samples.len() / 16_000).collect::<Vec<_>>(), [4, 4, 4, 4]);
        let model = cloud::Model::find("openai/gpt-transcribe").unwrap();
        let texts = write_down(model, &pieces, |i| async move { Ok(vec![word(["One.", "Two.", "Three.", ""][i], 0.0, 4.0)]) }).await.unwrap();
        assert_eq!(told(&texts), [("spk_0", 10_000.0, "One."), ("spk_0", 18_000.0, "Two."), ("spk_1", 22_000.0, "Three.")]);
    }

    #[tokio::test]
    async fn a_company_writes_everything_or_nothing() {
        let groq = cloud::Model::find("groq/whisper-large-v3").unwrap();
        let pieces = pieces_of(talked_over(), 9 * 16_000);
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
            let call = Call::find(&mix, Tracks { microphone, system: others.clone() }, &|| false).unwrap().expect("a call");
            for (speech, wanted, count) in [(call.user, "next quarter", 1), (call.others, "следующий квартал", 2)] {
                let mut text = String::new();
                for part in speech {
                    text += &session.transcribe(part.samples, Some("ru,en")).await.unwrap();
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
        let read = || read_tracks(folder.clone(), audio.clone());
        assert!(!has_tracks().await && read().await.is_none());
        let samples: Vec<f32> = (0..48_000 * 3).map(|i| (i as f32 * 0.02).sin() * 0.2).collect();
        crate::audio::encode::encode_with_tracks(bytemuck::cast_slice(&samples), 48_000, &audio).unwrap();
        assert!(has_tracks().await && read().await.is_some());
        std::fs::write(folder.join("metadata.json"), r#"{"source": "retranscription"}"#).unwrap();
        assert!(has_tracks().await);
        // Somebody has sent the file of a meeting
        std::fs::write(folder.join("metadata.json"), r#"{"source": "import"}"#).unwrap();
        assert!(!has_tracks().await && read().await.is_none());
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
