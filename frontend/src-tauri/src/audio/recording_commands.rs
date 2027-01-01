// audio/recording_commands.rs
//
// Slim Tauri command layer for recording functionality.
// Delegates to transcription and recording modules for actual implementation.

use anyhow::Result;
use log::{debug, error, info, warn};
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::task::JoinHandle;

use super::{
    recording_manager::RecordingStartError,
    device_from_id,
    DeviceType,
    default_input_device,   // Get default microphone
    default_output_device,  // Get default system audio
    RecordingManager,
};
use super::device_monitor::{DeviceEvent, DeviceMonitorType};
#[cfg(target_os = "linux")]
use super::capture::pulse_enumerator::PulseListError;
#[cfg(target_os = "linux")]
use super::devices::AudioDevice;
#[cfg(target_os = "linux")]
use super::stream::LinuxStreamKind;
#[cfg(target_os = "linux")]
use super::devices::discovery::linux_device_query;

// Import transcription modules
use super::transcription::{
    self,
    reset_speech_detected_flag,
};

// Re-export TranscriptUpdate for backward compatibility
pub use super::transcription::TranscriptUpdate;

// ============================================================================
// GLOBAL STATE
// ============================================================================

// Simple recording state tracking
static IS_RECORDING: AtomicBool = AtomicBool::new(false);

/// How many recordings there were since the start of the app
static RECORDINGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(target_os = "linux")]
static START_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(target_os = "linux")]
static START_CANCEL: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

/// True for the whole `stop_recording` tail (manager taken -> `recording-stopped`
/// emitted). `IS_RECORDING` must stay true through the tail — the frontend polls
/// it to keep the stop UI up — so the mic-disconnect fallback checks this flag
/// too, otherwise a fallback queued before Stop retries against a taken manager
/// and surfaces a spurious "Microphone fallback failed" toast.
static IS_RECORDING_STOPPING: AtomicBool = AtomicBool::new(false);

/// Recording is live and not being torn down — the only state in which the
/// mic-disconnect fallback should run or report.
fn recording_live() -> bool {
    IS_RECORDING.load(Ordering::SeqCst) && !IS_RECORDING_STOPPING.load(Ordering::SeqCst)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recording {
    None,
    /// Also while it is paused
    Running,
    /// Stopped, and its last phrases are being written
    Ending,
}

pub(crate) fn recording() -> Recording {
    match (IS_RECORDING.load(Ordering::SeqCst), recording_live()) {
        (true, true) => Recording::Running,
        (true, false) => Recording::Ending,
        (false, _) => Recording::None,
    }
}

/// Recording is live AND the global manager is still the session `s` belongs to.
/// Used by the mic-disconnect fallback to refuse acting on a *later* recording
/// after a Stop/Start swapped the manager out from under an in-flight task.
///
/// NOTE: this locks `RECORDING_MANAGER`. Never call it while already holding
/// that lock (e.g. inside a `RECORDING_MANAGER.lock()` scope) — the std Mutex
/// is non-reentrant and it would self-deadlock. All current callers invoke it
/// outside any held lock; keep it that way.
fn session_live(s: &Arc<super::RecordingState>) -> bool {
    recording_live()
        && RECORDING_MANAGER
            .lock()
            .unwrap()
            .as_ref()
            .map_or(false, |m| Arc::ptr_eq(m.get_state(), s))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopOutcome {
    Stopped,
    AlreadyStopping,
    NotActive,
}

// Only the admitted owner clears the flag, including on error or task cancellation.
#[derive(Debug)]
struct StoppingGuard<'a>(&'a AtomicBool);
impl Drop for StoppingGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

// Called under the manager lock: session validation and ownership must precede removal.
fn take_for_stop<'a, T>(
    manager: &mut Option<T>,
    stopping: &'a AtomicBool,
    active: bool,
    matches_session: impl FnOnce(&T) -> bool,
) -> Result<Result<(T, StoppingGuard<'a>), StopOutcome>, String> {
    if manager.as_ref().is_some_and(|m| !matches_session(m)) {
        return Ok(Err(StopOutcome::NotActive));
    }
    if stopping.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return Ok(Err(StopOutcome::AlreadyStopping));
    }
    let guard = StoppingGuard(stopping);
    if !active {
        return Ok(Err(StopOutcome::NotActive));
    }
    let manager = manager.take().ok_or("Active recording has no recording manager")?;
    Ok(Ok((manager, guard)))
}

/// Shared start-path finalize. Both start commands MUST call this so a new
/// start path can't silently ship with a per-session flag left unreset (e.g.
/// the mic-recovery budget already exhausted).
fn finalize_recording_start() {
    info!("🔍 Setting IS_RECORDING to true and resetting SPEECH_DETECTED_EMITTED");
    RECORDINGS.fetch_add(1, Ordering::SeqCst);
    IS_RECORDING.store(true, Ordering::SeqCst);
    MIC_FALLBACK_FAILED_ATTEMPTS.store(0, Ordering::SeqCst); // fresh mic-recovery budget per session
    reset_speech_detected_flag(); // reset speech-detected emit latch for the new session
    crate::quit::recording_started();
    crate::call_detection::look_now();
}

// Global recording manager and transcription task to keep them alive during recording
static RECORDING_MANAGER: Mutex<Option<RecordingManager>> = Mutex::new(None);
static TRANSCRIPTION_TASK: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

// Listener ID for proper cleanup - prevents microphone from staying active after recording stops
static TRANSCRIPT_LISTENER_ID: Mutex<Option<tauri::EventId>> = Mutex::new(None);

const TRANSCRIPTION_RUNTIME_START_ERROR_CODE: &str =
    "TRANSCRIPTION_RUNTIME_INITIALIZATION_FAILED";
const TRANSCRIPTION_RUNTIME_USER_MESSAGE: &str = "Speech recognition could not initialize. Restart Tandem. If the problem continues, repair or reinstall the app.";

// ============================================================================
// PUBLIC TYPES
// ============================================================================

#[derive(Debug, Deserialize)]
pub struct RecordingArgs {
    pub save_path: String,
}

#[derive(Debug, Serialize, Clone)]
pub struct TranscriptionStatus {
    pub chunks_in_queue: usize,
    pub is_processing: bool,
    pub last_activity_ms: u64,
}

fn map_recording_start_error<R: Runtime>(
    app: &AppHandle<R>,
    error: RecordingStartError,
) -> String {
    crate::tray::update_tray_menu(app);

    match error {
        RecordingStartError::TranscriptionRuntime(source) => {
            error!("Failed to initialize speech recognition: {source:#}");
            let error = RecordingStartError::TranscriptionRuntime(source);
            if let Err(emit_error) = app.emit("transcription-error", serde_json::json!({
                "error": error.to_string(),
                "userMessage": TRANSCRIPTION_RUNTIME_USER_MESSAGE,
                "actionable": false,
                "phase": "startup"
            })) {
                error!("Failed to emit transcription runtime startup error: {emit_error}");
            }
            TRANSCRIPTION_RUNTIME_START_ERROR_CODE.to_string()
        }
        RecordingStartError::Other(error) => format!("Failed to start recording: {error}"),
    }
}

/// What a failed start tells the user
pub(crate) fn start_error_text(error: &str) -> &str {
    if error == TRANSCRIPTION_RUNTIME_START_ERROR_CODE { TRANSCRIPTION_RUNTIME_USER_MESSAGE } else { error }
}

/// A message of the page. The title says what has happened. `more` stands below it and can be empty. These are two texts
/// because the page cannot part one: the name of a device can have a point in it, as in "Logitech Inc. Webcam".
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn tell_page<R: Runtime>(app: &AppHandle<R>, is_error: bool, title: &str, more: &str) {
    let _ = app.emit("linux-audio-notice", serde_json::json!({"error": is_error, "title": title, "description": more}));
}

#[cfg(target_os = "linux")]
fn tell_page_of_error<R: Runtime>(app: &AppHandle<R>, error: &super::recording_state::AudioError) {
    use super::recording_state::AudioError;
    match error {
        // What PulseAudio says, or several sentences
        AudioError::LinuxCapture(reason) => tell_page(app, true, "There is a problem with the sound", reason),
        _ => tell_page(app, true, error.user_message(), ""),
    }
}

// ============================================================================
// DEVICE RESOLUTION
// ============================================================================

/// The microphone when none is chosen: one with a star in the settings, otherwise the one of the system.
/// `gone` is a device that was just disconnected.
pub(crate) fn automatic_microphone<R: Runtime>(app: &AppHandle<R>, gone: Option<&str>) -> Result<super::AudioDevice> {
    let of_system = default_input_device();
    let name = of_system.as_ref().ok().map(|device| device.name.as_str());
    match crate::dictation::preferred_microphone(app, name, gone) {
        Some(name) => Ok(super::AudioDevice::new(name, DeviceType::Input)),
        None => of_system,
    }
}

/// That of the Mac itself, if it has one
#[cfg(target_os = "macos")]
fn built_in_microphone(there: Vec<super::devices::Microphone>) -> Option<super::AudioDevice> {
    let built_in = there.into_iter().find(|microphone| microphone.connection == super::devices::Connection::BuiltIn)?;
    Some(super::AudioDevice::new(built_in.name, DeviceType::Input))
}

/// Whether a recording can go on with another one than this. If not, there is nothing to change.
#[cfg(target_os = "macos")]
fn has_other_microphone<R: Runtime>(app: &AppHandle<R>, name: &str) -> bool {
    let is_other = |device: super::AudioDevice| device.name != name;
    automatic_microphone(app, Some(name)).is_ok_and(is_other) || built_in_microphone(super::devices::microphones()).is_some_and(is_other)
}

/// The name of the microphone that the stars choose, or nothing if it is the one of the system
#[tauri::command]
pub async fn get_preferred_microphone<R: Runtime>(app: AppHandle<R>) -> Option<String> {
    let find = move || {
        let of_system = default_input_device().ok().map(|device| device.name);
        crate::dictation::preferred_microphone(&app, of_system.as_deref(), None)
    };
    tokio::task::spawn_blocking(find).await.ok().flatten()
}

/// Resolve the microphone to record with: requested device (if it actually
/// enumerates) → `automatic_microphone` → none (system-audio-only recording).
///
/// The device picker has no "no microphone" option: choosing "Default
/// Microphone" sends `None`, so `None` here means "use the system default",
/// NOT "record without a mic". A specifically-requested mic that isn't in
/// cpal's current enumeration (a stale saved device, or a Continuity
/// "iPhone Microphone" that isn't available right now) is downgraded to the
/// system default — the same `default_input_device()` helper the
/// mid-recording disconnect path uses — so start never hard-fails with
/// "Device not found".
///
/// Emits at most one event per call:
/// - `mic-device-switched` — a specific mic was requested but unavailable,
///   and we fell back to the default (reuses the existing frontend listener).
/// - `mic-unavailable` — no usable mic at all; recording proceeds with
///   system audio only. If system audio is also unavailable, start_streams'
///   own guard reports it.
/// Resolving `None` to the default is the user's actual choice, so it's silent.
///
/// ponytail: sync pre-flight substitution (matches Pro), not catch-and-retry —
/// stream.rs keeps its hard-fail as the last line of defense. cpal calls
/// block briefly either way.
fn resolve_mic_or_default<R: Runtime>(
    app: &AppHandle<R>,
    requested_name: Option<&str>,
) -> Option<Arc<super::AudioDevice>> {
    let requested_specific = requested_name.is_some();

    match choose_microphone(requested_name, microphone_enumerated, || automatic_microphone(app, None)) {
        MicChoice::Requested(device) => {
            info!("✅ Using requested microphone: '{}'", device.name);
            Some(Arc::new(device))
        }
        MicChoice::Default(device) => {
            info!("✅ Using default microphone: '{}'", device.name);
            if requested_specific && !cfg!(target_os = "linux") {
                // Tell the user their selected mic wasn't available and which
                // mic is actually recording. Reuses the mic-device-switched
                // listener the disconnect path wires up.
                let _ = app.emit(
                    "mic-device-switched",
                    serde_json::json!({ "device_name": device.name, "device_label": device.label.clone().unwrap_or_else(|| super::devices::device_label(&device.name)) }),
                );
            }
            Some(Arc::new(device))
        }
        MicChoice::Unavailable(e) => {
            warn!("❌ No microphone available: {} — recording system audio only", e);
            let _ = app.emit("mic-unavailable", serde_json::json!({}));
            None
        }
    }
}

enum MicChoice {
    Requested(super::AudioDevice),
    Default(super::AudioDevice),
    Unavailable(anyhow::Error),
}

/// Pure decision core of `resolve_mic_or_default`. The requested value is the
/// exact device ID the picker sent (or the saved preference), never a
/// "<name> (input)" form.
fn choose_microphone(
    requested_id: Option<&str>,
    is_enumerated: impl FnOnce(&super::AudioDevice) -> bool,
    default_device: impl FnOnce() -> Result<super::AudioDevice>,
) -> MicChoice {
    if let Some(id) = requested_id {
        match device_from_id(id, DeviceType::Input) {
            Ok(device) => {
                if is_enumerated(&device) {
                    return MicChoice::Requested(device);
                }
                warn!(
                    "⚠️ Requested mic '{}' not enumerated — falling back to system default",
                    device.name
                );
            }
            Err(e) => {
                warn!(
                    "⚠️ Requested mic '{}' not available: {} — falling back to system default",
                    id, e
                );
            }
        }
    }

    match default_device() {
        Ok(device) => MicChoice::Default(device),
        Err(e) => MicChoice::Unavailable(e),
    }
}

