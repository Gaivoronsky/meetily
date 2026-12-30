use std::sync::{Arc, Mutex};
use tokio::sync::Mutex as AsyncMutex;
use anyhow::Result;
use log::{info, warn, error};
use tauri::{AppHandle, Runtime, Emitter};
use tokio::sync::mpsc;
use serde::{Serialize, Deserialize};
use std::path::PathBuf;

use super::recording_state::AudioChunk;
use super::audio_processing::create_meeting_folder;
use super::incremental_saver::IncrementalAudioSaver;
use crate::meeting_program::Program;

/// Structured transcript segment for JSON export
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub id: String,
    pub text: String,
    pub audio_start_time: f64, // Seconds from recording start
    pub audio_end_time: f64,   // Seconds from recording start
    pub duration: f64,          // Segment duration in seconds
    pub display_time: String,   // Formatted time for display like "[02:15]"
    pub confidence: f32,
    pub sequence_id: u64,
    /// See `TranscriptUpdate`. Only for the interface, never in a file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

/// Meeting metadata structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeetingMetadata {
    pub version: String,
    pub meeting_id: Option<String>,
    pub meeting_name: Option<String>,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub duration_seconds: Option<f64>,
    pub devices: DeviceInfo,
    pub audio_file: String,
    pub transcript_file: String,
    pub sample_rate: u32,
    pub status: String,  // "recording", "completed", "error"
    /// In which the call was held. Missing without a call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<Program>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub microphone: Option<String>,
    pub system_audio: Option<String>,
}

const DISK_PROBLEM: &str = "The sound cannot be saved now. Is the disk full?";
/// The reason is in the log: FFmpeg writes whole pages
const NOT_COMPLETE: &str = "The sound of this recording is not complete.";

type ProblemListener = Box<dyn Fn(Option<&str>) + Send + Sync>;

/// Why the sound of the recording does not reach its folder. Shared with the task that writes it.
#[derive(Default)]
struct Storage {
    problem: Mutex<Option<String>>,
    listener: Mutex<Option<ProblemListener>>,
}

impl Storage {
    /// Tells only what is new. `None`: there is no problem any more.
    fn set(&self, problem: Option<String>) {
        let mut known = self.problem.lock().unwrap_or_else(|e| e.into_inner());
        if *known == problem {
            return;
        }
        *known = problem;
        if let Some(listener) = self.listener.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            listener(known.as_deref());
        }
    }

    /// Everything is on the disk after all. That it is in another folder stays true.
    fn end_disk_problem(&self) {
        if self.problem.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(DISK_PROBLEM) {
            self.set(None);
        }
    }

    fn listen(&self, listener: ProblemListener) {
        let known = self.problem.lock().unwrap_or_else(|e| e.into_inner());
        if known.is_some() {
            listener(known.as_deref());
        }
        *self.listener.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener);
    }
}

/// New recording saver using incremental saving strategy
pub struct RecordingSaver {
    incremental_saver: Option<Arc<AsyncMutex<IncrementalAudioSaver>>>,
    meeting_folder: Option<PathBuf>,
    meeting_name: Option<String>,
    metadata: Option<MeetingMetadata>,
    transcript_segments: Arc<Mutex<Vec<TranscriptSegment>>>,
    is_saving: Arc<Mutex<bool>>,
    /// Where the folder of the meeting can be, the best place first
    folders: Vec<PathBuf>,
    storage: Arc<Storage>,
}

impl RecordingSaver {
    pub fn new() -> Self {
        Self {
            incremental_saver: None,
            meeting_folder: None,
            meeting_name: None,
            metadata: None,
            transcript_segments: Arc::new(Mutex::new(Vec::new())),
            is_saving: Arc::new(Mutex::new(false)),
            folders: vec![super::recording_preferences::get_default_recordings_folder()],
            storage: Arc::default(),
        }
    }

    /// Where the folder of the meeting can be, the best place first
    pub fn set_folders(&mut self, folders: Vec<PathBuf>) {
        self.folders = folders;
    }

    /// Hears when the sound cannot be saved as it should be, and `None` when that is over. At once if it is so already.
    pub fn on_storage_problem(&self, listener: impl Fn(Option<&str>) + Send + Sync + 'static) {
        self.storage.listen(Box::new(listener));
    }

