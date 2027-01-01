use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::mpsc;
use anyhow::Result;

use super::devices::AudioDevice;
use super::buffer_pool::AudioBufferPool;
use super::sources::Source;

/// Device type for audio chunks
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceType {
    Microphone,
    System,
}

/// Audio chunk with metadata for processing
#[derive(Debug, Clone)]
pub struct AudioChunk {
    pub data: Vec<f32>,
    pub sample_rate: u32,
    pub timestamp: f64,
    pub chunk_id: u64,
    pub device_type: DeviceType,
    /// Who is heard in a phrase for the transcription, if that is clear
    pub source: Option<Source>,
    /// The microphone and the system in turn, before they were mixed. Only for the file of the recording.
    pub apart: Option<Vec<f32>>,
}

/// Processed audio chunk (post-VAD) for recording
#[derive(Debug, Clone)]
pub struct ProcessedAudioChunk {
    pub data: Vec<f32>,
    pub sample_rate: u32,
    pub timestamp: f64,
    pub device_type: DeviceType,
}

/// Comprehensive error types for audio system
#[derive(Debug, Clone)]
pub enum AudioError {
    DeviceDisconnected,
    StreamFailed,
    #[cfg(target_os = "linux")]
    LinuxCapture(String),
    ProcessingFailed,
    TranscriptionFailed,
    ChannelClosed,
    InitializationFailed,
    ConfigurationError,
    PermissionDenied,
    BufferOverflow,
    SampleRateUnsupported,
}

impl AudioError {
    /// Check if error is recoverable (can attempt reconnection)
    pub fn is_recoverable(&self) -> bool {
        match self {
            // Device disconnect is now recoverable - we can attempt reconnection
            AudioError::DeviceDisconnected => true,
            AudioError::StreamFailed => true,
            #[cfg(target_os = "linux")]
            AudioError::LinuxCapture(_) => true,
            AudioError::ProcessingFailed => true,
            AudioError::TranscriptionFailed => true,
            AudioError::ChannelClosed => false,
            AudioError::InitializationFailed => false,
            AudioError::ConfigurationError => false,
            AudioError::PermissionDenied => false,
            AudioError::BufferOverflow => true,
            AudioError::SampleRateUnsupported => false,
        }
    }

    /// Get user-friendly error message
    pub fn user_message(&self) -> &str {
        match self {
            AudioError::DeviceDisconnected => "The audio device was disconnected",
            AudioError::StreamFailed => "The audio device does not work any more",
            #[cfg(target_os = "linux")]
            AudioError::LinuxCapture(message) => message,
            AudioError::ProcessingFailed => "The sound could not be processed",
            AudioError::TranscriptionFailed => "The speech could not be transcribed",
            AudioError::ChannelClosed => "The sound does not reach the recording any more",
            AudioError::InitializationFailed => "The audio devices could not be opened",
            AudioError::ConfigurationError => "The audio device does not work with these settings",
            AudioError::PermissionDenied => "Tandem may not use the microphone",
            AudioError::BufferOverflow => "A moment of the sound is missing",
            AudioError::SampleRateUnsupported => "The sound of the audio device cannot be used",
        }
    }
}

/// Recording statistics
#[derive(Debug, Default)]
pub struct RecordingStats {
    pub chunks_processed: u64,
    pub total_duration: f64,
    pub last_activity: Option<Instant>,
}

/// Unified state management for audio recording
pub struct RecordingState {
    #[cfg(target_os = "linux")]
    pub(crate) capture_cancel: Mutex<Arc<AtomicBool>>,
    // Core recording state
    is_recording: AtomicBool,
    is_paused: AtomicBool,
    /// Tells `rests`
    #[cfg(target_os = "macos")]
    rest: tokio::sync::Notify,

    // Audio devices
    microphone_device: Mutex<Option<Arc<AudioDevice>>>,
    system_device: Mutex<Option<Arc<AudioDevice>>>,
    /// Counts the streams that have replaced the first one
    microphone_changes: AtomicU32,