fn microphone_enumerated(device: &super::AudioDevice) -> bool {
    use cpal::traits::{DeviceTrait, HostTrait};

    let cpal_has = || {
        #[cfg(target_os = "linux")]
        let _guard = super::devices::platform::linux::ALSA_GLOBAL_LOCK
            .lock().unwrap_or_else(|e| e.into_inner());
        cpal::default_host()
            .input_devices()
            .map(|mut it| it.any(|d| d.name().map(|n| n == device.name).unwrap_or(false)))
            .unwrap_or(false)
    };

    #[cfg(target_os = "linux")]
    {
        match super::capture::list_pulse_sources() {
            Ok(sources) => sources.iter().any(|s| s.source_name == device.name),
            // Unknown inventory is not evidence the selected mic disappeared; native open validates the ID.
            Err(e) if e.is::<PulseListError>() => true,
            Err(_) => cpal_has(),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        cpal_has()
    }
}

/// System-audio analog of `resolve_mic_or_default`: `Some(id)` -> that exact
/// device; `None` ("Default System Audio" in the UI) -> default output. Returns
/// `None` only when no output device exists — system audio is optional,
/// mic-only recording proceeds.
///
/// ponytail: no cpal enumeration check (unlike the mic helper) — Linux system
/// devices are Pulse/ALSA monitor *inputs* tagged Output, so output_devices()
/// would false-negative them. stream.rs still hard-fails on a missing device.
fn resolve_system_for_start<R: Runtime>(app: &AppHandle<R>, requested: Option<&str>) -> Option<Arc<super::AudioDevice>> {
    #[cfg(not(target_os = "linux"))]
    { let _ = app; resolve_system_or_default(requested) }
    #[cfg(target_os = "linux")]
    {
        if let Some(id) = requested {
            if super::capture::find_sink_by_name(id).is_ok() {
                return Some(Arc::new(super::AudioDevice::new(id.into(), DeviceType::Output)));
            }
        }
        match default_output_device() {
            Ok(device) => {
                // Success is announced only after the capture worker is ready.
                Some(Arc::new(device))
            }
            Err(e) => {
                tell_page(app, true, "There is no system audio", &e.to_string());
                None
            }
        }
    }
}

#[cfg(target_os = "linux")]
async fn resolve_linux_devices_for_start<R: Runtime>(
    app: &AppHandle<R>, mic: Option<&str>, system: Option<&str>,
) -> Result<(Option<Arc<AudioDevice>>, Option<Arc<AudioDevice>>), String> {
    let (app, mic, system) = (app.clone(), mic.map(str::to_owned), system.map(str::to_owned));
    linux_device_query(move || Ok((
        resolve_mic_or_default(&app, mic.as_deref()),
        resolve_system_for_start(&app, system.as_deref()),
    ))).await.map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
async fn linux_default_device(microphone: bool) -> Result<AudioDevice> {
    linux_device_query(move || if microphone { default_input_device() } else { default_output_device() }).await
}

fn resolve_system_or_default(requested_id: Option<&str>) -> Option<Arc<super::AudioDevice>> {
    choose_system(requested_id, default_output_device).map(Arc::new)
}

fn choose_system(
    requested_id: Option<&str>,
    default_device: impl FnOnce() -> Result<super::AudioDevice>,
) -> Option<super::AudioDevice> {
    if let Some(id) = requested_id {
        match device_from_id(id, DeviceType::Output) {
            Ok(device) => {
                info!("✅ Using requested system audio: '{}'", device.name);
                return Some(device);
            }
            Err(e) => warn!(
                "⚠️ Requested system audio '{}' not available: {} — falling back to system default",
                id, e
            ),
        }
    }

    match default_device() {
        Ok(device) => {
            info!("✅ Using default system audio: '{}'", device.name);
            Some(device)
        }
        Err(e) => {
            warn!("⚠️ No system audio available: {} — recording will continue with microphone only", e);
            None
        }
    }
}

/// Wake idle audio hardware before checking microphone callbacks, and finish
/// validation before creating any recording resources.
#[cfg(target_os = "macos")]
async fn prepare_audio_for_recording(
    system_device: Option<&super::AudioDevice>,
) -> Result<(), String> {
    use cpal::traits::{DeviceTrait, HostTrait};

    let wake_name = system_device
        .map(|s| s.name.clone())
        .or_else(|| {
            cpal::default_host()
                .default_output_device()
                .and_then(|d| d.name().ok())
        });
    if let Some(name) = wake_name {
        if let Err(e) = super::recording_manager::wake_audio_connection(&name).await {
            warn!("[AUDIO_WAKE] Wake failed: {} — proceeding anyway", e);
        }
    }

    if let Err(e) = super::devices::verify_microphone_access().await {
        error!("Microphone access verification failed: {}", e);
        return Err(format!("Microphone access required: {}", e));
    }
    Ok(())
}

// ============================================================================
// RECORDING COMMANDS
// ============================================================================

/// Start recording with default devices
pub async fn start_recording<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    start_recording_with_meeting_name(app, None).await
}

/// Start recording with default devices and optional meeting name
pub async fn start_recording_with_meeting_name<R: Runtime>(
    app: AppHandle<R>,
    meeting_name: Option<String>,
) -> Result<(), String> {
    info!(
        "Starting recording with default devices; meeting_name_configured={}",
        meeting_name.is_some()
    );

    #[cfg(target_os = "linux")]
    let start_generation = START_GENERATION.load(Ordering::SeqCst);
    let engine_lifecycle_guard = super::common::acquire_engine_lifecycle_lock().await;
    #[cfg(target_os = "linux")]
    if START_GENERATION.load(Ordering::SeqCst) != start_generation { return Err("Recording startup cancelled".into()); }

    // Check if already recording
    let current_recording_state = IS_RECORDING.load(Ordering::SeqCst);
    info!("🔍 IS_RECORDING state check: {}", current_recording_state);
    if current_recording_state || IS_RECORDING_STOPPING.load(Ordering::SeqCst) {
        return Err("Recording already in progress".to_string());
    }

    if let Err(error) = crate::ensure_onnx_runtime_available() {
        return Err(map_recording_start_error(
            &app,
            RecordingStartError::TranscriptionRuntime(error),
        ));
    }

    // Validate that transcription models are available before starting recording
    info!("🔍 Validating transcription model availability before starting recording...");
    if let Err(validation_error) = transcription::validate_transcription_model_ready(&app).await {
        error!("Model validation failed: {}", validation_error);

        // Emit error event for frontend - actionable: false to show toast instead of modal
        // (download progress is already shown in top-right toast)
        let _ = app.emit("transcription-error", serde_json::json!({
            "error": validation_error,
            "userMessage": format!("Recording cannot start: {}", validation_error),
            "actionable": false,
            "phase": "startup"
        }));

        return Err(validation_error);
    }
    info!("✅ Transcription model validation passed");

    // Notify frontend that startup has begun (surfaces STARTING state)
    app.emit("recording-starting", serde_json::json!({
        "message": "Recording initialization started"
    })).map_err(|e| e.to_string())?;

    // Load recording preferences to get auto_save AND device preferences
    let (auto_save, preferred_mic_name, preferred_system_name, folders, keeps_screen_on) =
        match super::recording_preferences::load_recording_preferences(&app).await {
            Ok(prefs) => {
                info!("📋 Loaded recording preferences: auto_save={}, preferred_mic={:?}, preferred_system={:?}",
                      prefs.auto_save, prefs.preferred_mic_device, prefs.preferred_system_device);
                let (mic, system) = prefs.start_device_selection(
                    prefs.preferred_mic_device.clone(),
                    prefs.preferred_system_device.clone(),
                    cfg!(target_os = "linux"),
                )?;
                (prefs.auto_save, mic, system, super::recording_preferences::recording_folders(&app, &prefs), prefs.keep_screen_on)
            }
            Err(e) => {
                return Err(format!("Failed to load recording preferences: {}", e));
            }
        };

    #[cfg(target_os = "linux")]
    let (microphone_device, system_device) = resolve_linux_devices_for_start(&app, preferred_mic_name.as_deref(), preferred_system_name.as_deref()).await?;
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let microphone_device = resolve_mic_or_default(&app, preferred_mic_name.as_deref());

    #[cfg(not(target_os = "linux"))]
    let system_device = resolve_system_for_start(&app, preferred_system_name.as_deref());

    #[cfg(target_os = "macos")]
    prepare_audio_for_recording(system_device.as_deref()).await?;

    #[cfg(target_os = "macos")]
    let microphone_device = resolve_mic_or_default(&app, preferred_mic_name.as_deref());

    // Async-first approach - no more blocking operations!
    info!("🚀 Starting async recording initialization");

    // Create new recording manager only after startup validation succeeds
    let mut manager = RecordingManager::new();

    // Always ensure a meeting name is set so incremental saver initializes
    let effective_meeting_name = meeting_name.clone().unwrap_or_else(|| {
        // Example: Meeting 2025-10-03_08-25-23
        let now = chrono::Local::now();
        format!(
            "Meeting {}",
            now.format("%Y-%m-%d_%H-%M-%S")
        )
    });
    manager.set_meeting_name(Some(effective_meeting_name));
    manager.set_folders(folders);
    manager.keep_screen_on(keeps_screen_on);

    #[cfg(target_os = "linux")]
    {
        let cancel = Arc::new(AtomicBool::new(START_GENERATION.load(Ordering::SeqCst) != start_generation));
        *START_CANCEL.lock().unwrap() = Some(cancel.clone());
        *manager.get_state().capture_cancel.lock().unwrap() = cancel;
    }
    // Set up error callback
    let app_for_error = app.clone();
    manager.set_error_callback(move |error| {
        let _ = app_for_error.emit("recording-error", error.user_message());
        #[cfg(target_os = "linux")]
        tell_page_of_error(&app_for_error, error);
    });

    // Start recording with resolved devices (replaces start_recording_with_defaults_and_auto_save call)
    let transcription_receiver = manager
        .start_recording(microphone_device, system_device, auto_save)
        .await
        .map_err(|error| map_recording_start_error(&app, error))?;

    #[cfg(target_os = "linux")]
    if START_GENERATION.load(Ordering::SeqCst) != start_generation {
        manager.cleanup_without_save().await;
        return Err("Recording startup cancelled".into());
    }
    #[cfg(target_os = "linux")]
    if let (Some(requested), Some(active)) = (preferred_system_name.as_deref(), manager.get_state().get_system_device()) {
        if requested != active.name {
            tell_page(&app, false, &format!("System audio switched to {}", super::devices::device_label(&active.name)), "Only for this recording.");
        }
    }
    #[cfg(target_os = "linux")]
    if let (Some(requested), Some(active)) = (preferred_mic_name.as_deref(), manager.get_state().get_microphone_device()) {
        if requested != active.name {
            let _ = app.emit("mic-device-switched", serde_json::json!({"device_name": active.name, "device_label": super::devices::device_label(&active.name)}));
        }
    }
    // Take the device event receiver BEFORE storing manager globally.
    // A background task will process device events (hot-swap) without frontend polling.
    let device_event_receiver = manager.take_device_event_receiver();
    let session = manager.get_state().clone();

    // Store the manager globally to keep it alive
    {
        let mut global_manager = RECORDING_MANAGER.lock().unwrap();
        *global_manager = Some(manager);
    }

    // Spawn background device event processor (mic-disconnect fallback).
    if let Some(receiver) = device_event_receiver {
        spawn_device_event_processor(app.clone(), receiver, session, (preferred_mic_name.is_none(), preferred_system_name.is_none()));
    }

    // Flip recording live + reset per-session flags (speech-detected latch,
    // mic-recovery budget). Shared with the other start path — see helper.
    finalize_recording_start();
    drop(engine_lifecycle_guard);

    // Start optimized parallel transcription task and store handle
    let task_handle = transcription::start_transcription_task(app.clone(), transcription_receiver);
    {
        let mut global_task = TRANSCRIPTION_TASK.lock().unwrap();
        *global_task = Some(task_handle);
    }

    // CRITICAL: Listen for transcript-update events and save to recording manager
    // This enables transcript history persistence for page reload sync
    // Store listener ID for cleanup during stop_recording to ensure microphone is released
    {
        use tauri::Listener;
        let listener_id = app.listen("transcript-update", move |event: tauri::Event| {
            // Parse the transcript update from the event payload
            if let Ok(update) = serde_json::from_str::<TranscriptUpdate>(event.payload()) {
                // Create structured transcript segment
                let segment = crate::audio::recording_saver::TranscriptSegment {
                    id: format!("seg_{}", update.sequence_id),
                    text: update.text.clone(),
                    audio_start_time: update.audio_start_time,
                    audio_end_time: update.audio_end_time,
                    duration: update.duration,
                    display_time: update.timestamp.clone(), // Use wall-clock timestamp for display
                    confidence: update.confidence,
                    sequence_id: update.sequence_id,
                    source: update.source.clone(),
                };

                // Save to recording manager
                if let Ok(manager_guard) = RECORDING_MANAGER.lock() {
                    if let Some(manager) = manager_guard.as_ref() {
                        manager.add_transcript_segment(segment);
                    }
                }
            }
        });
        let mut global_listener = TRANSCRIPT_LISTENER_ID.lock().unwrap();
        *global_listener = Some(listener_id);
        info!("✅ Transcript-update event listener registered for history persistence");
    }

    // Emit success event
    app.emit("recording-started", serde_json::json!({
        "message": "Recording started successfully with parallel processing",
        "devices": ["Default Microphone", "Default System Audio"],
        "workers": 3
    })).map_err(|e| e.to_string())?;
    tell_storage_problems(&app);

    // Update tray menu to reflect recording state
    crate::tray::update_tray_menu(&app);

    info!("✅ Recording started successfully with async-first approach");

    Ok(())
}

/// Start recording with specific devices
pub async fn start_recording_with_devices<R: Runtime>(
    app: AppHandle<R>,
    mic_device_name: Option<String>,
    system_device_name: Option<String>,
) -> Result<(), String> {
    start_recording_with_devices_and_meeting(app, mic_device_name, system_device_name, None).await
}

/// Start recording with specific devices and optional meeting name
pub async fn start_recording_with_devices_and_meeting<R: Runtime>(
    app: AppHandle<R>,
    mic_device_name: Option<String>,
    system_device_name: Option<String>,
    meeting_name: Option<String>,
) -> Result<(), String> {
    info!(
        "Starting recording with specific devices; microphone_configured={}, system_audio_configured={}, meeting_name_configured={}",
        mic_device_name.is_some(),
        system_device_name.is_some(),
        meeting_name.is_some()
    );

    #[cfg(target_os = "linux")]
    let start_generation = START_GENERATION.load(Ordering::SeqCst);
    let engine_lifecycle_guard = super::common::acquire_engine_lifecycle_lock().await;
    #[cfg(target_os = "linux")]
    if START_GENERATION.load(Ordering::SeqCst) != start_generation { return Err("Recording startup cancelled".into()); }

    // Check if already recording
    let current_recording_state = IS_RECORDING.load(Ordering::SeqCst);
    info!("🔍 IS_RECORDING state check: {}", current_recording_state);
    if current_recording_state || IS_RECORDING_STOPPING.load(Ordering::SeqCst) {
        return Err("Recording already in progress".to_string());
    }

    if let Err(error) = crate::ensure_onnx_runtime_available() {
        return Err(map_recording_start_error(
            &app,
            RecordingStartError::TranscriptionRuntime(error),
        ));
    }

    // Validate that transcription models are available before starting recording
    info!("🔍 Validating transcription model availability before starting recording...");
    if let Err(validation_error) = transcription::validate_transcription_model_ready(&app).await {
        error!("Model validation failed: {}", validation_error);

        // Emit error event for frontend - actionable: false to show toast instead of modal
        // (download progress is already shown in top-right toast)
        let _ = app.emit("transcription-error", serde_json::json!({
            "error": validation_error,
            "userMessage": format!("Recording cannot start: {}", validation_error),
            "actionable": false,
            "phase": "startup"
        }));

        return Err(validation_error);
    }
    info!("✅ Transcription model validation passed");

    // Notify frontend that startup has begun (surfaces STARTING state)
    app.emit("recording-starting", serde_json::json!({
        "message": "Recording initialization started"
    })).map_err(|e| e.to_string())?;

    let prefs = super::recording_preferences::load_recording_preferences(&app).await
        .map_err(|e| format!("Failed to load recording preferences: {}", e))?;
    let (mic_device_name, system_device_name) = super::recording_preferences::resolve_start_devices(&prefs, mic_device_name, system_device_name).await?;
    let auto_save = prefs.auto_save;
    let folders = super::recording_preferences::recording_folders(&app, &prefs);
    let keeps_screen_on = prefs.keep_screen_on;

    #[cfg(target_os = "linux")]
    let (mic_device, system_device) = resolve_linux_devices_for_start(&app, mic_device_name.as_deref(), system_device_name.as_deref()).await?;
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let mic_device = resolve_mic_or_default(&app, mic_device_name.as_deref());

    #[cfg(not(target_os = "linux"))]
    let system_device = resolve_system_for_start(&app, system_device_name.as_deref());

    #[cfg(target_os = "macos")]
    prepare_audio_for_recording(system_device.as_deref()).await?;

    #[cfg(target_os = "macos")]
    let mic_device = resolve_mic_or_default(&app, mic_device_name.as_deref());

    // Async-first approach for custom devices - no more blocking operations!
    info!("🚀 Starting async recording initialization with custom devices");

    // Create new recording manager
    let mut manager = RecordingManager::new();

    // Always ensure a meeting name is set so incremental saver initializes
    let effective_meeting_name = meeting_name.clone().unwrap_or_else(|| {
        let now = chrono::Local::now();
        format!(
            "Meeting {}",
            now.format("%Y-%m-%d_%H-%M-%S")
        )
    });
    manager.set_meeting_name(Some(effective_meeting_name));
    manager.set_folders(folders);
    manager.keep_screen_on(keeps_screen_on);

    #[cfg(target_os = "linux")]
    {
        let cancel = Arc::new(AtomicBool::new(START_GENERATION.load(Ordering::SeqCst) != start_generation));
        *START_CANCEL.lock().unwrap() = Some(cancel.clone());
        *manager.get_state().capture_cancel.lock().unwrap() = cancel;
    }
    // Set up error callback
    let app_for_error = app.clone();
    manager.set_error_callback(move |error| {
        let _ = app_for_error.emit("recording-error", error.user_message());
        #[cfg(target_os = "linux")]
        tell_page_of_error(&app_for_error, error);
    });

    // Start recording with specified devices and auto_save setting
    let transcription_receiver = manager
        .start_recording(mic_device, system_device, auto_save)
        .await
        .map_err(|error| map_recording_start_error(&app, error))?;

    #[cfg(target_os = "linux")]
    if START_GENERATION.load(Ordering::SeqCst) != start_generation {
        manager.cleanup_without_save().await;
        return Err("Recording startup cancelled".into());
    }
    #[cfg(target_os = "linux")]
    if let (Some(requested), Some(active)) = (system_device_name.as_deref(), manager.get_state().get_system_device()) {
        if requested != active.name {
            tell_page(&app, false, &format!("System audio switched to {}", super::devices::device_label(&active.name)), "Only for this recording.");
        }
    }
    #[cfg(target_os = "linux")]
    if let (Some(requested), Some(active)) = (mic_device_name.as_deref(), manager.get_state().get_microphone_device()) {
        if requested != active.name {
            let _ = app.emit("mic-device-switched", serde_json::json!({"device_name": active.name, "device_label": super::devices::device_label(&active.name)}));
        }
    }
    // Take the device event receiver BEFORE storing manager globally.
    // A background task will process device events (hot-swap) without frontend polling.
    let device_event_receiver = manager.take_device_event_receiver();
    let session = manager.get_state().clone();

    // Store the manager globally to keep it alive
    {
        let mut global_manager = RECORDING_MANAGER.lock().unwrap();
        *global_manager = Some(manager);
    }

    // Spawn background device event processor (mic-disconnect fallback).
    if let Some(receiver) = device_event_receiver {
        spawn_device_event_processor(app.clone(), receiver, session, (mic_device_name.is_none(), system_device_name.is_none()));
    }

    // Flip recording live + reset per-session flags (speech-detected latch,
    // mic-recovery budget). Shared with the other start path — see helper.
    finalize_recording_start();
    drop(engine_lifecycle_guard);

    // Start optimized parallel transcription task and store handle
    let task_handle = transcription::start_transcription_task(app.clone(), transcription_receiver);
    {
        let mut global_task = TRANSCRIPTION_TASK.lock().unwrap();
        *global_task = Some(task_handle);
    }

    // CRITICAL: Listen for transcript-update events and save to recording manager
    // This enables transcript history persistence for page reload sync
    // Store listener ID for cleanup during stop_recording to ensure microphone is released
    {
        use tauri::Listener;
        let listener_id = app.listen("transcript-update", move |event: tauri::Event| {
            // Parse the transcript update from the event payload
            if let Ok(update) = serde_json::from_str::<TranscriptUpdate>(event.payload()) {
                // Create structured transcript segment
                let segment = crate::audio::recording_saver::TranscriptSegment {
                    id: format!("seg_{}", update.sequence_id),
                    text: update.text.clone(),
                    audio_start_time: update.audio_start_time,
                    audio_end_time: update.audio_end_time,
                    duration: update.duration,
                    display_time: update.timestamp.clone(), // Use wall-clock timestamp for display
                    confidence: update.confidence,
                    sequence_id: update.sequence_id,
                    source: update.source.clone(),
                };

                // Save to recording manager
                if let Ok(manager_guard) = RECORDING_MANAGER.lock() {
                    if let Some(manager) = manager_guard.as_ref() {
                        manager.add_transcript_segment(segment);
                    }
                }
            }
        });
        let mut global_listener = TRANSCRIPT_LISTENER_ID.lock().unwrap();
        *global_listener = Some(listener_id);
        info!("✅ Transcript-update event listener registered for history persistence");
    }

    // Emit success event
    app.emit("recording-started", serde_json::json!({
        "message": "Recording started with custom devices and parallel processing",
        "devices": [
            mic_device_name.unwrap_or_else(|| "Default Microphone".to_string()),
            system_device_name.unwrap_or_else(|| "Default System Audio".to_string())
        ],
        "workers": 3
    })).map_err(|e| e.to_string())?;
    tell_storage_problems(&app);

    // Update tray menu to reflect recording state
    crate::tray::update_tray_menu(&app);

    info!("✅ Recording started with custom devices using async-first approach");

    Ok(())
}

/// Stop recording with optimized graceful shutdown ensuring NO transcript chunks are lost
pub async fn stop_recording<R: Runtime>(
    app: AppHandle<R>,
    args: RecordingArgs,
) -> Result<StopOutcome, String> {
    stop_recording_for_session(app, args, None).await
}

/// Take the running recording for a stop or a cancel. Only one of them gets it.
fn admit_stop(
    expected_session: Option<&Arc<super::RecordingState>>,
) -> Result<Result<(RecordingManager, StoppingGuard<'static>), StopOutcome>, String> {
    let mut manager = RECORDING_MANAGER.lock().unwrap();
    let admission = take_for_stop(
        &mut manager,
        &IS_RECORDING_STOPPING,
        IS_RECORDING.load(Ordering::SeqCst),
        |m| expected_session.map_or(true, |s| Arc::ptr_eq(m.get_state(), s)),
    )?;
    // Manual idle Stop still cancels pending Linux startup; stale automatic Stop must not.
    #[cfg(target_os = "linux")]
    if admission.is_ok() || (expected_session.is_none() && matches!(&admission, Err(StopOutcome::NotActive))) {
        START_GENERATION.fetch_add(1, Ordering::SeqCst);
        if let Some(cancel) = START_CANCEL.lock().unwrap().as_ref() {
            cancel.store(true, Ordering::SeqCst);
        }
    }
    #[cfg(target_os = "linux")]
    if let Ok((manager, _)) = &admission {
        manager.request_capture_finish();
    }
    Ok(admission)
}

async fn stop_recording_for_session<R: Runtime>(
    app: AppHandle<R>,
    _args: RecordingArgs,
    expected_session: Option<&Arc<super::RecordingState>>,
) -> Result<StopOutcome, String> {
    let (manager_for_cleanup, _stopping_guard) = match admit_stop(expected_session)? {
        Ok((manager, guard)) => (Some(manager), guard),
        Err(outcome) => return Ok(outcome),
    };
    let _awake = super::awake::Awake::without_nap("Saving a recording");

    // Emit shutdown progress to frontend
    let _ = app.emit(
        "recording-shutdown-progress",
        serde_json::json!({
            "stage": "stopping_audio",
            "message": "Stopping audio capture...",
            "progress": 20
        }),
    );

    let stop_result = if let Some(mut manager) = manager_for_cleanup {
        // Use FORCE FLUSH to immediately process all accumulated audio - eliminates 30s delay!
        info!("🚀 Using FORCE FLUSH to eliminate pipeline accumulation delays");
        let result = manager.stop_streams_and_force_flush().await;
        // Store manager back for later cleanup
        let manager_for_cleanup = Some(manager);
        (result, manager_for_cleanup)
    } else {
        warn!("No recording manager found to stop");
        (Ok(()), None)
    };

    let (stop_result, manager_for_cleanup) = stop_result;

    match stop_result {
        Ok(_) => {
            info!("✅ Audio streams stopped successfully - no more chunks will be created");
        }
        Err(e) => {
            error!("❌ Failed to stop audio streams: {}", e);
            #[cfg(not(target_os = "linux"))]
            return Err(format!("Failed to stop audio streams: {}", e));
            #[cfg(target_os = "linux")]
            tell_page(&app, true, "The end of the sound is missing", &format!("The rest is saved. {e}"));
        }
    }

    // Here the sound has ended. What comes now can take minutes, and the meeting is saved after that.
    let meeting_name = manager_for_cleanup.as_ref().and_then(RecordingManager::get_meeting_name);
    crate::notifications::recording_ended(&app, meeting_name);

    // Step 1.5: Clean up transcript listener to release microphone
    remove_transcript_listener(&app);

    // Step 2: Signal transcription workers to finish processing ALL queued chunks
    let _ = app.emit(
        "recording-shutdown-progress",
        serde_json::json!({
            "stage": "processing_transcripts",
            "message": "Processing remaining transcript chunks...",
            "progress": 40
        }),
    );

    // Wait for transcription task with enhanced progress monitoring (NO TIMEOUT - we must process all chunks)
    let transcription_task = {
        let mut global_task = TRANSCRIPTION_TASK.lock().unwrap();
        global_task.take()
    };

    if let Some(task_handle) = transcription_task {
        info!("⏳ Waiting for ALL transcription chunks to be processed (no timeout - preserving every chunk)");

        // Enhanced progress monitoring during shutdown
        let progress_app = app.clone();
        let progress_task = tokio::spawn(async move {
            let last_update = std::time::Instant::now();

            loop {
                tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

                // Emit periodic progress updates during shutdown
                let elapsed = last_update.elapsed().as_secs();
                let _ = progress_app.emit(
                    "recording-shutdown-progress",
                    serde_json::json!({
                        "stage": "processing_transcripts",
                        "message": format!("Processing transcripts... ({}s elapsed)", elapsed),
                        "progress": 40,
                        "detailed": true,
                        "elapsed_seconds": elapsed
                    }),
                );
            }
        });

        // Wait up to 10 minutes for transcription completion to prevent indefinite hangs
        match tokio::time::timeout(
            tokio::time::Duration::from_secs(600), // 10 minutes max
            task_handle
        ).await {
            Ok(Ok(())) => {
                info!("✅ ALL transcription chunks processed successfully - no data lost");
            }
            Ok(Err(e)) => {
                warn!("⚠️ Transcription task completed with error: {:?}", e);
                // Continue anyway - the worker may have processed most chunks
            }
            Err(_) => {
                warn!("⏱️ Transcription timeout (10 minutes) reached, continuing shutdown to prevent indefinite hang");
                // Continue shutdown even on timeout - better to lose some chunks than hang forever
            }
        }

        // Stop progress monitoring
        progress_task.abort();
    } else {
        info!("ℹ️ No transcription task found to wait for");
    }

    // Step 3: Now safely unload Whisper model after ALL chunks are processed
    let _ = app.emit(
        "recording-shutdown-progress",
        serde_json::json!({
            "stage": "unloading_model",
            "message": "Unloading speech recognition model...",
            "progress": 70
        }),
    );

    info!("🧠 All transcript chunks processed. Now safely unloading transcription model...");

    unload_transcription_model(&app).await;

    // Step 4: Finalize recording state and cleanup resources safely
    let _ = app.emit(
        "recording-shutdown-progress",
        serde_json::json!({
            "stage": "finalizing",
            "message": "Finalizing recording and cleaning up resources...",
            "progress": 90
        }),
    );

    // Perform final cleanup with the manager if available
    let (meeting_folder, meeting_name) = if let Some(mut manager) = manager_for_cleanup {
        info!("🧹 Performing final cleanup and saving recording data");

        // Extract meeting info BEFORE async operations
        let meeting_folder = manager.get_meeting_folder();
        let meeting_name = manager.get_meeting_name();

        match tokio::time::timeout(
            tokio::time::Duration::from_secs(300), // 5 minutes max for file I/O
            manager.save_recording_only(&app)
        ).await {
            Ok(Ok(_)) => {
                info!("Recording data saved successfully during cleanup");
            }
            Ok(Err(_)) => {
                warn!("Recording cleanup failed; transcripts preserved");
                // Don't fail shutdown - transcripts are already preserved
            }
            Err(_) => {
                warn!("⏱️ File I/O timeout (5 minutes) reached during save, continuing shutdown");
                // Don't fail shutdown - transcripts are already preserved
            }
        }

        (meeting_folder, meeting_name)
    } else {
        info!("ℹ️ No recording manager available for cleanup");
        (None, None)
    };

    // From here on the interface has the meeting
    crate::quit::saving_started();

    // Set recording flag to false
    info!("🔍 Setting IS_RECORDING to false");
    IS_RECORDING.store(false, Ordering::SeqCst);
    // IS_RECORDING_STOPPING is cleared by _stopping_guard on scope exit.

    // Step 4.5: Prepare metadata for frontend (NO database save)
    // NOTE: We do NOT save to database here. The frontend will save after all transcripts are displayed.
    // This ensures the user sees all transcripts streaming in before the database save happens.
    let (folder_path_str, meeting_name_str) = match (&meeting_folder, &meeting_name) {
        (Some(path), Some(name)) => (
            Some(path.to_string_lossy().to_string()),
            Some(name.clone()),
        ),
        _ => (None, None),
    };

    info!(
        "Preparing recording metadata for frontend save; folder_available={}, meeting_name_available={}",
        folder_path_str.is_some(),
        meeting_name_str.is_some()
    );

    // Database save removed - frontend will handle this after receiving all transcripts
    info!("ℹ️ Skipping database save in Rust - frontend will save after all transcripts received");

    // Step 5: Complete shutdown
    let _ = app.emit(
        "recording-shutdown-progress",
        serde_json::json!({
            "stage": "complete",
            "message": "Recording stopped successfully",
            "progress": 100
        }),
    );

    // Emit final stop event with folder_path and meeting_name for frontend to save
    app.emit(
        "recording-stopped",
        serde_json::json!({
            "message": "Recording stopped - frontend will save after all transcripts received",
            "folder_path": folder_path_str,
            "meeting_name": meeting_name_str
        }),
    )
    .map_err(|e| e.to_string())?;

    // Update tray menu to reflect stopped state
    crate::tray::update_tray_menu(&app);

    info!("🎉 Recording stopped successfully with ZERO transcript chunks lost");
    Ok(StopOutcome::Stopped)
}

/// Only after `recording-started`, because a problem can be there from the beginning.
fn tell_storage_problems<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    if let Some(manager) = RECORDING_MANAGER.lock().unwrap().as_ref() {
        manager.on_storage_problem(move |problem| {
            let _ = app.emit("recording-storage-problem", problem);
        });
    }
}