    /// Set the meeting name for this recording session
    pub fn set_meeting_name(&mut self, name: Option<String>) {
        self.meeting_name = name;
    }

    /// Set device information in metadata
    pub fn set_device_info(&mut self, mic_name: Option<String>, sys_name: Option<String>) {
        if let Some(ref mut metadata) = self.metadata {
            metadata.devices.microphone = mic_name;
            metadata.devices.system_audio = sys_name;

            // Write updated metadata to disk if folder exists
            if let Some(folder) = &self.meeting_folder {
                let metadata_clone = metadata.clone();
                if let Err(_) = self.write_metadata(folder, &metadata_clone) {
                    warn!("Failed to update metadata with device info");
                }
            }
        }
    }

    /// Keep the program in which the call is. At once in the folder, so that a recovered recording has it too.
    pub fn set_program(&mut self, program: Program) {
        let Some(metadata) = self.metadata.as_mut().filter(|metadata| metadata.program.as_ref() != Some(&program)) else { return };
        info!("The call of the recording is in {}", program.name);
        metadata.program = Some(program);
        if let (Some(folder), Some(metadata)) = (&self.meeting_folder, &self.metadata) {
            if let Err(e) = self.write_metadata(folder, metadata) {
                warn!("Failed to update metadata with the program: {}", e);
            }
        }
    }

    /// Add or update a structured transcript segment (upserts based on sequence_id)
    /// Also saves incrementally to disk
    pub fn add_transcript_segment(&self, segment: TranscriptSegment) {
        if let Ok(mut segments) = self.transcript_segments.lock() {
            // Check if segment with same sequence_id exists (update it)
            if let Some(existing) = segments.iter_mut().find(|s| s.sequence_id == segment.sequence_id) {
                *existing = segment.clone();
                info!("Updated transcript segment {} (seq: {}) - total segments: {}",
                      segment.id, segment.sequence_id, segments.len());
            } else {
                // New segment, add it
                segments.push(segment.clone());
                info!("Added new transcript segment {} (seq: {}) - total segments: {}",
                      segment.id, segment.sequence_id, segments.len());
            }
        } else {
            error!("Failed to lock transcript segments for adding segment {}", segment.id);
        }

        // NEW: Save incrementally to disk
        if let Some(folder) = &self.meeting_folder {
            if let Err(_) = self.write_transcripts_json(folder) {
                warn!("Failed to write incremental transcript update");
            }
        }
    }

    /// Legacy method for backward compatibility - converts text to basic segment
    pub fn add_transcript_chunk(&self, text: String) {
        let segment = TranscriptSegment {
            id: format!("seg_{}", chrono::Utc::now().timestamp_millis()),
            text,
            audio_start_time: 0.0,
            audio_end_time: 0.0,
            duration: 0.0,
            display_time: "[00:00]".to_string(),
            confidence: 1.0,
            sequence_id: 0,
            source: String::new(),
        };
        self.add_transcript_segment(segment);
    }