    // Audio pipeline
    audio_sender: Mutex<Option<mpsc::UnboundedSender<AudioChunk>>>,

    // Memory optimization
    buffer_pool: AudioBufferPool,

    // Error handling
    error_count: AtomicU32,
    recoverable_error_count: AtomicU32,
    last_error: Mutex<Option<AudioError>>,
    error_callback: Mutex<Option<Box<dyn Fn(&AudioError) + Send + Sync>>>,

    // Statistics
    stats: Mutex<RecordingStats>,

    // Recording start time for accurate timestamps
    recording_start: Mutex<Option<Instant>>,
    // Pause time tracking
    pause_start: Mutex<Option<Instant>>,
    total_pause_duration: Mutex<std::time::Duration>,
    /// How loud a microphone was made until its stream was closed. After a pause its next stream goes on with that.
    #[cfg(target_os = "macos")]
    loudness: Mutex<Option<(String, super::audio_processing::LoudnessNormalizer)>>,
}

impl RecordingState {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            #[cfg(target_os = "linux")]
            capture_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            is_recording: AtomicBool::new(false),
            is_paused: AtomicBool::new(false),
            #[cfg(target_os = "macos")]
            rest: tokio::sync::Notify::new(),
            microphone_device: Mutex::new(None),
            system_device: Mutex::new(None),
            microphone_changes: AtomicU32::new(0),
            audio_sender: Mutex::new(None),
            buffer_pool: AudioBufferPool::new(16, 48000), // Pool of 16 buffers with 48kHz samples capacity
            error_count: AtomicU32::new(0),
            recoverable_error_count: AtomicU32::new(0),
            last_error: Mutex::new(None),
            error_callback: Mutex::new(None),
            stats: Mutex::new(RecordingStats::default()),
            recording_start: Mutex::new(None),
            pause_start: Mutex::new(None),
            total_pause_duration: Mutex::new(std::time::Duration::ZERO),
            #[cfg(target_os = "macos")]
            loudness: Mutex::new(None),
        })
    }

    // Recording control
    pub fn start_recording(&self) -> Result<()> {
        self.is_recording.store(true, Ordering::SeqCst);
        *self.recording_start.lock().unwrap() = Some(Instant::now());
        self.error_count.store(0, Ordering::SeqCst);
        self.recoverable_error_count.store(0, Ordering::SeqCst);
        *self.last_error.lock().unwrap() = None;
        Ok(())
    }

    pub fn stop_recording(&self) {
        self.is_recording.store(false, Ordering::SeqCst);
        self.is_paused.store(false, Ordering::SeqCst);
        // Clear pause tracking when stopping
        *self.pause_start.lock().unwrap() = None;
        // CRITICAL: Clear audio sender to close the pipeline channel
        // This ensures the pipeline loop exits properly after processing all chunks
        *self.audio_sender.lock().unwrap() = None;
        // CRITICAL: Clear device references to release microphone/speaker
        // Without this, Arc<AudioDevice> references persist and keep the mic active
        *self.microphone_device.lock().unwrap() = None;
        *self.system_device.lock().unwrap() = None;
        #[cfg(target_os = "macos")]
        self.rest.notify_waiters();
        log::info!("Recording stopped, device references cleared");
    }

    pub fn pause_recording(&self) -> Result<()> {
        if !self.is_recording() {
            return Err(anyhow::anyhow!("Cannot pause when not recording"));
        }
        if self.is_paused() {
            return Err(anyhow::anyhow!("Recording is already paused"));
        }

        // Under the lock, so that sound that is just coming in does not end this pause. The last one still goes on if no
        // device has sent anything since.
        let mut pause_start = self.pause_start.lock().unwrap();
        self.is_paused.store(true, Ordering::SeqCst);
        pause_start.get_or_insert_with(Instant::now);
        #[cfg(target_os = "macos")]
        self.rest.notify_waiters();
        log::info!("Recording paused");
        Ok(())
    }

    pub fn resume_recording(&self) -> Result<()> {
        if !self.is_recording() {
            return Err(anyhow::anyhow!("Cannot resume when not recording"));
        }
        if !self.is_paused() {
            return Err(anyhow::anyhow!("Recording is not paused"));
        }

        // On macOS the devices only open now. The time goes on with their first sound, so that it stays that of the file.
        #[cfg(not(target_os = "macos"))]
        self.end_pause();

        self.is_paused.store(false, Ordering::SeqCst);
        Ok(())
    }

    /// Calculate pause duration and add to total. Without a pause it does nothing.
    fn end_pause(&self) {
        // Whoever reads the time holds the same lock, and never sees a pause that is counted nowhere
        let mut pause_start = self.pause_start.lock().unwrap();
        if cfg!(target_os = "macos") && self.is_paused() {
            return;
        }
        if let Some(pause_duration) = pause_start.take().map(|start| start.elapsed()) {
            *self.total_pause_duration.lock().unwrap() += pause_duration;
            log::info!("Recording resumed after pause of {:.2}s", pause_duration.as_secs_f64());
            crate::recording_window::time_goes_on();
        }
    }

    /// After a pause, until a device sends its first sound. The time stands still as long.
    #[cfg(target_os = "macos")]
    pub fn waits_for_sound(&self) -> bool {
        let pause_start = self.pause_start.lock().unwrap();
        pause_start.is_some() && !self.is_paused()
    }

    pub fn is_recording(&self) -> bool {
        self.is_recording.load(Ordering::SeqCst)
    }

    pub fn is_paused(&self) -> bool {
        self.is_paused.load(Ordering::SeqCst)
    }

    pub fn is_active(&self) -> bool {
        self.is_recording() && !self.is_paused()
    }

    /// Returns as soon as the recording is paused or over.
    #[cfg(target_os = "macos")]
    pub(super) async fn rests(&self) {
        loop {
            // Before the look, so that nothing is missed between the two
            let change = self.rest.notified();
            if !self.is_active() {
                return;
            }
            change.await;
        }
    }

    // Device management
    pub fn set_microphone_device(&self, device: Arc<AudioDevice>) {
        *self.microphone_device.lock().unwrap() = Some(device);
    }

    pub fn set_system_device(&self, device: Arc<AudioDevice>) {
        *self.system_device.lock().unwrap() = Some(device);
    }

    pub fn get_microphone_device(&self) -> Option<Arc<AudioDevice>> {
        self.microphone_device.lock().unwrap().clone()
    }

    pub fn get_system_device(&self) -> Option<Arc<AudioDevice>> {
        self.system_device.lock().unwrap().clone()
    }

    pub(super) fn count_microphone_change(&self) {
        self.microphone_changes.fetch_add(1, Ordering::SeqCst);
    }

    /// Whoever replaces a lost microphone sees by this number whether another stream has come meanwhile.
    pub(super) fn microphone_changes(&self) -> u32 {
        self.microphone_changes.load(Ordering::SeqCst)
    }

    // Audio pipeline management
    pub fn set_audio_sender(&self, sender: mpsc::UnboundedSender<AudioChunk>) {
        *self.audio_sender.lock().unwrap() = Some(sender);
    }

    pub fn send_audio_chunk(&self, chunk: AudioChunk) -> Result<()> {
        // Don't send audio chunks when paused
        if self.is_paused() {
            return Ok(()); // Silently discard chunks while paused
        }
        #[cfg(target_os = "macos")]
        self.end_pause();

        if let Some(sender) = self.audio_sender.lock().unwrap().as_ref() {
            sender.send(chunk).map_err(|_| anyhow::anyhow!("Failed to send audio chunk"))?;

            // Update statistics
            let mut stats = self.stats.lock().unwrap();
            stats.chunks_processed += 1;
            stats.last_activity = Some(Instant::now());
            Ok(())
        } else {
            // Return an error when no sender is available (pipeline not ready)
            Err(anyhow::anyhow!("Audio pipeline not ready - no sender available"))
        }
    }

    // Error handling
    pub fn set_error_callback<F>(&self, callback: F)
    where
        F: Fn(&AudioError) + Send + Sync + 'static,
    {
        *self.error_callback.lock().unwrap() = Some(Box::new(callback));
    }

    pub fn report_error(&self, error: AudioError) {
        #[cfg(target_os = "linux")]
        let supervisor_managed = matches!(&error, AudioError::LinuxCapture(_));
        #[cfg(not(target_os = "linux"))]
        let supervisor_managed = false;

        let count = if supervisor_managed {
            // Native recovery and total-loss shutdown belong to the Linux supervisor.
            log::warn!("Supervisor-managed audio error: {:?}", error);
            0
        } else {
            let count = self.error_count.fetch_add(1, Ordering::SeqCst) + 1;

            // Track recoverable vs non-recoverable errors separately
            if error.is_recoverable() {
                let recoverable_count = self.recoverable_error_count.fetch_add(1, Ordering::SeqCst) + 1;
                log::warn!("Recoverable audio error ({}): {:?}", recoverable_count, error);

                // Allow more recoverable errors before stopping
                if recoverable_count >= 10 {
                    log::error!("Too many recoverable errors ({}), stopping recording", recoverable_count);
                    self.stop_recording();
                }
            } else {
                log::error!("Non-recoverable audio error: {:?}", error);
                // Stop immediately for non-recoverable errors
                self.stop_recording();
            }
            count
        };

        *self.last_error.lock().unwrap() = Some(error.clone());

        // Call error callback if set
        if let Some(callback) = self.error_callback.lock().unwrap().as_ref() {
            callback(&error);
        }

        // Fallback: stop recording after too many total errors
        if count >= 15 {
            log::error!("Too many total audio errors ({}), stopping recording", count);
            self.stop_recording();
        }
    }

    pub fn get_error_count(&self) -> u32 {
        self.error_count.load(Ordering::SeqCst)
    }

    pub fn get_recoverable_error_count(&self) -> u32 {
        self.recoverable_error_count.load(Ordering::SeqCst)
    }

    pub fn get_last_error(&self) -> Option<AudioError> {
        self.last_error.lock().unwrap().clone()
    }

    pub fn has_fatal_error(&self) -> bool {
        if let Some(error) = &*self.last_error.lock().unwrap() {
            !error.is_recoverable() && self.error_count.load(Ordering::SeqCst) > 0
        } else {
            false
        }
    }

    // Statistics
    pub fn get_stats(&self) -> RecordingStats {
        self.stats.lock().unwrap().clone()
    }

    pub fn get_recording_duration(&self) -> Option<f64> {
        self.recording_start
            .lock()
            .unwrap()
            .map(|start| start.elapsed().as_secs_f64())
    }

    pub fn get_active_recording_duration(&self) -> Option<f64> {
        self.recording_start.lock().unwrap().map(|start| {
            let pause_start = self.pause_start.lock().unwrap();
            let total_duration = start.elapsed().as_secs_f64();
            let pause_duration = self.get_total_pause_duration();
            let current_pause = pause_start.map(|p| p.elapsed().as_secs_f64()).unwrap_or(0.0);
            total_duration - pause_duration - current_pause
        })
    }

    pub fn get_total_pause_duration(&self) -> f64 {
        self.total_pause_duration.lock().unwrap().as_secs_f64()
    }

    pub fn get_current_pause_duration(&self) -> Option<f64> {
        if self.is_paused() {
            self.pause_start
                .lock()
                .unwrap()
                .map(|start| start.elapsed().as_secs_f64())
        } else {
            None
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn keep_loudness(&self, microphone: &str, loudness: super::audio_processing::LoudnessNormalizer) {
        *self.loudness.lock().unwrap() = Some((microphone.to_string(), loudness));
    }

    /// `None` for another microphone: its voice has another loudness.
    #[cfg(target_os = "macos")]
    pub(super) fn take_loudness(&self, microphone: &str) -> Option<super::audio_processing::LoudnessNormalizer> {
        self.loudness.lock().unwrap().take().filter(|kept| kept.0 == microphone).map(|kept| kept.1)
    }

    // Memory management
    pub fn get_buffer_pool(&self) -> AudioBufferPool {
        self.buffer_pool.clone()
    }

    // Cleanup
    pub fn cleanup(&self) {
        self.stop_recording();
        *self.microphone_device.lock().unwrap() = None;
        *self.system_device.lock().unwrap() = None;
        *self.audio_sender.lock().unwrap() = None;
        *self.last_error.lock().unwrap() = None;
        *self.error_callback.lock().unwrap() = None;
        *self.stats.lock().unwrap() = RecordingStats::default();
        *self.recording_start.lock().unwrap() = None;
        *self.pause_start.lock().unwrap() = None;
        *self.total_pause_duration.lock().unwrap() = std::time::Duration::ZERO;
        #[cfg(target_os = "macos")]
        {
            *self.loudness.lock().unwrap() = None;
        }
        self.error_count.store(0, Ordering::SeqCst);
        self.recoverable_error_count.store(0, Ordering::SeqCst);

        // Clear buffer pool to free memory
        self.buffer_pool.clear();
    }
}

impl Default for RecordingState {
    fn default() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            capture_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            is_recording: AtomicBool::new(false),
            is_paused: AtomicBool::new(false),
            #[cfg(target_os = "macos")]
            rest: tokio::sync::Notify::new(),
            microphone_device: Mutex::new(None),
            system_device: Mutex::new(None),
            microphone_changes: AtomicU32::new(0),
            audio_sender: Mutex::new(None),
            buffer_pool: AudioBufferPool::new(16, 48000), // Pool of 16 buffers with 48kHz samples capacity
            error_count: AtomicU32::new(0),
            recoverable_error_count: AtomicU32::new(0),
            last_error: Mutex::new(None),
            error_callback: Mutex::new(None),
            stats: Mutex::new(RecordingStats::default()),
            recording_start: Mutex::new(None),
            pause_start: Mutex::new(None),
            total_pause_duration: Mutex::new(std::time::Duration::ZERO),
            #[cfg(target_os = "macos")]
            loudness: Mutex::new(None),
        }
    }
}