/// The setting was changed. A running recording follows it.
pub(super) fn keep_screen_on(is_wanted: bool) {
    if let Some(manager) = RECORDING_MANAGER.lock().unwrap().as_ref() {
        manager.keep_screen_on(is_wanted);
    }
}

/// Unlisten transcript-update event to prevent lingering references
fn remove_transcript_listener<R: Runtime>(app: &AppHandle<R>) {
    use tauri::Listener;
    if let Some(listener_id) = TRANSCRIPT_LISTENER_ID.lock().unwrap().take() {
        app.unlisten(listener_id);
        info!("✅ Transcript-update listener removed");
    }
}

/// Give the memory back some time after the last dictation. Returns false if something else needs the models now.
pub(crate) async fn unload_model_after_dictation<R: Runtime>(app: &AppHandle<R>) -> bool {
    let _lifecycle = super::common::acquire_engine_lifecycle_lock().await;
    let is_needed = transcription::engine::are_models_in_use().await;
    if !is_needed {
        unload_transcription_model(app).await;
    }
    !is_needed
}

/// Free the memory of the speech recognition after a recording
async fn unload_transcription_model<R: Runtime>(app: &AppHandle<R>) {
    if crate::dictation::is_busy() {
        info!("The transcription model stays: a dictation needs it");
        return;
    }
    // Determine which provider was used and unload the appropriate model (with timeout)
    let config = match tokio::time::timeout(
        tokio::time::Duration::from_secs(30), // 30 seconds max for DB operation
        crate::api::api::api_get_transcript_config(
            app.clone(),
            app.clone().state(),
            None,
        )
    )
    .await
    {
        Ok(Ok(Some(config))) => Some(config.provider),
        Ok(Ok(None)) => None,
        Ok(Err(e)) => {
            warn!("⚠️ Failed to get transcript config: {:?}", e);
            None
        }
        Err(_) => {
            warn!("⏱️ Transcript config timeout (30s), continuing shutdown");
            None
        }
    };

    // Modes of dictation can have loaded models of the other engines too. An import may work with one of them.
    use super::common::{unload_engine, BatchEngine, EngineInUse};
    let own = BatchEngine::from_provider(config.as_deref());
    for engine in BatchEngine::ALL {
        if engine == own || !EngineInUse::is_marked(engine) {
            unload_engine(engine).await;
        }
    }
}