    /// Start accumulation with optional incremental saving
    ///
    /// # Arguments
    /// * `auto_save` - If true, creates checkpoints and enables saving. If false, audio chunks are discarded.
    pub fn start_accumulation(
        &mut self,
        auto_save: bool,
        mut receiver: mpsc::UnboundedReceiver<AudioChunk>,
    ) {
        if auto_save {
            info!("Initializing incremental audio saver for recording (auto-save ENABLED)");
        } else {
            info!("Starting recording without audio saving (auto-save DISABLED - transcripts only)");
        }

        // Initialize meeting folder and incremental saver ONLY if auto_save is enabled
        if auto_save {
            if let Some(name) = self.meeting_name.clone() {
                match self.initialize_meeting_folder(&name, true) {
                    Ok(()) => info!("Successfully initialized meeting folder with checkpoints"),
                    Err(_) => {
                        error!("Failed to initialize recording storage");
                        // The text of the meeting does not need the folder, so the recording goes on
                        self.storage.set(Some("The sound is not saved: no folder for it can be created".to_string()));
                    }
                }
            }
        } else {
            // When auto_save is false, still create meeting folder for transcripts/metadata
            // but skip .checkpoints directory
            if let Some(name) = self.meeting_name.clone() {
                match self.initialize_meeting_folder(&name, false) {
                    Ok(()) => info!("Successfully initialized meeting folder (transcripts only)"),
                    Err(_) => {
                        error!("Failed to initialize recording storage");
                    }
                }
            }
        }

        // Start accumulation task
        let is_saving_clone = self.is_saving.clone();
        let incremental_saver_arc = self.incremental_saver.clone();
        let storage = self.storage.clone();
        let save_audio = auto_save;

        tokio::spawn(async move {
            info!("Recording saver accumulation task started (save_audio: {})", save_audio);
            let mut has_failed = false;

            while let Some(chunk) = receiver.recv().await {
                // Check if we should continue
                let should_continue = if let Ok(is_saving) = is_saving_clone.lock() {
                    *is_saving
                } else {
                    false
                };

                if !should_continue {
                    break;
                }

                // Only process audio chunks if auto_save is enabled
                if save_audio {
                    // Add chunk to incremental saver
                    if let Some(saver_arc) = &incremental_saver_arc {
                        let mut saver_guard = saver_arc.lock().await;
                        let checkpoints = saver_guard.get_checkpoint_count();
                        if saver_guard.add_chunk(chunk).is_err() {
                            error!("Failed to add chunk to incremental saver");
                            has_failed = true;
                            storage.set(Some(DISK_PROBLEM.to_string()));
                        } else if has_failed && saver_guard.get_checkpoint_count() > checkpoints {
                            has_failed = false;
                            storage.set(None);
                        }
                    } else {
                        error!("Incremental saver not available while accumulating");
                    }
                } else {
                    // auto_save is false: discard audio chunk (no-op)
                    // Transcription already happened in the pipeline before this point
                }
            }

            info!("Recording saver accumulation task ended");
        });

        // Set saving flag
        if let Ok(mut is_saving) = self.is_saving.lock() {
            *is_saving = true;
        }
    }

    /// Create the meeting folder in the first place that takes it, and tell if that is not the right one.
    fn initialize_meeting_folder(&mut self, meeting_name: &str, create_checkpoints: bool) -> Result<()> {
        let mut result = Err(anyhow::anyhow!("There is no place for recordings"));
        for (index, base_folder) in self.folders.clone().iter().enumerate() {
            result = self.initialize_meeting_folder_in(base_folder, meeting_name, create_checkpoints);
            match &result {
                Ok(()) if index > 0 => {
                    self.storage.set(Some(format!("Your recordings folder is not available. Saved in {}", base_folder.display())));
                }
                Ok(()) => {}
                Err(e) => {
                    warn!("The folder of the meeting cannot be created in place {}: {}", index + 1, e);
                    continue;
                }
            }
            break;
        }
        result
    }

    /// Initialize meeting folder structure and metadata
    ///
    /// # Arguments
    /// * `base_folder` - Folder of all recordings
    /// * `meeting_name` - Name of the meeting
    /// * `create_checkpoints` - Whether to create .checkpoints/ directory and IncrementalAudioSaver
    fn initialize_meeting_folder_in(&mut self, base_folder: &PathBuf, meeting_name: &str, create_checkpoints: bool) -> Result<()> {
        // Create meeting folder structure (with or without .checkpoints/ subdirectory)
        let meeting_folder = create_meeting_folder(base_folder, meeting_name, create_checkpoints)?;

        // Only initialize incremental saver if checkpoints are needed (auto_save is true)
        if create_checkpoints {
            let incremental_saver = IncrementalAudioSaver::new(meeting_folder.clone(), 48000)?;
            self.incremental_saver = Some(Arc::new(AsyncMutex::new(incremental_saver)));
            info!("Incremental audio saver initialized");
        } else {
            info!("⚠️  Skipped incremental audio saver (auto-save disabled)");
        }

        // Create initial metadata
        let metadata = MeetingMetadata {
            version: "1.0".to_string(),
            meeting_id: None,  // Will be set by backend
            meeting_name: Some(meeting_name.to_string()),
            created_at: chrono::Utc::now().to_rfc3339(),
            completed_at: None,
            duration_seconds: None,
            devices: DeviceInfo {
                microphone: None,  // Could be enhanced to store actual device names
                system_audio: None,
            },
            audio_file: if create_checkpoints { "audio.mp4".to_string() } else { "".to_string() },
            transcript_file: "transcripts.json".to_string(),
            sample_rate: 48000,
            status: "recording".to_string(),
            program: None,
        };

        // Write initial metadata.json
        self.write_metadata(&meeting_folder, &metadata)?;

        self.meeting_folder = Some(meeting_folder);
        self.metadata = Some(metadata);

        Ok(())
    }