// Thread-safe cloning for RecordingStats
impl Clone for RecordingStats {
    fn clone(&self) -> Self {
        Self {
            chunks_processed: self.chunks_processed,
            total_duration: self.total_duration,
            last_activity: self.last_activity,
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod pause_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_time_goes_on_with_the_first_sound_after_a_pause() {
        let state = RecordingState::new();
        let (sender, _receiver) = mpsc::unbounded_channel();
        state.set_audio_sender(sender);
        state.start_recording().unwrap();
        let send = || state.send_audio_chunk(AudioChunk {
            data: vec![0.1; 480], sample_rate: 48000, timestamp: 0.0, chunk_id: 0, device_type: DeviceType::System, source: None, apart: None,
        }).unwrap();
        let time = || state.get_active_recording_duration().unwrap();
        send();
        state.pause_recording().unwrap();
        let before = time();
        std::thread::sleep(Duration::from_millis(50));
        // What still comes from the devices does not end the pause
        send();
        assert!(!state.waits_for_sound());
        state.resume_recording().unwrap();
        assert!(state.is_active() && state.get_current_pause_duration().is_none());
        // The clocks must not run ahead
        assert!(state.waits_for_sound());
        std::thread::sleep(Duration::from_millis(50));
        assert!((time() - before).abs() < 0.01, "{} and {before}", time());
        send();
        assert!(state.get_total_pause_duration() >= 0.1 && !state.waits_for_sound());
        std::thread::sleep(Duration::from_millis(50));
        assert!(time() - before >= 0.05);
    }

    #[test]
    fn a_pause_that_no_device_has_ended_goes_on_in_the_next_one() {
        let state = RecordingState::new();
        state.start_recording().unwrap();
        for _ in 0..2 {
            state.pause_recording().unwrap();
            std::thread::sleep(Duration::from_millis(20));
            state.resume_recording().unwrap();
        }
        assert!(state.get_active_recording_duration().unwrap() < 0.02);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_capture_error_tests {
    use super::*;

    fn audio_chunk() -> AudioChunk {
        AudioChunk {
            data: vec![0.25, -0.25],
            sample_rate: 48_000,
            timestamp: 1.0,
            chunk_id: 1,
            device_type: DeviceType::Microphone,
            source: None,
            apart: None,
        }
    }

    #[test]
    fn native_errors_preserve_recording_audio_and_diagnostics() {
        let state = RecordingState::new();
        let (sender, mut receiver) = mpsc::unbounded_channel();
        state.set_audio_sender(sender);
        state.start_recording().unwrap();
        let callbacks = Arc::new(AtomicU32::new(0));
        let callback_count = callbacks.clone();
        state.set_error_callback(move |error| {
            assert!(matches!(error, AudioError::LinuxCapture(_)));
            callback_count.fetch_add(1, Ordering::SeqCst);
        });

        for index in 0..20 {
            let message = format!("Native capture failed {index}");
            state.report_error(AudioError::LinuxCapture(message.clone()));

            assert!(state.is_active());
            assert_eq!(state.get_error_count(), 0);
            assert_eq!(state.get_recoverable_error_count(), 0);
            assert!(!state.has_fatal_error());
            assert!(matches!(
                state.get_last_error(),
                Some(AudioError::LinuxCapture(actual)) if actual == message
            ));
            assert_eq!(callbacks.load(Ordering::SeqCst), index + 1);
            state.send_audio_chunk(audio_chunk()).unwrap();
            assert_eq!(receiver.try_recv().unwrap().data, vec![0.25, -0.25]);
        }
    }

    #[test]
    fn native_errors_do_not_consume_or_reset_ordinary_error_budget() {
        let state = RecordingState::new();
        let (sender, mut receiver) = mpsc::unbounded_channel();
        state.set_audio_sender(sender);
        state.start_recording().unwrap();
        let callbacks = Arc::new(AtomicU32::new(0));
        let callback_count = callbacks.clone();
        state.set_error_callback(move |_| {
            callback_count.fetch_add(1, Ordering::SeqCst);
        });

        for count in 1..=9 {
            state.report_error(AudioError::ProcessingFailed);
            state.report_error(AudioError::LinuxCapture("Native capture failed".to_owned()));

            assert!(state.is_active());
            assert_eq!(state.get_error_count(), count);
            assert_eq!(state.get_recoverable_error_count(), count);
            assert_eq!(callbacks.load(Ordering::SeqCst), count * 2);
            assert!(matches!(
                state.get_last_error(),
                Some(AudioError::LinuxCapture(_))
            ));
            state.send_audio_chunk(audio_chunk()).unwrap();
            assert_eq!(receiver.try_recv().unwrap().data, vec![0.25, -0.25]);
        }

        state.report_error(AudioError::ProcessingFailed);

        assert!(!state.is_recording());
        assert_eq!(state.get_error_count(), 10);
        assert_eq!(state.get_recoverable_error_count(), 10);
        assert_eq!(callbacks.load(Ordering::SeqCst), 19);
        assert!(matches!(
            state.get_last_error(),
            Some(AudioError::ProcessingFailed)
        ));
        assert!(state.send_audio_chunk(audio_chunk()).is_err());
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::error::TryRecvError::Disconnected)
        ));
    }
}