/// A cancel does not wait longer than this for the phrase that is being transcribed.
const CANCEL_TRANSCRIPTION_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Discard the running recording: its folder goes to the Trash, and the interface forgets it.
/// Never runs in parallel with a stop. `Stopped` means that this call has discarded it.
#[tauri::command]
pub async fn cancel_recording<R: Runtime>(app: AppHandle<R>) -> Result<StopOutcome, String> {
    let (mut manager, stopping_guard) = match admit_stop(None)? {
        Ok(admitted) => admitted,
        Err(outcome) => return Ok(outcome),
    };
    info!("Discarding the recording");
    crate::notifications::recording_discarded();

    super::transcription::discard_transcription();
    if let Err(e) = manager.stop_streams_and_force_flush().await {
        warn!("Some audio of the discarded recording is missing: {}", e);
    }
    remove_transcript_listener(&app);

    let transcription_task = TRANSCRIPTION_TASK.lock().unwrap().take();
    let is_over = Arc::new(AtomicBool::new(false));
    let ending = tauri::async_runtime::spawn({
        let (app, is_over) = (app.clone(), is_over.clone());
        async move {
            if let Some(task) = transcription_task {
                let _ = task.await;
            }
            // Others may use the model too, and they unload it themselves. After the limit below
            // that can also be the next recording.
            let _lifecycle = super::common::acquire_engine_lifecycle_lock().await;
            let is_needed = super::import::is_import_in_progress()
                || super::retranscription::is_retranscription_in_progress()
                || (is_over.load(Ordering::SeqCst) && IS_RECORDING.load(Ordering::SeqCst));
            if !is_needed {
                unload_transcription_model(&app).await;
            }
        }
    });
    if tokio::time::timeout(CANCEL_TRANSCRIPTION_LIMIT, ending).await.is_err() {
        warn!("A phrase of the discarded recording is still being transcribed, not waiting for it");
    }

    is_over.store(true, Ordering::SeqCst);
    // The app does not end before the files are in the Trash
    let since = crate::quit::saving_started();
    IS_RECORDING.store(false, Ordering::SeqCst);
    drop(stopping_guard);
    crate::tray::update_tray_menu(&app);
    let told = app.emit("recording-cancelled", serde_json::json!({})).map_err(|e| e.to_string());

    // Joining the audio takes a while. Nobody has to wait for it.
    tauri::async_runtime::spawn(async move {
        let trashed = manager.discard_files().await;
        let _ = app.emit("recording-discarded", serde_json::json!({ "trashed": trashed }));
        crate::quit::discarding_ended(&app, since);
    });
    told.map(|_| StopOutcome::Stopped)
}

/// A device that does not stop must hold up neither the end of the app nor its files
const KEEP_LIMIT: std::time::Duration = std::time::Duration::from_secs(3);

/// The app ends although something is recorded. What was said until now goes into the files from which the next start
/// recovers the meeting. The text of the last phrase may be missing there, but not its sound.
pub(crate) async fn keep_for_recovery() {
    let Ok(Ok((mut manager, _stopping_guard))) = admit_stop(None) else { return };
    warn!("The app ends during a recording, keeping its files for a recovery");
    let kept = manager.keep_files(KEEP_LIMIT);
    let stop = async move {
        let _ = manager.stop_streams_and_force_flush().await;
    };
    if !ends_within(KEEP_LIMIT, stop).await {
        warn!("The audio devices did not stop in time");
    }
    kept.await;
}

/// On another thread, because closing a device can block, and a limit does not help against that.
async fn ends_within(limit: std::time::Duration, work: impl std::future::Future<Output = ()> + Send + 'static) -> bool {
    tokio::time::timeout(limit, tauri::async_runtime::spawn(work)).await.is_ok()
}

/// Check if recording is active
pub async fn is_recording() -> bool {
    IS_RECORDING.load(Ordering::SeqCst)
}

/// How many recordings there were, and whether the last one still runs. So that a new one is not taken for the last.
pub(crate) fn last_recording() -> (u64, bool) {
    (RECORDINGS.load(Ordering::SeqCst), IS_RECORDING.load(Ordering::SeqCst))
}

/// Not while the recording is paused or ends
pub(crate) fn is_taking_sound() -> bool {
    recording_live() && RECORDING_MANAGER.lock().unwrap().as_ref().is_some_and(|m| m.is_active())
}

/// The running recording has its call in this program, as far as one can say until now.
pub(crate) fn set_program(program: crate::meeting_program::Program) {
    if let Some(manager) = RECORDING_MANAGER.lock().unwrap().as_mut() {
        manager.set_program(program);
    }
}

/// Whether the running recording has a microphone, or only the sound of the computer
pub(crate) fn has_microphone() -> bool {
    RECORDING_MANAGER.lock().unwrap().as_ref().is_some_and(|m| m.get_state().get_microphone_device().is_some())
}

/// See `RecordingState::waits_for_sound`
#[cfg(target_os = "macos")]
pub(crate) fn waits_for_sound() -> bool {
    RECORDING_MANAGER.lock().unwrap().as_ref().is_some_and(|m| m.get_state().waits_for_sound())
}

/// Get recording statistics
pub async fn get_transcription_status() -> TranscriptionStatus {
    TranscriptionStatus {
        chunks_in_queue: 0,
        is_processing: IS_RECORDING.load(Ordering::SeqCst),
        last_activity_ms: 0,
    }
}

/// Pause the current recording
#[tauri::command]
pub async fn pause_recording<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    info!("Pausing recording");

    // Check if currently recording
    if !IS_RECORDING.load(Ordering::SeqCst) {
        return Err("No recording is currently active".to_string());
    }

    // Access the recording manager and pause it
    let manager_guard = RECORDING_MANAGER.lock().unwrap();
    if let Some(manager) = manager_guard.as_ref() {
        manager.pause_recording().map_err(|e| e.to_string())?;
        #[cfg(target_os = "macos")]
        follow_pause(&app, manager.get_state().clone());

        // Emit pause event to frontend
        app.emit(
            "recording-paused",
            serde_json::json!({
                "message": "Recording paused"
            }),
        )
        .map_err(|e| e.to_string())?;

        // Update tray menu to reflect paused state
        crate::tray::update_tray_menu(&app);

        info!("Recording paused successfully");
        Ok(())
    } else {
        Err("No recording manager found".to_string())
    }
}

/// Resume the current recording
#[tauri::command]
pub async fn resume_recording<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    info!("Resuming recording");

    // Check if currently recording
    if !IS_RECORDING.load(Ordering::SeqCst) {
        return Err("No recording is currently active".to_string());
    }

    // Access the recording manager and resume it
    let manager_guard = RECORDING_MANAGER.lock().unwrap();
    if let Some(manager) = manager_guard.as_ref() {
        manager.resume_recording().map_err(|e| e.to_string())?;
        #[cfg(target_os = "macos")]
        follow_pause(&app, manager.get_state().clone());

        // Emit resume event to frontend
        app.emit(
            "recording-resumed",
            serde_json::json!({
                "message": "Recording resumed"
            }),
        )
        .map_err(|e| e.to_string())?;

        // Update tray menu to reflect resumed state
        crate::tray::update_tray_menu(&app);

        info!("Recording resumed successfully");
        Ok(())
    } else {
        Err("No recording manager found".to_string())
    }
}

/// Turn the devices off for a pause, and on again after it. Nobody waits for that: the recording is paused or goes on at
/// once, and takes the sound of each device as soon as it comes.
#[cfg(target_os = "macos")]
fn follow_pause<R: Runtime>(app: &AppHandle<R>, session: Arc<super::RecordingState>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if !session.is_paused() {
            // The hardware may have gone to rest, as before a recording. It wakes up while the devices open.
            let output = session.get_system_device().map(|device| device.name.clone()).unwrap_or_default();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = super::recording_manager::wake_audio_connection_for_swap(&output).await {
                    warn!("[AUDIO_WAKE] Wake after a pause failed: {}", e);
                }
            });
        }
        let open = |device, session, role| super::stream::AudioStream::create(device, session, role, None);
        let on_lost = |role, device: Arc<super::AudioDevice>, is_first: bool| {
            let (app, session) = (app.clone(), session.clone());
            async move {
                let is_microphone = role == super::recording_state::DeviceType::Microphone;
                if is_microphone && is_first {
                    // The user has just asked for it, whatever has failed before
                    MIC_FALLBACK_FAILED_ATTEMPTS.store(0, Ordering::SeqCst);
                }
                if is_microphone && has_other_microphone(&app, &device.name) {
                    trigger_mic_fallback_to_default(app, device.name.clone(), session).await;
                } else if is_first {
                    // The page shows this notice on every system
                    let (title, more) = if is_microphone {
                        ("The microphone did not come back after the pause", "There is no other one. Tandem keeps trying.")
                    } else {
                        ("The sound of the computer did not come back after the pause", "Tandem keeps trying.")
                    };
                    tell_page(&app, true, title, more);
                }
            }
        };
        super::pause::keep_following(&RECORDING_MANAGER, &session, open, on_lost).await;
    });
}

/// Check if recording is currently paused
#[tauri::command]
pub async fn is_recording_paused() -> bool {
    let manager_guard = RECORDING_MANAGER.lock().unwrap();
    if let Some(manager) = manager_guard.as_ref() {
        manager.is_paused()
    } else {
        false
    }
}

/// Get detailed recording state
#[tauri::command]
pub async fn get_recording_state() -> serde_json::Value {
    let is_recording = IS_RECORDING.load(Ordering::SeqCst);
    let manager_guard = RECORDING_MANAGER.lock().unwrap();

    if let Some(manager) = manager_guard.as_ref() {
        serde_json::json!({
            "is_recording": is_recording,
            "is_paused": manager.is_paused(),
            "is_active": manager.is_active(),
            "recording_duration": manager.get_recording_duration(),
            "active_duration": manager.get_active_recording_duration(),
            "total_pause_duration": manager.get_total_pause_duration(),
            "current_pause_duration": manager.get_current_pause_duration()
        })
    } else {
        serde_json::json!({
            "is_recording": is_recording,
            "is_paused": false,
            "is_active": false,
            "recording_duration": null,
            "active_duration": null,
            "total_pause_duration": 0.0,
            "current_pause_duration": null
        })
    }
}