    /// Write metadata.json to disk (atomic write with temp file)
    fn write_metadata(&self, folder: &PathBuf, metadata: &MeetingMetadata) -> Result<()> {
        let metadata_path = folder.join("metadata.json");
        let temp_path = folder.join(".metadata.json.tmp");

        let json_string = serde_json::to_string_pretty(metadata)?;
        std::fs::write(&temp_path, json_string)?;
        std::fs::rename(&temp_path, &metadata_path)?;  // Atomic

        Ok(())
    }

    /// Write transcripts.json to disk (atomic write with temp file and validation)
    fn write_transcripts_json(&self, folder: &PathBuf) -> Result<()> {
        // Clone segments to avoid holding lock during I/O
        let mut segments_clone = if let Ok(segments) = self.transcript_segments.lock() {
            segments.clone()
        } else {
            error!("Failed to lock transcript segments for writing");
            return Err(anyhow::anyhow!("Failed to lock transcript segments"));
        };

        // A guess for the running recording. In a file it would look like a speaker.
        segments_clone.iter_mut().for_each(|segment| segment.source.clear());

        info!("Writing {} transcript segments to JSON", segments_clone.len());

        let transcript_path = folder.join("transcripts.json");
        let temp_path = folder.join(".transcripts.json.tmp");

        // Create JSON structure
        let json = serde_json::json!({
            "version": "1.0",
            "segments": segments_clone,
            "last_updated": chrono::Utc::now().to_rfc3339(),
            "total_segments": segments_clone.len()
        });

        // Serialize to pretty JSON string
        let json_string = serde_json::to_string_pretty(&json)
            .map_err(|e| {
                error!("Failed to serialize transcripts to JSON: {}", e);
                anyhow::anyhow!("JSON serialization failed: {}", e)
            })?;

        // Write to temp file with error handling
        std::fs::write(&temp_path, &json_string)
            .map_err(|e| {
                error!("Failed to write transcript temp file");
                anyhow::anyhow!("Failed to write temp file: {}", e)
            })?;

        // Verify temp file was written correctly
        if !temp_path.exists() {
            error!("Temp transcript file does not exist after write");
            return Err(anyhow::anyhow!("Temp file verification failed"));
        }

        // Atomic rename
        std::fs::rename(&temp_path, &transcript_path)
            .map_err(|e| {
                error!("Failed to replace transcript file");
                anyhow::anyhow!("Failed to rename transcript file: {}", e)
            })?;

        info!("✅ Successfully wrote transcripts.json with {} segments", segments_clone.len());
        Ok(())
    }

    // in frontend/src-tauri/src/audio/recording_saver.rs
    pub fn get_stats(&self) -> (usize, u32) {
        if let Some(ref saver) = self.incremental_saver {
            if let Ok(guard) = saver.try_lock() {
                (guard.get_checkpoint_count() as usize, 48000)
            } else {
                (0, 48000)
            }
        } else {
            (0, 48000)
        }
    }

    /// Stop and save using incremental saving approach
    ///
    /// # Arguments
    /// * `app` - Tauri app handle for emitting events
    /// * `recording_duration` - Actual recording duration in seconds (from RecordingState)
    pub async fn stop_and_save<R: Runtime>(
        &mut self,
        app: &AppHandle<R>,
        recording_duration: Option<f64>
    ) -> Result<Option<String>, String> {
        let finished = self.finish_files(recording_duration).await;
        if finished.is_err() {
            self.storage.set(Some(NOT_COMPLETE.to_string()));
        }
        let Some(final_audio_path) = finished? else {
            return Ok(None);
        };
        self.storage.end_disk_problem();

        // Emit save event with audio and transcript paths
        let save_event = serde_json::json!({
            "audio_file": final_audio_path.to_string_lossy(),
            "transcript_file": self.meeting_folder.as_ref()
                .map(|f| f.join("transcripts.json").to_string_lossy().to_string()),
            "meeting_name": self.meeting_name,
            "meeting_folder": self.meeting_folder.as_ref()
                .map(|f| f.to_string_lossy().to_string())
        });

        if let Err(e) = app.emit("recording-saved", &save_event) {
            warn!("Failed to emit recording-saved event: {}", e);
        }

        // Clean up transcript segments
        if let Ok(mut segments) = self.transcript_segments.lock() {
            segments.clear();
        }

        Ok(Some(final_audio_path.to_string_lossy().to_string()))
    }