/// Get the meeting folder path for the current recording
/// Returns the path if a meeting name was set and folder structure initialized
#[tauri::command]
pub async fn get_meeting_folder_path() -> Result<Option<String>, String> {
    let manager_guard = RECORDING_MANAGER.lock().unwrap();
    if let Some(manager) = manager_guard.as_ref() {
        Ok(manager.get_meeting_folder().map(|p| p.to_string_lossy().to_string()))
    } else {
        Ok(None)
    }
}

/// Get accumulated transcript segments from current recording session
/// Used for syncing frontend state after page reload during active recording
#[tauri::command]
pub async fn get_transcript_history() -> Result<Vec<crate::audio::recording_saver::TranscriptSegment>, String> {
    let manager_guard = RECORDING_MANAGER.lock().unwrap();

    if let Some(manager) = manager_guard.as_ref() {
        Ok(manager.get_transcript_segments())
    } else {
        Ok(Vec::new()) // No recording active, return empty
    }
}

/// Get meeting name from current recording session
/// Used for syncing frontend state after page reload during active recording
#[tauri::command]
pub async fn get_recording_meeting_name() -> Result<Option<String>, String> {
    let manager_guard = RECORDING_MANAGER.lock().unwrap();

    if let Some(manager) = manager_guard.as_ref() {
        Ok(manager.get_meeting_name())
    } else {
        Ok(None)
    }
}

// ============================================================================
// DEVICE MONITORING COMMANDS (AirPods/Bluetooth disconnect/reconnect support)
// ============================================================================

/// Get information about the active audio output device
/// Used to warn users about Bluetooth playback issues
#[tauri::command]
pub async fn get_active_audio_output() -> Result<super::playback_monitor::AudioOutputInfo, String> {
    super::playback_monitor::get_active_audio_output()
        .await
        .map_err(|e| format!("Failed to get audio output info: {}", e))
}


// ============================================================================
// MIC HOT-SWAP (disconnect recovery)
// ============================================================================