    /// Write what is only in the memory into a checkpoint. The checkpoints stay, because a recovery joins them.
    pub fn keep(&self) -> impl std::future::Future<Output = ()> {
        let saver = self.incremental_saver.clone();
        async move {
            // Give time for final chunks
            tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;
            if let Some(saver) = saver {
                if let Err(e) = saver.lock().await.save_rest() {
                    error!("The end of the interrupted recording is lost: {}", e);
                }
            }
        }
    }

    /// Finish the files of a discarded recording and move its folder to the Trash.
    /// Returns whether that worked, or `None` without a folder.
    pub async fn discard(&mut self) -> Option<bool> {
        let folder = self.meeting_folder.clone()?;
        // The audio should be playable in the Trash
        if let Err(e) = self.finish_files(None).await {
            warn!("The files of the discarded recording are not complete: {}", e);
        }
        #[cfg(target_os = "macos")]
        match move_to_trash(&folder) {
            Ok(()) => {
                info!("The discarded recording is in the Trash");
                Some(true)
            }
            Err(e) => {
                error!("The discarded recording stays in its folder: {}", e);
                Some(false)
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = folder;
            info!("The discarded recording stays in its folder");
            Some(false)
        }
    }

    /// Finalize audio, transcripts and metadata. `None` if the audio was not saved.
    async fn finish_files(&mut self, recording_duration: Option<f64>) -> Result<Option<PathBuf>, String> {
        info!("Stopping recording saver");

        // Stop accumulation
        if let Ok(mut is_saving) = self.is_saving.lock() {
            *is_saving = false;
        }

        // Give time for final chunks
        tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;

        // Check if incremental saver exists (indicates auto_save was enabled)
        let should_save_audio = self.incremental_saver.is_some();

        if !should_save_audio {
            info!("⚠️  No audio saver initialized (auto-save was disabled) - skipping audio finalization");
            info!("✅ Transcripts and metadata already saved incrementally");
            return Ok(None);
        }

        // Finalize incremental saver (merge checkpoints into final audio.mp4)
        let final_audio_path = if let Some(saver_arc) = &self.incremental_saver {
            let mut saver = saver_arc.lock().await;
            match saver.finalize().await {
                Ok(path) => {
                    info!("Successfully finalized audio");
                    path
                }
                Err(e) => {
                    error!("Failed to finalize incremental saver");
                    return Err(format!("Failed to finalize audio: {}", e));
                }
            }
        } else {
            error!("No incremental saver initialized - cannot save recording");
            return Err("No incremental saver initialized".to_string());
        };

        // Save final transcripts.json with validation
        if let Some(folder) = &self.meeting_folder {
            if let Err(e) = self.write_transcripts_json(folder) {
                error!("Failed to write final transcripts");
                return Err(format!("Failed to save transcripts: {}", e));
            }

            // Verify transcripts were written correctly
            let transcript_path = folder.join("transcripts.json");
            if !transcript_path.exists() {
                error!("Transcript file was not created");
                return Err("Transcript file verification failed".to_string());
            }
            info!("Transcripts saved and verified");
        }

        // Update metadata to completed status with actual recording duration
        if let (Some(folder), Some(mut metadata)) = (&self.meeting_folder, self.metadata.clone()) {
            metadata.status = "completed".to_string();
            metadata.completed_at = Some(chrono::Utc::now().to_rfc3339());

            // Use actual recording duration from RecordingState (more accurate than transcript segments)
            // Falls back to last transcript segment if duration not provided
            metadata.duration_seconds = recording_duration.or_else(|| {
                if let Ok(segments) = self.transcript_segments.lock() {
                    segments.last().map(|seg| seg.audio_end_time)
                } else {
                    None
                }
            });

            if let Err(e) = self.write_metadata(folder, &metadata) {
                error!("Failed to update metadata to completed");
                return Err(format!("Failed to update metadata: {}", e));
            }

            info!("✅ Metadata updated with duration: {:?}s", metadata.duration_seconds);
        }

        Ok(Some(final_audio_path))
    }

    /// Get the meeting folder path (for passing to backend)
    pub fn get_meeting_folder(&self) -> Option<&PathBuf> {
        self.meeting_folder.as_ref()
    }

    /// Get accumulated transcript segments (for reload sync)
    pub fn get_transcript_segments(&self) -> Vec<TranscriptSegment> {
        if let Ok(segments) = self.transcript_segments.lock() {
            segments.clone()
        } else {
            Vec::new()
        }
    }

    /// Get meeting name (for reload sync)
    pub fn get_meeting_name(&self) -> Option<String> {
        self.meeting_name.clone()
    }
}

/// Never deletes: if the Trash does not take the folder or the file, it stays where it is.
#[cfg(target_os = "macos")]
pub(super) fn move_to_trash(folder: &std::path::Path) -> Result<(), String> {
    use objc2_foundation::{NSFileManager, NSURL};
    objc2::rc::autoreleasepool(|_| {
        let url = if folder.is_file() { NSURL::from_file_path(folder) } else { NSURL::from_directory_path(folder) };
        let url = url.ok_or("The path is not valid")?;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            // The description has the name of the folder
            .map_err(|e| format!("{} {}", e.domain(), e.code()))
    })
}

impl Default for RecordingSaver {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod storage_tests {
    use super::*;