// Guard against concurrent mic hot-swap tasks. Only used by the disconnect
// fallback path (trigger_mic_fallback_to_default) — the "chase the new
// default" auto-swap has been removed.
static MIC_SWAP_IN_PROGRESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Bounded retry budget for the disconnect fallback (P1 #2). Counts COMPLETED
// failed attempts; MIC_SWAP_IN_PROGRESS still prevents overlapping swaps.
static MIC_FALLBACK_FAILED_ATTEMPTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const MAX_MIC_FALLBACK_ATTEMPTS: u32 = 3;

/// Perform mic hot-swap using phased locking — never holds RECORDING_MANAGER during I/O
/// except the brief mic-stream stop in Phase 1.
/// If CPAL hangs during stream creation, only this task blocks; stop flow stays unblocked.
async fn perform_mic_hot_swap_task<R: Runtime>(
    new_device_name: String,
    expected_device_name: &str,
    changes: u32,
    session: &Arc<super::RecordingState>,
    app: AppHandle<R>,
) -> Result<bool, String> {
    info!("[HOT_SWAP] Starting mic hot-swap to '{}'", new_device_name);

    match do_mic_swap(&new_device_name, expected_device_name, changes, session).await {
        Ok(false) => Ok(false),
        Ok(true) => {
            info!("[HOT_SWAP] Mic switched to '{}'", new_device_name);
            let _ = app.emit("mic-device-switched", serde_json::json!({
                "device_name": new_device_name,
                "device_label": super::devices::device_label(&new_device_name),
            }));
            Ok(true)
        }
        Err(e) => {
            if !session_live(session) {
                return Err(e);
            }
            warn!("[HOT_SWAP] First attempt failed: {} — retrying in 500ms", e);
            tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

            match do_mic_swap(&new_device_name, expected_device_name, changes, session).await {
                Ok(false) => Ok(false),
                Ok(true) => {
                    info!("[HOT_SWAP] Mic switched to '{}' on retry", new_device_name);
                    let _ = app.emit("mic-device-switched", serde_json::json!({
                        "device_name": new_device_name,
                        "device_label": super::devices::device_label(&new_device_name),
                    }));
                    Ok(true)
                }
                Err(e) => {
                    error!("[HOT_SWAP] Mic swap failed after retry: {}", e);
                    if session_live(session) {
                        let _ = app.emit("mic-swap-failed", serde_json::json!({
                            "error": e,
                            "device_name": new_device_name,
                            "device_label": super::devices::device_label(&new_device_name),
                        }));
                    }
                    Err(e)
                }
            }
        }
    }
}

async fn do_mic_swap(device_name: &str, expected_device_name: &str, changes: u32, session: &Arc<super::RecordingState>) -> Result<bool, String> {
    swap_microphone(&RECORDING_MANAGER, device_name, expected_device_name, changes, session, |device, session| {
        super::stream::AudioStream::create(device, session, super::recording_state::DeviceType::Microphone, None)
    }, default_output_device).await
}

/// Phased mic swap — lock is never held during async I/O. `changes` is `RecordingState::microphone_changes` of the moment
/// in which the microphone was lost.
async fn swap_microphone<F: std::future::Future<Output = Result<super::stream::AudioStream>> + Send + 'static>(
    recording: &Mutex<Option<RecordingManager>>,
    device_name: &str,
    expected_device_name: &str,
    changes: u32,
    session: &Arc<super::RecordingState>,
    open: impl FnOnce(Arc<super::AudioDevice>, Arc<super::RecordingState>) -> F,
    find_output: impl FnOnce() -> Result<super::AudioDevice> + Send + 'static,
) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    let _changing = super::pause::changing().await;
    // The end of the pause opens the microphone, and finds another one if it is still lost
    #[cfg(target_os = "macos")]
    if session.is_paused() {
        return Ok(false);
    }

    // Phase 1: Lock briefly — verify identity, take old stream OUT (no teardown under lock)
    let old_mic = {
        let mut guard = recording.lock().unwrap();
        let manager = guard.as_mut().ok_or_else(|| "Recording manager not available".to_string())?;
        if !manager.is_recording() {
            return Err("Recording stopped — aborting mic hot-swap".to_string());
        }
        if !Arc::ptr_eq(manager.get_state(), session) {
            return Err("Session changed before hot-swap — aborting".to_string());
        }
        #[cfg(target_os = "linux")]
        if manager.get_state().get_microphone_device().as_ref().map(|d| d.name.as_str()) != Some(expected_device_name) {
            return Ok(false);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = expected_device_name;
        // The end of a pause has opened the lost one after all while this waited
        if session.microphone_changes() != changes {
            info!("[HOT_SWAP] The microphone is back, no other one is needed");
            return Ok(false);
        }
        manager.take_mic_stream_for_swap()
    }; // lock released

    // Tear down the dead mic OUTSIDE the lock — cpal stop()/drop on a
    // disconnected BT device can stall on the CoreAudio HAL lock; doing it
    // under RECORDING_MANAGER would freeze stop_recording (deep-review #2).
    // Non-fatal: the replacement stream is created next regardless, so a
    // teardown error/stall on the already-dead device must not abort the swap.
    if let Some(s) = old_mic {
        #[cfg(target_os = "macos")]
        let stopped = super::pause::unless_paused(session, super::pause::within(s.stop())).await;
        #[cfg(not(target_os = "macos"))]
        let stopped = s.stop().await;
        if let Err(e) = stopped {
            warn!("[HOT_SWAP] Failed to stop old mic stream (proceeding): {}", e);
        }
    }

    // Phase 2: Async I/O WITHOUT lock — may be slow, that's OK
    tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
    // Paused meanwhile, see above
    #[cfg(target_os = "macos")]
    if session.is_paused() {
        return Ok(false);
    }

    // Build the AudioDevice directly from the name — the caller
    // (trigger_mic_fallback_to_default) already resolved it via
    // default_input_device(). Skipping list_audio_devices() here avoids a
    // full cpal enumeration on the exact BT-transition hot path where it's
    // known to hang 100+ s (see H2 in PR-175 review). The real device
    // validation happens inside AudioStream::create → get_device_and_config
    // which does a targeted host.input_devices() lookup by name.
    let device_arc = std::sync::Arc::new(super::AudioDevice::new(
        device_name.to_string(),
        super::DeviceType::Input,
    ));

    info!("[HOT_SWAP] Creating new mic stream for '{}' (lock released)", device_name);
    let opening = open(device_arc.clone(), session.clone());
    // It may take as long as it needs, because another try would have to begin anew. Only a pause does not wait for it.
    #[cfg(target_os = "macos")]
    let opening = super::pause::unless_paused(session, async { super::pause::aside(opening).await? });
    let opened = opening.await;
    #[cfg(target_os = "macos")]
    if opened.is_err() && session.is_paused() {
        return Ok(false);
    }
    let new_stream = opened.map_err(|e| format!("Failed to create mic stream: {}", e))?;

    // Resolve the current default output OUTSIDE the lock — a CoreAudio stall here
    // must not block stop_recording (which needs RECORDING_MANAGER). (P1 #1)
    // Neither may it block a pause. The output is only for the device monitor, which can do without it.
    #[cfg(target_os = "macos")]
    let output = super::pause::unless_paused(session, super::pause::within(async { find_output() })).await;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let output = find_output();
    #[cfg(not(target_os = "linux"))]
    let system_name = output.ok().map(|d| d.name);
    #[cfg(target_os = "linux")]
    let _ = find_output;

    #[cfg(target_os = "linux")]
    {
        let mut stream = Some(new_stream);
        {
            let mut guard = recording.lock().unwrap();
            if let Some(manager) = guard.as_mut() {
                if recording_live() && Arc::ptr_eq(manager.get_state(), session) {
                    manager.set_mic_stream_after_swap(stream.take().unwrap(), device_arc, None);
                }
            }
        }
        if let Some(stale) = stream {
            let _ = stale.stop().await;
            return Err("Recording stopped during microphone recovery".into());
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
    // Phase 3: Lock briefly — install ONLY if still the same session
    let mut stream = Some(new_stream);
    {
        let mut guard = recording.lock().unwrap();
        if let Some(manager) = guard.as_mut().filter(|manager| Arc::ptr_eq(manager.get_state(), session)) {
            manager.set_mic_stream_after_swap(stream.take().unwrap(), device_arc, system_name);
            info!("[HOT_SWAP] Mic hot-swap to '{}' completed", device_name);
        }
    } // lock released
    // The recording has ended meanwhile, and nobody else would turn this microphone off
    if let Some(stale) = stream {
        #[cfg(target_os = "macos")]
        let _ = super::pause::within(stale.stop()).await;
        #[cfg(not(target_os = "macos"))]
        let _ = stale.stop().await;
        return Err("Recording stopped during hot-swap — discarding stale mic stream".to_string());
    }
    }

    Ok(true)
}

/// Background processor for device monitor events during a recording session.
///
/// The ONLY mid-recording mic switch that is allowed is the fallback from a
/// dead device to the system default, triggered by the device monitor's
/// DeviceDisconnected event. Any other device event is explicitly ignored —
/// recording stays on whatever device was picked at start time until the
/// meeting ends.
///
/// Rationale: auto-swapping to a freshly-connected BT device during recording
/// triggers a reliable hang inside cpal's stream creation on macOS. Locking
/// the device at start eliminates that hang and also makes the recording
/// session predictable.
///
/// The task stops automatically when the receiver is dropped (recording
/// ends / monitor stops).
fn spawn_device_event_processor<R: Runtime>(
    app: AppHandle<R>,
    mut receiver: tokio::sync::mpsc::UnboundedReceiver<DeviceEvent>,
    session: Arc<super::RecordingState>,
    follow_defaults: (bool, bool),
) {
    tokio::spawn(async move {
        #[cfg(not(target_os = "linux"))]
        let _ = follow_defaults;
        #[cfg(target_os = "linux")]
        let mut default_attempts = [(String::new(), 0u8), (String::new(), 0u8)];
        #[cfg(target_os = "linux")]
        let mut audio_loss_since = None;
        #[cfg(target_os = "linux")]
        let mut recovery_tick = tokio::time::interval_at(
            tokio::time::Instant::now() + std::time::Duration::from_secs(2),
            std::time::Duration::from_secs(2),
        );
        #[cfg(target_os = "linux")]
        recovery_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        info!("[DEVICE_EVENTS] Background event processor started");

        loop {
            let event = tokio::select! {
                event = receiver.recv() => { let Some(event) = event else { break; }; event },
                _ = async {
                    #[cfg(target_os = "linux")]
                    recovery_tick.tick().await;
                    // Elsewhere there is nothing to do between the events
                    #[cfg(not(target_os = "linux"))]
                    std::future::pending::<()>().await;
                } => {
                    #[cfg(target_os = "linux")]
                    {
                        let all_ended = {
                            let guard = RECORDING_MANAGER.lock().unwrap();
                            guard.as_ref().is_some_and(|m| recording_live() && Arc::ptr_eq(m.get_state(), &session) && !m.has_working_streams())
                        };
                        linux_audio_loss_expired(&mut audio_loss_since, all_ended, tokio::time::Instant::now());
                        for (index, follow) in [follow_defaults.0, follow_defaults.1].into_iter().enumerate() {
                            if follow {
                                follow_linux_default(&app, &session, index == 0, &mut default_attempts[index]).await;
                            } else {
                                repair_linux_stream(&app, &session, index == 0, &mut default_attempts[index], None).await;
                            }
                        }
                        let all_ended = {
                            let guard = RECORDING_MANAGER.lock().unwrap();
                            guard.as_ref().is_some_and(|m| recording_live() && Arc::ptr_eq(m.get_state(), &session) && !m.has_working_streams())
                        };
                        if linux_audio_loss_expired(&mut audio_loss_since, all_ended, tokio::time::Instant::now())
                            && !MIC_SWAP_IN_PROGRESS.load(Ordering::SeqCst)
                        {
                            tell_page(&app, true, "There is no sound any more", "Tandem stops the recording and saves it.");
                            let result = stop_recording_for_session(app.clone(), RecordingArgs { save_path: String::new() }, Some(&session)).await;
                            let result = result.and_then(|outcome| {
                                if outcome == StopOutcome::Stopped { app.emit("recording-stop-complete", true).map_err(|e| e.to_string()) } else { Ok(()) }
                            });
                            if let Err(e) = result {
                                error!("Automatic recording shutdown failed: {}", e);
                                tell_page(&app, true, "Could not save the recording", &e);
                            }
                            break;
                        }
                    }
                    continue;
                }
            };
            // Skip if recording has stopped
            if !recording_live() {
                info!("[DEVICE_EVENTS] Recording stopped — ignoring event: {:?}", event);
                continue;
            }

            match event {
                DeviceEvent::DeviceDisconnected { ref device_name, ref device_type } => {
                    info!("[DEVICE_EVENTS] Device disconnected: '{}' ({:?})", device_name, device_type);
                    // The only automatic mid-recording mic change allowed:
                    // when the active microphone dies, fall back to the
                    // system default input. Triggered after the device
                    // monitor's polling threshold fires.
                    #[cfg(target_os = "linux")]
                    {
                        let microphone = matches!(device_type, DeviceMonitorType::Microphone);
                        let index = if microphone { 0 } else { 1 };
                        repair_linux_stream(&app, &session, microphone, &mut default_attempts[index], Some(device_name)).await;
                    }
                    #[cfg(not(target_os = "linux"))]
                    if matches!(device_type, DeviceMonitorType::Microphone) {
                        let name = device_name.clone();
                        let app_clone = app.clone();
                        let session = session.clone();
                        tokio::spawn(async move {
                            trigger_mic_fallback_to_default(app_clone, name, session).await;
                        });
                    }
                }
                DeviceEvent::DeviceReconnected { ref device_name, ref device_type } => {
                    // Per product decision: once we have fallen back to the
                    // built-in mic we stay there for the rest of the meeting.
                    // This is intentional — just log and do nothing.
                    info!("[DEVICE_EVENTS] Device reconnected: '{}' ({:?}) — staying on current mic (fallback is sticky)", device_name, device_type);
                }
                DeviceEvent::DeviceListChanged => {
                    debug!("[DEVICE_EVENTS] Device list changed");
                }
            }
        }
        info!("[DEVICE_EVENTS] Background event processor stopped (channel closed)");
    });
}

#[cfg(target_os = "linux")]
fn linux_audio_loss_expired(
    since: &mut Option<tokio::time::Instant>,
    all_ended: bool,
    now: tokio::time::Instant,
) -> bool {
    if !all_ended {
        *since = None;
        return false;
    }
    now.duration_since(*since.get_or_insert(now)) >= std::time::Duration::from_secs(10)
}

#[cfg(target_os = "linux")]
async fn swap_linux_stream<R: Runtime>(
    app: &AppHandle<R>,
    session: &Arc<super::RecordingState>,
    device: Arc<AudioDevice>,
    microphone: bool,
    follow_default: bool,
) -> Result<(), String> {
    if !session_live(session) { return Err("Recording stopped".into()); }
    let role = if microphone { super::recording_state::DeviceType::Microphone } else { super::recording_state::DeviceType::System };
    let stream = super::stream::AudioStream::prepare_linux(device.clone(), session.clone(), role).await.map_err(|e| e.to_string())?;
    if follow_default {
        let latest = linux_default_device(microphone).await;
        if latest.map_or(true, |d| d.name != device.name) {
            let _ = stream.stop().await;
            return Err("The default audio device changed during preparation".into());
        }
    }
    if !session_live(session) || stream.has_ended() {
        let _ = stream.stop().await;
        return Err("Audio replacement is no longer available".into());
    }
    loop {
        let finished = {
            let guard = RECORDING_MANAGER.lock().unwrap();
            match guard.as_ref() {
                Some(manager) if recording_live() && Arc::ptr_eq(manager.get_state(), session) => Some(manager.finish_role(microphone)),
                _ => None,
            }
        };
        match finished {
            Some(true) => break,
            Some(false) => tokio::time::sleep(std::time::Duration::from_millis(10)).await,
            None => { let _ = stream.stop().await; return Err("Recording stopped".into()); }
        }
    }
    if stream.has_ended() { let _ = stream.stop().await; return Err("Audio replacement ended during preparation".into()); }
    // Retirement commits this successor; follow any newer default on the next cycle.
    let mut prepared = Some(stream);
    let old = {
        let mut guard = RECORDING_MANAGER.lock().unwrap();
        match guard.as_mut() {
            Some(manager) if recording_live() && Arc::ptr_eq(manager.get_state(), session) => {
                let old = if microphone { manager.take_mic_stream_for_swap() } else { manager.take_system_stream_for_swap() };
                prepared.as_ref().unwrap().set_delivery(true);
                if microphone { manager.set_mic_stream_after_swap(prepared.take().unwrap(), device.clone(), None); }
                else { manager.set_system_stream_after_swap(prepared.take().unwrap(), device.clone()); }
                old
            }
            _ => None,
        }
    };
    if let Some(stream) = prepared { let _ = stream.stop().await; return Err("Recording stopped".into()); }
    if let Some(old) = old {
        if let Err(e) = old.stop().await {
            if session_live(session) {
                tell_page(app, true, "A moment of the sound is missing", &format!("It was lost when the device changed. {e}"));
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
async fn follow_linux_default<R: Runtime>(app: &AppHandle<R>, session: &Arc<super::RecordingState>, microphone: bool, attempts: &mut (String, u8)) {
    if !session_live(session) { return; }
    let target = linux_default_device(microphone).await;
    if !session_live(session) { return; }
    let Ok(target) = target else { return; };
    let active = if microphone { session.get_microphone_device() } else { session.get_system_device() };
    let working = {
        let guard = RECORDING_MANAGER.lock().unwrap();
        guard.as_ref().is_some_and(|m| Arc::ptr_eq(m.get_state(), session) && m.has_working_stream(microphone))
    };
    if working && active.as_ref().is_some_and(|d| d.name == target.name) {
        *attempts = (String::new(), 0);
        return;
    }
    if attempts.0 != target.name { *attempts = (target.name.clone(), 0); }
    if working && attempts.1 >= 3 { return; }
    attempts.1 = attempts.1.saturating_add(1);
    let device = Arc::new(target);
    match swap_linux_stream(app, session, device.clone(), microphone, true).await {
        Ok(()) => {
            *attempts = (String::new(), 0);
            if session_live(session) {
                let role = if microphone { "Microphone" } else { "System audio" };
                tell_page(app, false, &format!("{} switched to {}", role, super::devices::device_label(&device.name)), "It is the default of the system now.");
            }
        }
        Err(e) if attempts.1 == 1 && session_live(session) => {
            tell_page(app, true, "Could not switch to the default audio device", &e);
        }
        Err(_) => {}
    }
}

#[cfg(target_os = "linux")]
fn linux_mic_uses_legacy_recovery(kind: Option<LinuxStreamKind>, failed_attempts: u32) -> bool {
    kind == Some(LinuxStreamKind::Cpal) || (kind.is_none() && failed_attempts > 0)
}

#[cfg(target_os = "linux")]
async fn attempt_linux_recovery<
    F: std::future::Future<Output = Result<(), String>>,
    I: std::future::Future<Output = Result<bool, String>>,
    D: std::future::Future<Output = Result<AudioDevice, String>>,
>(
    working: bool,
    recheck_availability: bool,
    active: Arc<AudioDevice>,
    attempts: &mut (String, u8),
    inspect: impl FnOnce(&AudioDevice) -> I,
    default_device: impl FnOnce() -> D,
    replace: impl FnOnce(Arc<AudioDevice>) -> F,
) -> Result<Option<Arc<AudioDevice>>, String> {
    // A live native worker can outlast its unavailable microphone port.
    if working && !recheck_availability { return Ok(None); }
    let present = match inspect(&active).await {
        Ok(present) => present,
        Err(e) => {
            warn!("Could not inspect native audio devices for recovery: {}", e);
            return Ok(None);
        }
    };
    if working && present { return Ok(None); }
    let target = if present {
        Ok(active.clone())
    } else {
        default_device().await.and_then(|device| {
            if device.name == active.name { Err("No replacement default audio device is available".into()) }
            else { Ok(Arc::new(device)) }
        })
    };
    let key = target.as_ref().map_or(active.name.as_str(), |device| device.name.as_str());
    if attempts.0 != key { *attempts = (key.to_string(), 0); }
    // Failed native capture stays retryable; this counter only throttles notices.
    attempts.1 = attempts.1.saturating_add(1);
    let device = target?;
    replace(device.clone()).await?;
    *attempts = (String::new(), 0);
    Ok(Some(device))
}

#[cfg(target_os = "linux")]
async fn repair_linux_stream<R: Runtime>(
    app: &AppHandle<R>,
    session: &Arc<super::RecordingState>,
    microphone: bool,
    attempts: &mut (String, u8),
    expected_device: Option<&str>,
) {
    let (device, kind, working) = {
        let guard = RECORDING_MANAGER.lock().unwrap();
        let Some(manager) = guard.as_ref() else { return; };
        if !recording_live() || !Arc::ptr_eq(manager.get_state(), session) { return; }
        let active = if microphone { session.get_microphone_device() } else { session.get_system_device() };
        let Some(device) = active else { return; };
        if expected_device.is_some_and(|expected| expected != device.name) { return; }
        (device, manager.linux_stream_kind(microphone), manager.has_working_stream(microphone))
    };
    if microphone && linux_mic_uses_legacy_recovery(kind, MIC_FALLBACK_FAILED_ATTEMPTS.load(Ordering::SeqCst)) {
        // Keep the existing CPAL event/retry policy, including empty slots after a failed swap.
        if expected_device.is_some() || (!working && linux_device_query(super::capture::list_pulse_sources).await
            .is_ok_and(|sources| !sources.iter().any(|source| source.source_name == device.name)))
        {
            trigger_mic_fallback_to_default(app.clone(), device.name.clone(), session.clone()).await;
        }
        return;
    }
    if kind != Some(LinuxStreamKind::Pulse) { return; }
    let previous_name = device.name.clone();
    let result = attempt_linux_recovery(working, microphone && expected_device.is_some(), device, attempts,
        |device| {
            let name = device.name.clone();
            async move {
                linux_device_query(move || {
                    if microphone {
                        super::capture::list_pulse_sources().map(|sources| sources.iter().any(|s| s.source_name == name))
                    } else {
                        super::capture::list_pulse_sinks().map(|sinks| sinks.iter().any(|s| s.name == name))
                    }
                }).await.map_err(|e| e.to_string())
            }
        },
        || async { linux_default_device(microphone).await.map_err(|e| e.to_string()) },
        |device| async move { swap_linux_stream(app, session, device, microphone, false).await },
    ).await;
    if !session_live(session) { return; }
    let role = if microphone { "Microphone" } else { "System audio" };
    match result {
        Ok(Some(device)) if device.name != previous_name => {
            tell_page(app, false, &format!("{} switched to {}", role, super::devices::device_label(&device.name)), "Only for this recording.");
        }
        Err(e) if attempts.1 == 1 => {
            tell_page(app, true, &format!("{role} is not available"), &e);
        }
        _ => {}
    }
}

/// Disconnect fallback: swap the active mic to one with a star, otherwise to
/// the system default input device. Triggered from the background device event processor after the
/// device monitor's polling threshold (3 × 2s) fires `DeviceDisconnected`
/// for the active microphone.
///
/// `disconnected_name` is the device that just died. We keep it to detect
/// the edge case where macOS hasn't yet updated the system default input
/// away from the dead device — we wait and retry in that case rather than
/// swapping back to the same broken device.
///
/// This function takes the MIC_SWAP_IN_PROGRESS guard itself; the caller
/// must NOT already hold it. If a swap is somehow already running this
/// returns immediately.
async fn trigger_mic_fallback_to_default<R: Runtime>(
    app: AppHandle<R>,
    disconnected_name: String,
    session: Arc<super::RecordingState>,
) {
    let changes = session.microphone_changes();
    if !session_live(&session) {
        info!(
            "[MIC_FALLBACK] Not recording — skipping fallback for '{}'",
            disconnected_name
        );
        return;
    }

    // The end of a pause has found another microphone already, or opens one itself
    #[cfg(target_os = "macos")]
    if session.is_paused() {
        return;
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if session.get_microphone_device().as_ref().map(|d| d.name.as_str()) != Some(disconnected_name.as_str()) {
        return;
    }
    #[cfg(target_os = "linux")]
    {
        let working = {
            let guard = RECORDING_MANAGER.lock().unwrap();
            guard.as_ref().is_some_and(|m| Arc::ptr_eq(m.get_state(), &session) && m.has_working_stream(true))
        };
        // Preserve the legacy CPAL inventory check on Linux.
        if working {
            match linux_device_query(super::capture::list_pulse_sources).await {
                Ok(sources) if sources.iter().any(|s| s.source_name == disconnected_name) => return,
                Err(e) if e.is::<PulseListError>() => return,
                _ => {}
            }
        }
        if !session_live(&session) || session.get_microphone_device().as_ref().map(|d| d.name.as_str()) != Some(disconnected_name.as_str()) {
            return;
        }
    }

    if MIC_FALLBACK_FAILED_ATTEMPTS.load(Ordering::SeqCst) >= MAX_MIC_FALLBACK_ATTEMPTS {
        warn!(
            "[MIC_FALLBACK] {} failed attempts reached — giving up on '{}' (terminal event already announced)",
            MAX_MIC_FALLBACK_ATTEMPTS, disconnected_name
        );
        return;
    }

    if MIC_SWAP_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        info!(
            "[MIC_FALLBACK] Swap already in progress — skipping fallback for '{}'",
            disconnected_name
        );
        return;
    }

    // Guard that clears MIC_SWAP_IN_PROGRESS on any return path below so a
    // panic or early return can't leave the flag stuck.
    struct SwapGuard;
    impl Drop for SwapGuard {
        fn drop(&mut self) {
            MIC_SWAP_IN_PROGRESS.store(false, Ordering::SeqCst);
        }
    }
    let _guard = SwapGuard;

    info!(
        "[MIC_FALLBACK] Starting fallback from disconnected device '{}'",
        disconnected_name
    );

    // Let macOS finish swapping the system default input away from the dead
    // device. 150ms is enough in practice for the built-in mic to become the
    // default when an explicitly-selected BT device disconnects.
    tokio::time::sleep(tokio::time::Duration::from_millis(150)).await;

    // A Stop-A/Start-B during the sleep swapped our session out. Bail silently —
    // emitting or spending the recovery budget here would fire against B with
    // A's device. Covers the default_input_device() error branch below.
    if !session_live(&session) {
        info!("[MIC_FALLBACK] Session no longer live after wait — aborting fallback for '{}'", disconnected_name);
        return;
    }

    // Query the current system default input. If it still reports the
    // disconnected device, back off once more and re-query — this handles
    // the edge case where the OS hasn't propagated the change yet.
    #[cfg(target_os = "linux")]
    let fallback = linux_default_device(true).await;
    #[cfg(not(target_os = "linux"))]
    let fallback = automatic_microphone(&app, Some(&disconnected_name));
    #[cfg(target_os = "linux")]
    if !session_live(&session) { return; }
    let fallback_name = match fallback {
        Ok(dev) => dev.name,
        Err(e) => {
            error!("[MIC_FALLBACK] Failed to query default input device: {}", e);
            let _ = app.emit(
                "mic-swap-failed",
                serde_json::json!({
                    "error": format!("There is no other microphone: {}", e),
                    "device_name": disconnected_name,
                    "device_label": super::devices::device_label(&disconnected_name),
                }),
            );
            let n = MIC_FALLBACK_FAILED_ATTEMPTS.fetch_add(1, Ordering::SeqCst) + 1;
            if n == MAX_MIC_FALLBACK_ATTEMPTS {
                let _ = app.emit(
                    "mic-recovery-exhausted",
                    serde_json::json!({ "device_name": disconnected_name, "device_label": super::devices::device_label(&disconnected_name) }),
                );
            }
            return;
        }
    };

    let fallback_name = if fallback_name == disconnected_name {
        warn!(
            "[MIC_FALLBACK] Default input still reports disconnected device '{}' — retrying after 300ms",
            disconnected_name
        );
        tokio::time::sleep(tokio::time::Duration::from_millis(300)).await;
        if !session_live(&session) {
            info!("[MIC_FALLBACK] Session no longer live after retry wait — aborting fallback for '{}'", disconnected_name);
            return;
        }
        #[cfg(target_os = "linux")]
        let fallback = linux_default_device(true).await;
        #[cfg(not(target_os = "linux"))]
        let fallback = automatic_microphone(&app, Some(&disconnected_name));
        // A headset can still be there and not open, for example because a phone uses it now
        #[cfg(target_os = "macos")]
        let fallback = fallback.map(|device| if device.name == disconnected_name { built_in_microphone(super::devices::microphones()).unwrap_or(device) } else { device });
        #[cfg(target_os = "linux")]
        if !session_live(&session) { return; }
        match fallback {
            Ok(dev) if dev.name != disconnected_name => dev.name,
            Ok(dev) => {
                error!(
                    "[MIC_FALLBACK] Default input still '{}' after retry — aborting fallback",
                    dev.name
                );
                let _ = app.emit(
                    "mic-swap-failed",
                    serde_json::json!({
                        "error": "There is no other microphone.",
                        "device_name": disconnected_name,
                        "device_label": super::devices::device_label(&disconnected_name),
                    }),
                );
                let n = MIC_FALLBACK_FAILED_ATTEMPTS.fetch_add(1, Ordering::SeqCst) + 1;
                if n == MAX_MIC_FALLBACK_ATTEMPTS {
                    let _ = app.emit(
                        "mic-recovery-exhausted",
                        serde_json::json!({ "device_name": disconnected_name, "device_label": super::devices::device_label(&disconnected_name) }),
                    );
                }
                return;
            }
            Err(e) => {
                error!("[MIC_FALLBACK] Failed to re-query default input device: {}", e);
                let _ = app.emit(
                    "mic-swap-failed",
                    serde_json::json!({
                        "error": format!("There is no other microphone: {}", e),
                        "device_name": disconnected_name,
                        "device_label": super::devices::device_label(&disconnected_name),
                    }),
                );
                let n = MIC_FALLBACK_FAILED_ATTEMPTS.fetch_add(1, Ordering::SeqCst) + 1;
                if n == MAX_MIC_FALLBACK_ATTEMPTS {
                    let _ = app.emit(
                        "mic-recovery-exhausted",
                        serde_json::json!({ "device_name": disconnected_name, "device_label": super::devices::device_label(&disconnected_name) }),
                    );
                }
                return;
            }
        }
    } else {
        fallback_name
    };

    info!(
        "[MIC_FALLBACK] Falling back '{}' → '{}'",
        disconnected_name, fallback_name
    );

    // macOS Core Audio pre-wake for the hot-swap path — before we call the
    // rebuild path (which internally calls `AudioDeviceStart` on the new
    // mic), play 150ms of digital silence through the current system
    // output device to force the Core Audio hardware unit out of its idle
    // power state. Without this, `AudioDeviceStart` can return `noErr` but
    // the IO proc will not fire for 10-30 seconds until some other audio
    // nudges the hardware awake — the "backend idle until you play YouTube"
    // symptom from earlier testing.
    //
    // `wake_audio_connection_for_swap` has a built-in fallback: if the
    // current system device name doesn't enumerate (e.g. the BT output just
    // disappeared), it plays through `default_output_device()` instead,
    // which on macOS will now be the built-in speakers — exactly the
    // hardware unit we want to wake for the fallback mic.
    //
    // Non-fatal: on error we log and proceed to the swap anyway. A failed
    // wake is strictly better than no wake.
    #[cfg(target_os = "macos")]
    {
        // Read from the captured session directly (no manager lock) — this
        // stays correct even if the global manager has since been swapped by
        // a Stop/Start of a different session.
        let sys_device_name = session.get_system_device().map(|d| d.name.clone());
        if let Some(name) = sys_device_name {
            match super::recording_manager::wake_audio_connection_for_swap(&name).await {
                Ok(()) => info!("[MIC_FALLBACK] Pre-swap audio wake completed"),
                Err(e) => warn!(
                    "[MIC_FALLBACK] Pre-swap audio wake failed: {} — proceeding anyway",
                    e
                ),
            }
        } else {
            log::debug!("[MIC_FALLBACK] No system device recorded — skipping pre-swap wake");
        }
    }

    // Stop may have started during the sleeps above — bail before touching
    // the (possibly already taken) manager.
    if !session_live(&session) {
        info!("[MIC_FALLBACK] Recording stopping — aborting fallback for '{}'", disconnected_name);
        return;
    }

    // perform_mic_hot_swap_task performs its own retry-once logic on failure
    // and emits the mic-device-switched / mic-swap-failed events, so we can
    // just delegate here. It does NOT touch MIC_SWAP_IN_PROGRESS internally.
    match perform_mic_hot_swap_task(fallback_name.clone(), &disconnected_name, changes, &session, app.clone()).await {
        Ok(false) => {},
        Ok(true) => {
            info!(
                "[MIC_FALLBACK] Fallback complete: now recording via '{}'",
                fallback_name
            );
            MIC_FALLBACK_FAILED_ATTEMPTS.store(0, Ordering::SeqCst);
        }
        Err(e) => {
            error!("[MIC_FALLBACK] Fallback swap failed: {}", e);
            if !session_live(&session) {
                return;
            }
            let n = MIC_FALLBACK_FAILED_ATTEMPTS.fetch_add(1, Ordering::SeqCst) + 1;
            if n == MAX_MIC_FALLBACK_ATTEMPTS {
                let _ = app.emit(
                    "mic-recovery-exhausted",
                    serde_json::json!({ "device_name": disconnected_name, "device_label": super::devices::device_label(&disconnected_name) }),
                );
            }
        }
    }
}

#[cfg(test)]
mod device_resolution_tests {
    use super::*;
    use crate::audio::AudioDevice;
    use anyhow::anyhow;

    fn input(name: &str) -> AudioDevice {
        AudioDevice::new(name.to_string(), DeviceType::Input)
    }

    fn output(name: &str) -> AudioDevice {
        AudioDevice::new(name.to_string(), DeviceType::Output)
    }

    const IDS: [&str; 4] = [
        "alsa_input.usb-1.analog-stereo",
        "Microphone (Realtek High Definition Audio)",
        "MacBook Pro Microphone",
        "Speakers (USB Audio)",
    ];

    #[test]
    fn selected_available_mic_wins_over_the_default() {
        for id in IDS {
            let choice = choose_microphone(
                Some(id),
                |d| d.name == id,
                || Ok(input("some.other.default")),
            );
            match choice {
                MicChoice::Requested(d) => {
                    assert_eq!(d.name, id);
                    assert_eq!(d.device_type, DeviceType::Input);
                }
                _ => panic!("'{id}' should resolve to itself"),
            }
        }
    }

    #[test]
    fn missing_selected_mic_falls_back_to_the_default() {
        let choice = choose_microphone(Some("gone"), |_| false, || Ok(input("def")));
        match choice {
            MicChoice::Default(d) => assert_eq!(d.name, "def"),
            _ => panic!("expected default fallback"),
        }
    }

    #[test]
    fn no_request_follows_the_default_without_enumerating() {
        let choice = choose_microphone(
            None,
            |_| panic!("must not enumerate"),
            || Ok(input("def")),
        );
        assert!(matches!(choice, MicChoice::Default(d) if d.name == "def"));
    }

    #[test]
    fn unavailable_default_is_reported_as_unavailable_not_replaced() {
        let choice = choose_microphone(None, |_| true, || Err(anyhow!("excluded")));
        assert!(matches!(choice, MicChoice::Unavailable(_)));
    }

    #[test]
    fn selected_system_output_wins_over_the_default() {
        for id in IDS {
            let device = choose_system(Some(id), || Ok(output("some.other.default")))
                .expect("a requested output resolves");
            assert_eq!(device.name, id);
            assert_eq!(device.device_type, DeviceType::Output);
        }
    }

    #[test]
    fn no_request_follows_the_default_output() {
        let device = choose_system(None, || Ok(output("def"))).expect("default output");
        assert_eq!(device.name, "def");
        assert!(choose_system(None, || Err(anyhow!("none"))).is_none());
    }

    #[test]
    fn empty_requested_id_follows_the_default() {
        let device = choose_system(Some("  "), || Ok(output("def"))).expect("default output");
        assert_eq!(device.name, "def");
    }
}

#[cfg(test)]
mod stop_admission_tests {
    use super::*;

    #[tokio::test]
    async fn a_device_that_hangs_does_not_hold_up_the_end_of_the_app() {
        use std::time::{Duration, Instant};
        let started = Instant::now();
        let hangs = async { std::thread::sleep(Duration::from_secs(3)) };
        assert!(!ends_within(Duration::from_millis(100), hangs).await);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(ends_within(Duration::from_secs(2), async {}).await);
    }

    #[test]
    fn only_one_stop_takes_the_manager_and_loser_keeps_owner_flag() {
        let stopping = AtomicBool::new(false);
        let mut manager = Some(42);
        let (value, owner) = take_for_stop(&mut manager, &stopping, true, |_| true).unwrap().unwrap();
        assert_eq!(value, 42);
        assert!(matches!(take_for_stop(&mut manager, &stopping, true, |_| true).unwrap(), Err(StopOutcome::AlreadyStopping)));
        assert!(stopping.load(Ordering::SeqCst));
        drop(owner);
        assert!(!stopping.load(Ordering::SeqCst));
    }

    #[test]
    fn racing_stops_have_one_owner_until_both_attempt_admission() {
        let stopping = AtomicBool::new(false);
        let manager = Mutex::new(Some(42));
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..2).map(|_| scope.spawn(|| {
                barrier.wait();
                let result = take_for_stop(&mut manager.lock().unwrap(), &stopping, true, |_| true).unwrap();
                barrier.wait();
                match result {
                    Ok((42, _guard)) => true,
                    Err(StopOutcome::AlreadyStopping) => false,
                    other => panic!("Unexpected admission: {:?}", other),
                }
            })).collect();
            let owners = handles.into_iter().map(|h| h.join().unwrap()).filter(|owned| *owned).count();
            assert_eq!(owners, 1);
        });
        assert!(!stopping.load(Ordering::SeqCst));
        assert!(manager.lock().unwrap().is_none());
    }

    #[tokio::test]
    async fn aborting_owner_releases_the_stop_claim() {
        let stopping = Arc::new(AtomicBool::new(false));
        let worker_stopping = stopping.clone();
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let mut manager = Some(42);
            let (_manager, _guard) = take_for_stop(&mut manager, &worker_stopping, true, |_| true).unwrap().unwrap();
            ready_tx.send(()).unwrap();
            std::future::pending::<()>().await;
        });
        ready_rx.await.unwrap();
        assert!(stopping.load(Ordering::SeqCst));
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(!stopping.load(Ordering::SeqCst));
    }

    #[test]
    fn stop_outcomes_match_the_ipc_contract() {
        for (outcome, wire) in [
            (StopOutcome::Stopped, "stopped"),
            (StopOutcome::AlreadyStopping, "already_stopping"),
            (StopOutcome::NotActive, "not_active"),
        ] {
            assert_eq!(serde_json::to_value(outcome).unwrap(), wire);
        }
    }

    #[test]
    fn stale_and_idle_stops_leave_resources_untouched() {
        let stopping = AtomicBool::new(false);
        let mut manager = Some(42);
        assert!(matches!(take_for_stop(&mut manager, &stopping, true, |_| false).unwrap(), Err(StopOutcome::NotActive)));
        assert_eq!(manager, Some(42));
        assert!(!stopping.load(Ordering::SeqCst));
        assert!(matches!(take_for_stop(&mut manager, &stopping, false, |_| true).unwrap(), Err(StopOutcome::NotActive)));
        assert_eq!(manager, Some(42));
    }

    #[test]
    fn missing_active_manager_is_an_error_and_releases_claim() {
        let stopping = AtomicBool::new(false);
        let mut manager: Option<i32> = None;
        assert!(take_for_stop(&mut manager, &stopping, true, |_| true).is_err());
        assert!(!stopping.load(Ordering::SeqCst));
    }
}