    /// A saver for these places, and what it tells
    fn saver(folders: Vec<PathBuf>) -> (RecordingSaver, Arc<Mutex<Vec<Option<String>>>>) {
        let mut saver = RecordingSaver::new();
        saver.set_folders(folders);
        saver.set_meeting_name(Some("Talk".into()));
        (saver, Arc::default())
    }

    fn listen(saver: &RecordingSaver, told: &Arc<Mutex<Vec<Option<String>>>>) {
        let told = told.clone();
        saver.on_storage_problem(move |problem| told.lock().unwrap().push(problem.map(str::to_string)));
    }

    #[tokio::test]
    async fn a_recording_goes_to_the_next_place_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        // A file where the folder should be
        let (blocked, second) = (dir.path().join("blocked"), dir.path().join("second"));
        std::fs::write(&blocked, "").unwrap();
        let (mut saver, told) = saver(vec![blocked, second.clone()]);
        let (sender, receiver) = mpsc::unbounded_channel();
        saver.start_accumulation(true, receiver);
        // The interface listens only after the start
        listen(&saver, &told);
        assert!(saver.get_meeting_folder().unwrap().starts_with(&second));
        assert!(told.lock().unwrap()[0].as_ref().unwrap().contains("second"));

        let chunk = AudioChunk {
            data: vec![0.1; 48000], sample_rate: 48000, timestamp: 0.0, chunk_id: 0,
            device_type: super::super::recording_state::DeviceType::Microphone, source: None, apart: None,
        };
        sender.send(chunk).unwrap();
        drop(sender);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(saver.finish_files(None).await.unwrap().unwrap().exists());
    }

    #[tokio::test]
    async fn the_program_of_the_call_is_in_the_folder_at_once() {
        use crate::meeting_program::of_recording;
        let dir = tempfile::tempdir().unwrap();
        let (mut saver, _) = saver(vec![dir.path().to_path_buf()]);
        saver.start_accumulation(false, mpsc::unbounded_channel().1);
        let folder = saver.get_meeting_folder().unwrap().clone();
        let file = || std::fs::read_to_string(folder.join("metadata.json")).unwrap();
        assert!(of_recording(&folder).is_none() && !file().contains("program"));
        let program = |id: &str, name: &str| Program { id: id.into(), name: name.into() };
        // A short call first, then the longer one
        for next in [program("ru.keepcoder.Telegram", "Telegram"), program("us.zoom.xos", "Zoom")] {
            saver.set_program(next.clone());
            assert_eq!(of_recording(&folder), Some(next));
        }
        // Later changes keep it, and the same one is not written again
        saver.set_device_info(Some("Microphone".into()), None);
        assert_eq!(of_recording(&folder), Some(program("us.zoom.xos", "Zoom")));
        std::fs::remove_file(folder.join("metadata.json")).unwrap();
        saver.set_program(program("us.zoom.xos", "Zoom"));
        assert!(!folder.join("metadata.json").exists());
        // An older recording
        let about: MeetingMetadata = serde_json::from_value(serde_json::json!({
            "version": "1.0", "created_at": "", "devices": {}, "audio_file": "", "transcript_file": "", "sample_rate": 48000, "status": "completed",
        })).unwrap();
        assert_eq!(about.program, None);
    }

    #[tokio::test]
    async fn sound_without_a_place_is_not_lost_silently() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("blocked");
        std::fs::write(&blocked, "").unwrap();
        let (mut saver, told) = saver(vec![blocked]);
        saver.start_accumulation(true, mpsc::unbounded_channel().1);
        listen(&saver, &told);
        assert!(saver.get_meeting_folder().is_none());
        assert!(told.lock().unwrap()[0].as_ref().unwrap().contains("not saved"));
    }

    #[test]
    fn a_problem_is_told_once_and_its_end_too() {
        let (saver, told) = saver(Vec::new());
        listen(&saver, &told);
        for problem in [None, Some(DISK_PROBLEM), Some(DISK_PROBLEM), None, None] {
            saver.storage.set(problem.map(str::to_string));
        }
        assert_eq!(*told.lock().unwrap(), [Some(DISK_PROBLEM.to_string()), None]);
        // The end of the recording was saved
        saver.storage.set(Some(DISK_PROBLEM.to_string()));
        saver.storage.end_disk_problem();
        saver.storage.set(Some("Saved in another folder".to_string()));
        saver.storage.end_disk_problem();
        assert_eq!(told.lock().unwrap()[3..], [None, Some("Saved in another folder".to_string())]);
    }
}

#[cfg(test)]
mod discard_tests {
    use super::*;

    fn saver_with_folder(folder: &std::path::Path) -> RecordingSaver {
        let mut saver = RecordingSaver::new();
        saver.meeting_folder = Some(folder.to_path_buf());
        saver
    }

    #[tokio::test]
    async fn without_audio_there_is_nothing_to_finish() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(saver_with_folder(dir.path()).finish_files(None).await, Ok(None));
    }

    #[test]
    fn a_reloaded_page_gets_the_sources_of_phrases_but_no_file_does() {
        let dir = tempfile::tempdir().unwrap();
        let saver = saver_with_folder(dir.path());
        saver.add_transcript_segment(TranscriptSegment {
            id: "seg_1".into(), text: "Hello".into(), audio_start_time: 0.0, audio_end_time: 1.0, duration: 1.0,
            display_time: "10:00:00".into(), confidence: 1.0, sequence_id: 1, source: "system".into(),
        });
        assert_eq!(saver.get_transcript_segments()[0].source, "system");
        let file = std::fs::read_to_string(dir.path().join("transcripts.json")).unwrap();
        assert!(file.contains("Hello") && !file.contains("source"));
    }

    #[tokio::test]
    async fn an_interrupted_recording_can_be_recovered_to_its_end() {
        use super::super::incremental_saver::recover_audio_from_checkpoints;
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".checkpoints")).unwrap();
        let mut saver = saver_with_folder(dir.path());
        let audio = IncrementalAudioSaver::new(dir.path().to_path_buf(), 48000).unwrap();
        saver.incremental_saver = Some(Arc::new(AsyncMutex::new(audio)));
        // Shorter than the time between two checkpoints
        let chunk = AudioChunk {
            data: (0..48000 * 7).map(|i| (i as f32 * 0.05).sin() * 0.3).collect(), sample_rate: 48000, timestamp: 0.0, chunk_id: 0,
            device_type: super::super::recording_state::DeviceType::Microphone, source: None, apart: None,
        };
        saver.incremental_saver.as_ref().unwrap().lock().await.add_chunk(chunk).unwrap();
        let kept = saver.keep();
        // A device that does not stop can still hold the rest of the recording
        drop(saver);
        kept.await;
        let folder = dir.path().to_string_lossy().to_string();
        assert_eq!(recover_audio_from_checkpoints(folder, 48000).await.unwrap().status, "success");
        let sound = crate::audio::decoder::decode_audio_file(&dir.path().join("audio.mp4")).unwrap();
        assert!((sound.duration_seconds - 7.0).abs() < 0.2, "{}", sound.duration_seconds);
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn a_folder_that_cannot_go_to_the_trash_is_not_a_crash() {
        let missing = tempfile::tempdir().unwrap().path().join("missing");
        assert!(move_to_trash(&missing).is_err());
        saver_with_folder(&missing).discard().await;
        // A recording whose folder was never created
        RecordingSaver::new().discard().await;
    }
}