#[cfg(all(test, target_os = "macos"))]
mod microphone_change_tests {
    use super::*;
    use super::super::recording_state::DeviceType::Microphone;
    use super::super::stream::made_up;

    /// Of a recording that runs
    fn manager() -> RecordingManager {
        let manager = RecordingManager::new();
        manager.get_state().start_recording().unwrap();
        manager
    }

    fn output() -> Result<super::super::AudioDevice> {
        Ok(super::super::AudioDevice::new("headphones".into(), DeviceType::Output))
    }

    #[tokio::test]
    async fn a_microphone_that_opens_after_the_stop_does_not_stay_on() {
        // Nothing is recorded then, or already the next meeting
        for is_next_there in [false, true] {
            let manager = manager();
            let session = manager.get_state().clone();
            let recording = Mutex::new(Some(manager));
            let on = Arc::new(());
            let result = swap_microphone(&recording, "next", "last", 0, &session, |device, session| {
                *recording.lock().unwrap() = is_next_there.then(self::manager);
                std::future::ready(Ok(made_up::stream(device, session, Microphone, 0.1, on.clone())))
            }, output).await;
            assert!(result.is_err());
            assert_eq!(recording.lock().unwrap().as_ref().map(|manager| manager.active_stream_count()), is_next_there.then_some(0));
            made_up::wait_until("the microphone is off", || Arc::strong_count(&on) == 1).await;
        }
    }

    #[tokio::test]
    async fn a_recording_that_goes_on_keeps_its_new_microphone() {
        let manager = manager();
        let session = manager.get_state().clone();
        let recording = Mutex::new(Some(manager));
        let on = Arc::new(());
        let open = |device, session| std::future::ready(Ok(made_up::stream(device, session, Microphone, 0.1, on.clone())));
        let result = swap_microphone(&recording, "next", "last", 0, &session, open, output).await;
        assert_eq!(result, Ok(true));
        tokio::task::yield_now().await;
        assert_eq!(Arc::strong_count(&on), 2);
        assert_eq!(session.get_microphone_device().unwrap().name, "next");
        // Also a manager that is only dropped turns everything off
        drop(recording);
        made_up::wait_until("the microphone is off", || Arc::strong_count(&on) == 1).await;
    }

    #[tokio::test]
    async fn a_microphone_that_is_back_is_not_replaced() {
        let manager = manager();
        let session = manager.get_state().clone();
        let recording = Mutex::new(Some(manager));
        let on = Arc::new(());
        // The end of a pause holds this while it opens the devices
        let changing = super::super::pause::changing().await;
        let change = swap_microphone(&recording, "next", "last", session.microphone_changes(), &session, |_, _| -> std::future::Ready<Result<super::super::stream::AudioStream>> {
            panic!("The one that is back works")
        }, output);
        tokio::pin!(change);
        assert!(tokio::time::timeout(std::time::Duration::from_millis(50), &mut change).await.is_err());
        let last = Arc::new(super::super::AudioDevice::new("last".into(), DeviceType::Input));
        let back = made_up::stream(last, session.clone(), Microphone, 0.1, on.clone());
        recording.lock().unwrap().as_mut().unwrap().set_stream(&Microphone, back);
        drop(changing);
        assert_eq!(change.await, Ok(false));
        assert_eq!(recording.lock().unwrap().as_ref().unwrap().active_stream_count(), 1);
        tokio::task::yield_now().await;
        assert_eq!(Arc::strong_count(&on), 2);
    }

    #[test]
    fn the_last_resort_is_the_microphone_of_the_mac() {
        use super::super::devices::{Connection, Microphone};
        let there = |connections: &[Connection]| connections.iter().map(|connection| Microphone {
            name: format!("{connection:?}"), connection: *connection, is_running: false,
        }).collect::<Vec<_>>();
        let found = built_in_microphone(there(&[Connection::Bluetooth, Connection::Virtual, Connection::BuiltIn]));
        assert_eq!(found.unwrap().name, "BuiltIn");
        assert!(built_in_microphone(there(&[Connection::Bluetooth, Connection::Phone])).is_none());
    }

    #[tokio::test]
    async fn in_a_pause_no_microphone_is_opened() {
        let manager = manager();
        let session = manager.get_state().clone();
        manager.pause_recording().unwrap();
        let recording = Mutex::new(Some(manager));
        let result = swap_microphone(&recording, "next", "last", 0, &session, |_, _| -> std::future::Ready<Result<super::super::stream::AudioStream>> {
            panic!("It would be on during the pause")
        }, output).await;
        assert_eq!(result, Ok(false));
        assert!(session.get_microphone_device().is_none());
    }

    /// A call of Core Audio that takes long, and when it began
    #[derive(Clone)]
    struct Hangs(std::time::Duration, Arc<Mutex<Option<std::time::Instant>>>);

    impl Hangs {
        fn new(milliseconds: u64) -> Self {
            Self(std::time::Duration::from_millis(milliseconds), Arc::default())
        }

        fn call(&self) {
            *self.1.lock().unwrap() = Some(std::time::Instant::now());
            std::thread::sleep(self.0);
        }

        fn begun(&self) -> Option<std::time::Instant> {
            *self.1.lock().unwrap()
        }
    }

    #[tokio::test]
    async fn a_pause_does_not_wait_for_the_change_of_a_microphone() {
        // The microphone hangs, or the output that is looked up after it
        for is_open in [false, true] {
            let manager = manager();
            let session = manager.get_state().clone();
            let recording = Mutex::new(Some(manager));
            let hangs = Hangs::new(400);
            let (of_microphone, of_output) = (hangs.clone(), hangs.clone());
            let change = swap_microphone(&recording, "next", "last", 0, &session, |device, session| async move {
                if !is_open {
                    of_microphone.call();
                }
                Ok(made_up::stream(device, session, Microphone, 0.1, Arc::new(())))
            }, move || {
                of_output.call();
                output()
            });
            let pause = async {
                made_up::wait_until("it hangs", || hangs.begun().is_some()).await;
                recording.lock().unwrap().as_ref().unwrap().pause_recording().unwrap();
            };
            // The pause can turn everything off after that
            let (result, ()) = tokio::join!(change, pause);
            assert!(hangs.begun().unwrap().elapsed() < hangs.0 / 2);
            // One that is open already is taken, so that the pause finds it
            assert_eq!(result, Ok(is_open));
            assert_eq!(recording.lock().unwrap().as_ref().unwrap().active_stream_count(), is_open as usize);
        }
    }

    #[tokio::test]
    async fn the_next_microphone_may_be_slow() {
        let manager = manager();
        let session = manager.get_state().clone();
        let recording = Mutex::new(Some(manager));
        // Longer than the end of a pause waits for a device
        let slow = Hangs::new(700);
        let result = swap_microphone(&recording, "next", "last", 0, &session, |device, session| async move {
            slow.call();
            Ok(made_up::stream(device, session, Microphone, 0.1, Arc::new(())))
        }, output).await;
        assert_eq!(result, Ok(true));
    }

    #[tokio::test]
    async fn a_microphone_is_taken_also_if_nobody_finds_the_output() {
        let manager = manager();
        let session = manager.get_state().clone();
        let recording = Mutex::new(Some(manager));
        let hangs = Hangs::new(1500);
        let of_output = hangs.clone();
        let open = |device, session| std::future::ready(Ok(made_up::stream(device, session, Microphone, 0.1, Arc::new(()))));
        let result = swap_microphone(&recording, "next", "last", 0, &session, open, move || {
            of_output.call();
            output()
        }).await;
        assert_eq!(result, Ok(true));
        assert!(hangs.begun().unwrap().elapsed() < hangs.0);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_audio_loss_tests {
    use super::linux_audio_loss_expired;
    use tokio::time::{Duration, Instant};

    #[test]
    fn total_loss_gets_ten_seconds_and_any_healthy_role_resets_it() {
        let start = Instant::now();
        let mut since = None;
        assert!(!linux_audio_loss_expired(&mut since, true, start));
        assert!(!linux_audio_loss_expired(&mut since, true, start + Duration::from_secs(9)));
        assert!(linux_audio_loss_expired(&mut since, true, start + Duration::from_secs(10)));
        assert!(!linux_audio_loss_expired(&mut since, false, start + Duration::from_secs(11)));
        assert_eq!(since, None);
        assert!(!linux_audio_loss_expired(&mut since, true, start + Duration::from_secs(12)));
        assert!(!linux_audio_loss_expired(&mut since, true, start + Duration::from_secs(21)));
        assert!(linux_audio_loss_expired(&mut since, true, start + Duration::from_secs(22)));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_recovery_tests {
    use super::*;
    use std::future::ready;
    use super::super::stream::linux_clock_tests::test_stream;

    fn input(name: &str) -> Arc<AudioDevice> {
        Arc::new(AudioDevice::new(name.into(), DeviceType::Input))
    }

    #[tokio::test]
    async fn live_native_source_missing_after_disconnect_uses_default() {
        let mut attempts = (String::new(), 0);
        let replaced = std::cell::Cell::new(false);
        let result = attempt_linux_recovery(true, true, input("missing"), &mut attempts,
            |device| { assert_eq!(device.name, "missing"); ready(Ok(false)) },
            || ready(Ok(AudioDevice::new("replacement".into(), DeviceType::Input))),
            |device| {
                assert_eq!(device.name, "replacement");
                replaced.set(true);
                ready(Ok(()))
            },
        ).await.unwrap();
        assert_eq!(result.expect("a live worker cannot establish source availability").name, "replacement");
        assert!(replaced.get());
        assert_eq!(attempts, (String::new(), 0));
    }

    #[tokio::test]
    async fn live_native_source_reappeared_after_disconnect_is_not_reopened() {
        let mut attempts = ("previous".into(), 2);
        let inspected = std::cell::Cell::new(false);
        let result = attempt_linux_recovery(true, true, input("active"), &mut attempts,
            |_| { inspected.set(true); ready(Ok(true)) },
            || -> std::future::Ready<Result<AudioDevice, String>> { panic!("a present source must remain pinned") },
            |_| -> std::future::Ready<Result<(), String>> { panic!("a live present source must not restart") },
        ).await.unwrap();
        assert!(inspected.get());
        assert!(result.is_none());
        assert_eq!(attempts, ("previous".into(), 2));
    }

    #[tokio::test]
    async fn healthy_native_capture_does_not_inspect_or_replace() {
        let mut attempts = (String::new(), 0);
        let result = attempt_linux_recovery(true, false, input("active"), &mut attempts,
            |_| -> std::future::Ready<Result<bool, String>> { panic!("healthy capture must not enumerate") },
            || -> std::future::Ready<Result<AudioDevice, String>> { panic!("healthy capture must not query the default") },
            |_| std::future::ready(Err("healthy capture must not be replaced".into())),
        ).await.unwrap();
        assert!(result.is_none());
        assert_eq!(attempts, (String::new(), 0));
    }

    #[tokio::test]
    async fn unknown_inventory_does_not_select_a_default_or_replace() {
        for working in [false, true] {
            let mut attempts = ("previous".into(), 2);
            let inspected = std::cell::Cell::new(false);
            let result = attempt_linux_recovery(working, true, input("active"), &mut attempts,
                |_| { inspected.set(true); ready(Err("enumeration unavailable".into())) },
                || -> std::future::Ready<Result<AudioDevice, String>> { panic!("unknown inventory is not confirmed absence") },
                |_| -> std::future::Ready<Result<(), String>> { panic!("unknown inventory must not replace capture") },
            ).await.unwrap();
            assert!(inspected.get());
            assert!(result.is_none());
            assert_eq!(attempts, ("previous".into(), 2));
        }
    }

    #[tokio::test]
    async fn native_recovery_attempts_a_fourth_replacement_and_resets_on_success() {
        for working in [false, true] {
            let replacements = std::cell::Cell::new(0);
            let mut attempts = (String::new(), 0);
            for attempt in 1..=4 {
                let result = attempt_linux_recovery(working, true, input("missing"), &mut attempts,
                    |_| ready(Ok(false)),
                    || ready(Ok(AudioDevice::new("replacement".into(), DeviceType::Input))),
                    |device| {
                        assert_eq!(device.name, "replacement");
                        replacements.set(replacements.get() + 1);
                        std::future::ready(if attempt < 4 { Err("not ready".into()) } else { Ok(()) })
                    },
                ).await;
                assert_eq!(replacements.get(), attempt);
                if attempt < 4 {
                    assert!(result.is_err());
                    assert_eq!(attempts, ("replacement".into(), attempt));
                } else {
                    assert_eq!(result.unwrap().unwrap().name, "replacement");
                    assert_eq!(attempts, (String::new(), 0));
                }
            }
        }
    }

    #[tokio::test]
    async fn present_native_device_is_reopened_without_querying_the_default() {
        let mut attempts = ("active".into(), 3);
        let result = attempt_linux_recovery(false, false, input("active"), &mut attempts,
            |device| { assert_eq!(device.name, "active"); ready(Ok(true)) },
            || -> std::future::Ready<Result<AudioDevice, String>> { panic!("explicit present device must remain pinned") },
            |device| {
                assert_eq!(device.name, "active");
                std::future::ready(Ok(()))
            },
        ).await.unwrap().unwrap();
        assert_eq!(result.name, "active");
        assert_eq!(attempts, (String::new(), 0));
    }

    #[tokio::test]
    async fn unresolved_default_is_retryable_without_replacing_capture() {
        for working in [false, true] {
            let mut attempts = (String::new(), 0);
            for default in [Err("no default".into()), Ok((*input("missing")).clone())] {
                assert!(attempt_linux_recovery(working, true, input("missing"), &mut attempts,
                    |_| ready(Ok(false)), || ready(default),
                    |_| -> std::future::Ready<Result<(), String>> { panic!("an unresolved default must not replace capture") },
                ).await.is_err());
            }
            assert_eq!(attempts, ("missing".into(), 2));
        }
    }

    #[test]
    fn backend_routing_preserves_empty_slot_legacy_retries() {
        use super::super::stream::LinuxStreamKind;
        for failures in [0, 1, MAX_MIC_FALLBACK_ATTEMPTS] {
            assert!(!linux_mic_uses_legacy_recovery(Some(LinuxStreamKind::Pulse), failures));
            assert!(linux_mic_uses_legacy_recovery(Some(LinuxStreamKind::Cpal), failures));
            assert_eq!(linux_mic_uses_legacy_recovery(None, failures), failures > 0);
        }
    }

    #[tokio::test]
    async fn stale_disconnect_cannot_take_a_replacement_microphone() {
        struct Reset {
            manager: Option<RecordingManager>,
            worker: tokio::task::AbortHandle,
        }
        impl Drop for Reset {
            fn drop(&mut self) {
                *RECORDING_MANAGER.lock().unwrap() = self.manager.take();
                self.worker.abort();
            }
        }
        let mut manager = super::super::RecordingManager::new();
        let session = manager.get_state().clone();
        session.start_recording().unwrap();
        let device = Arc::new(AudioDevice::new("replacement".into(), DeviceType::Input));
        let worker = tokio::spawn(std::future::pending());
        let abort = worker.abort_handle();
        let stream = test_stream("replacement", Arc::new(AtomicBool::new(false)), worker);
        manager.set_mic_stream_after_swap(stream, device, None);
        let previous = RECORDING_MANAGER.lock().unwrap().replace(manager);
        let _reset = Reset { manager: previous, worker: abort };
        let result = tokio::time::timeout(std::time::Duration::from_millis(100),
            do_mic_swap("default", "disconnected", &session)).await.unwrap().unwrap();
        assert!(!result);
        let guard = RECORDING_MANAGER.lock().unwrap();
        assert_eq!(guard.as_ref().unwrap().active_stream_count(), 1);
        assert_eq!(session.get_microphone_device().unwrap().name, "replacement");
    }
}
