use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex as StdMutex;
// Removed unused import

// Performance optimization: Conditional logging macros for hot paths
#[cfg(debug_assertions)]
macro_rules! perf_debug {
    ($($arg:tt)*) => {
        log::debug!($($arg)*)
    };
}

#[cfg(not(debug_assertions))]
macro_rules! perf_debug {
    ($($arg:tt)*) => {};
}

#[cfg(debug_assertions)]
macro_rules! perf_trace {
    ($($arg:tt)*) => {
        log::trace!($($arg)*)
    };
}

#[cfg(not(debug_assertions))]
macro_rules! perf_trace {
    ($($arg:tt)*) => {};
}

// Make these macros available to other modules
pub(crate) use perf_debug;
pub(crate) use perf_trace;

// Re-export async logging macros for external use (removed due to macro conflicts)

// Declare audio module
pub mod agents;
pub mod calendar;
pub mod cli;
pub mod export;
pub mod help;
pub mod meeting_events;
pub mod meeting_notes;
pub mod meeting_program;
pub mod text_import;
pub mod api;
pub mod api_keys;
pub mod audio;
pub mod call_detection;
pub mod dictation;
pub mod recording_window;
pub mod claude;
pub mod config;
pub mod console_utils;
pub mod data_place;
pub mod database;
pub mod doodle;
mod effort;
pub mod notifications;
pub mod ollama;
pub mod onboarding;
pub mod openai;
pub mod quit;
pub mod anthropic;
pub mod groq;
pub mod meeting_cards;
#[cfg(target_os = "macos")]
mod links;
pub mod moved;
pub mod model_files;
pub mod openrouter;
pub mod people;
pub mod parakeet_engine;
pub mod tinyasr_engine;
pub mod cohere_engine;
pub mod diarization;
pub mod settings_files;
pub mod state;
pub mod summary;
pub mod tray;
#[cfg(target_os = "macos")]
pub mod updates;
pub mod utils;
pub mod voices;
pub mod whisper_engine;

use audio::{list_audio_devices, AudioDevice};
use log::{error as log_error, info as log_info};
use notifications::commands::NotificationManagerState;
use std::sync::Arc;
use tauri::{AppHandle, Listener, Manager, Runtime};
use tokio::sync::RwLock;

type SplitLogger = (log::LevelFilter, Box<dyn log::Log>);

enum StartupLogDestination {
    Persistent(PathBuf),
    Stream,
}

fn startup_log_directory(app_data_dir: &Path) -> PathBuf {
    #[cfg(debug_assertions)]
    {
        app_data_dir.join("logs-dev")
    }

    #[cfg(not(debug_assertions))]
    {
        app_data_dir.join("logs")
    }
}

fn acquire_startup_logger<T, E>(
    app_data_dir: Option<PathBuf>,
    mut acquire: impl FnMut(StartupLogDestination) -> Result<T, E>,
) -> Result<(T, bool), E> {
    if let Some(app_data_dir) = app_data_dir {
        if let Ok(logger) = acquire(StartupLogDestination::Persistent(
            startup_log_directory(&app_data_dir),
        )) {
            return Ok((logger, true));
        }
    }

    acquire(StartupLogDestination::Stream).map(|logger| (logger, false))
}

fn meetily_log_builder(
    targets: Vec<tauri_plugin_log::Target>,
    verbose: bool,
) -> tauri_plugin_log::Builder {
    let builder = tauri_plugin_log::Builder::new()
        .targets(targets)
        .rotation_strategy({
            #[cfg(debug_assertions)]
            {
                tauri_plugin_log::RotationStrategy::KeepSome(10)
            }
            #[cfg(not(debug_assertions))]
            {
                tauri_plugin_log::RotationStrategy::KeepSome(5)
            }
        })
        .max_file_size(10_000_000)
        .timezone_strategy(tauri_plugin_log::TimezoneStrategy::UseLocal)
        .format(|out, message, record| {
            let line = utils::bounded_log_line(format_args!(
                "[{}][{}][{}][{}:{}] {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
                record.level(),
                record.target(),
                record.file().unwrap_or("unknown"),
                record.line().unwrap_or(0),
                message
            ));
            out.finish(format_args!("{}", line))
        });

    if verbose {
        builder
            .level(log::LevelFilter::Info)
            .level_for("app_lib", log::LevelFilter::Debug)
    } else {
        builder
            .level(log::LevelFilter::Warn)
            .level_for("app_lib", log::LevelFilter::Info)
    }
}

fn split_startup_logger<R: Runtime>(
    app: &AppHandle<R>,
    app_data_dir: Option<PathBuf>,
    verbose: bool,
) -> Result<(SplitLogger, bool), tauri_plugin_log::Error> {
    acquire_startup_logger(app_data_dir, |destination| {
        let targets = match destination {
            StartupLogDestination::Persistent(path) => {
                #[cfg(debug_assertions)]
                {
                    vec![
                        tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
                        tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Folder {
                            path,
                            file_name: None,
                        }),
                    ]
                }
                #[cfg(not(debug_assertions))]
                {
                    vec![tauri_plugin_log::Target::new(
                        tauri_plugin_log::TargetKind::Folder {
                            path,
                            file_name: None,
                        },
                    )]
                }
            }
            StartupLogDestination::Stream => {
                #[cfg(debug_assertions)]
                {
                    vec![tauri_plugin_log::Target::new(
                        tauri_plugin_log::TargetKind::Stdout,
                    )]
                }
                #[cfg(not(debug_assertions))]
                {
                    vec![tauri_plugin_log::Target::new(
                        tauri_plugin_log::TargetKind::Stderr,
                    )]
                }
            }
        };
        let (_, level, logger) = meetily_log_builder(targets, verbose).split(app)?;
        Ok((level, logger))
    })
}
static RECORDING_FLAG: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "windows")]
static ONNX_RUNTIME_INIT_ERROR: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub(crate) fn ensure_onnx_runtime_available() -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    if let Some(error) = ONNX_RUNTIME_INIT_ERROR.get() {
        anyhow::bail!("{error}");
    }

    #[cfg(target_os = "macos")]
    effort::onnx::prepare()?;

    Ok(())
}

#[cfg(target_os = "windows")]
fn catch_onnx_runtime_init<F, E>(init: F) -> Result<(), String>
where
    F: FnOnce() -> Result<(), E>,
    E: std::fmt::Display,
{
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(init)) {
        Ok(result) => result.map_err(|error| error.to_string()),
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("unknown panic");
            Err(format!("ONNX Runtime initialization panicked: {message}"))
        }
    }
}

#[cfg(target_os = "windows")]
fn record_onnx_runtime_failure(error: String) {
    log::error!("{error}");
    let _ = ONNX_RUNTIME_INIT_ERROR.set(error);
}

#[cfg(all(test, target_os = "windows"))]
mod onnx_runtime_tests {
    use super::catch_onnx_runtime_init;

    #[test]
    fn catch_onnx_runtime_init_converts_errors_and_panics() {
        assert!(catch_onnx_runtime_init(|| Ok::<(), &str>(())).is_ok());
        assert_eq!(
            catch_onnx_runtime_init(|| Err::<(), _>("initializer error")),
            Err("initializer error".to_string())
        );

        let error = catch_onnx_runtime_init(|| -> Result<(), &str> {
            panic!("synthetic loader panic");
        })
        .unwrap_err();
        assert!(error.contains("synthetic loader panic"));
    }
}

// Global language preference storage (default to "auto-translate" for automatic translation to English)
static LANGUAGE_PREFERENCE: std::sync::LazyLock<StdMutex<String>> =
    std::sync::LazyLock::new(|| StdMutex::new("auto-translate".to_string()));

#[derive(Debug, Deserialize)]
struct RecordingArgs {
    save_path: String,
}

#[derive(Debug, Serialize, Clone)]
struct TranscriptionStatus {
    chunks_in_queue: usize,
    is_processing: bool,
    last_activity_ms: u64,
}

#[tauri::command]
async fn start_recording<R: Runtime>(
    app: AppHandle<R>,
    mic_device_name: Option<String>,
    system_device_name: Option<String>,
    meeting_name: Option<String>,
) -> Result<(), String> {
    log_info!(
        "Recording start requested; microphone_configured={}, system_audio_configured={}, meeting_name_configured={}",
        mic_device_name.is_some(),
        system_device_name.is_some(),
        meeting_name.is_some()
    );

    if is_recording().await {
        return Err("Recording already in progress".to_string());
    }

    // Call the actual audio recording system with meeting name
    match audio::recording_commands::start_recording_with_devices_and_meeting(
        app.clone(),
        mic_device_name,
        system_device_name,
        meeting_name.clone(),
    )
    .await
    {
        Ok(_) => {
            RECORDING_FLAG.store(true, Ordering::SeqCst);
            tray::update_tray_menu(&app);

            log_info!("Recording started successfully");

            // Show recording started notification through NotificationManager
            // This respects user's notification preferences
            let notification_manager_state = app.state::<NotificationManagerState<R>>();
            if let Err(e) = notifications::commands::show_recording_started_notification(
                &app,
                &notification_manager_state,
                meeting_name.clone(),
            )
            .await
            {
                log_error!(
                    "Failed to show recording started notification: {}",
                    e
                );
            } else {
                log_info!("Successfully showed recording started notification");
            }

            Ok(())
        }
        Err(e) => {
            log_error!("Failed to start audio recording: {}", e);
            Err(format!("Failed to start recording: {}", e))
        }
    }
}

#[tauri::command]
async fn stop_recording<R: Runtime>(app: AppHandle<R>, args: RecordingArgs) -> Result<audio::recording_commands::StopOutcome, String> {
    log_info!("Attempting to stop recording...");

    // Call the actual audio recording system to stop
    match audio::recording_commands::stop_recording(
        app.clone(),
        audio::recording_commands::RecordingArgs {
            save_path: args.save_path.clone(),
        },
    )
    .await
    {
        Ok(audio::recording_commands::StopOutcome::Stopped) => {
            RECORDING_FLAG.store(false, Ordering::SeqCst);
            tray::update_tray_menu(&app);

            // Create the save directory if it doesn't exist
            if let Some(parent) = std::path::Path::new(&args.save_path).parent() {
                if !parent.exists() {
                    log_info!("Creating directory: {:?}", parent);
                    if let Err(e) = std::fs::create_dir_all(parent) {
                        let err_msg = format!("Failed to create save directory: {}", e);
                        log_error!("{}", err_msg);
                        return Err(err_msg);
                    }
                }
            }

            // Show recording stopped notification through NotificationManager
            // This respects user's notification preferences
            let notification_manager_state = app.state::<NotificationManagerState<R>>();
            if let Err(e) = notifications::commands::show_recording_stopped_notification(
                &app,
                &notification_manager_state,
            )
            .await
            {
                log_error!(
                    "Failed to show recording stopped notification: {}",
                    e
                );
            } else {
                log_info!("Successfully showed recording stopped notification");
            }

            Ok(audio::recording_commands::StopOutcome::Stopped)
        }
        Ok(outcome) => Ok(outcome),
        Err(e) => {
            log_error!("Failed to stop audio recording: {}", e);
            // Still update the flag even if stopping failed
            RECORDING_FLAG.store(false, Ordering::SeqCst);
            tray::update_tray_menu(&app);
            Err(format!("Failed to stop recording: {}", e))
        }
    }
}

#[tauri::command]
async fn is_recording() -> bool {
    audio::recording_commands::is_recording().await
}

#[tauri::command]
fn get_transcription_status() -> TranscriptionStatus {
    TranscriptionStatus {
        chunks_in_queue: 0,
        is_processing: false,
        last_activity_ms: 0,
    }
}

// Audio level monitoring commands
#[tauri::command]
async fn start_audio_level_monitoring<R: Runtime>(
    app: AppHandle<R>,
    device_name: Option<String>,
) -> Result<(), String> {
    log_info!("Starting audio level monitoring; microphone_configured={}", device_name.is_some());

    let device = match device_name {
        Some(name) => audio::device_from_id(&name, audio::DeviceType::Input),
        // The one that a recording would take
        None => audio::recording_commands::automatic_microphone(&app, None),
    }
    .map_err(|e| e.to_string())?;
    audio::level_monitor::start_monitoring(app, device)
        .await
        .map_err(|e| format!("Failed to start audio level monitoring: {}", e))
}

#[tauri::command]
async fn stop_audio_level_monitoring() -> Result<(), String> {
    log_info!("Stopping audio level monitoring");

    audio::level_monitor::stop_monitoring();
    Ok(())
}

#[tauri::command]
async fn is_audio_level_monitoring() -> bool {
    audio::level_monitor::is_monitoring()
}

// Whisper commands are now handled by whisper_engine::commands module

#[tauri::command]
async fn get_audio_devices() -> Result<Vec<AudioDevice>, String> {
    list_audio_devices()
        .await
        .map_err(|e| format!("Failed to list audio devices: {}", e))
}

#[tauri::command]
async fn trigger_microphone_permission() -> Result<bool, String> {
    // macOS tells what the user has answered. That a stream opens says nothing there.
    #[cfg(target_os = "macos")]
    return Ok(audio::permissions::ask_for_microphone().await);
    #[cfg(not(target_os = "macos"))]
    audio::trigger_audio_permission()
        .map_err(|e| format!("Failed to trigger microphone permission: {}", e))
}

#[tauri::command]
async fn start_recording_with_devices<R: Runtime>(
    app: AppHandle<R>,
    mic_device_name: Option<String>,
    system_device_name: Option<String>,
) -> Result<(), String> {
    start_recording_with_devices_and_meeting(app, mic_device_name, system_device_name, None).await
}

#[tauri::command]
async fn start_recording_with_devices_and_meeting<R: Runtime>(
    app: AppHandle<R>,
    mic_device_name: Option<String>,
    system_device_name: Option<String>,
    meeting_name: Option<String>,
) -> Result<(), String> {
    log_info!(
        "Recording start requested; microphone_configured={}, system_audio_configured={}, meeting_name_configured={}",
        mic_device_name.is_some(),
        system_device_name.is_some(),
        meeting_name.is_some()
    );
    let meeting_name_for_notification = meeting_name.clone();
    recording_window::report_start();
    let recording_result = if mic_device_name.is_none() && system_device_name.is_none() {
        audio::recording_commands::start_recording_with_meeting_name(app.clone(), meeting_name)
            .await
    } else {
        audio::recording_commands::start_recording_with_devices_and_meeting(
            app.clone(),
            mic_device_name,
            system_device_name,
            meeting_name,
        )
        .await
    };

    match recording_result {
        Ok(_) => {
            log_info!("Recording started successfully via tauri command");

            // Show recording started notification through NotificationManager
            // This respects user's notification preferences
            let notification_manager_state = app.state::<NotificationManagerState<R>>();
            if let Err(e) = notifications::commands::show_recording_started_notification(
                &app,
                &notification_manager_state,
                meeting_name_for_notification.clone(),
            )
            .await
            {
                log_error!(
                    "Failed to show recording started notification: {}",
                    e
                );
            }

            Ok(())
        }
        Err(e) => {
            log_error!("Failed to start recording via tauri command: {}", e);
            call_detection::report_start_failure(&e);
            recording_window::report_start_failure(&e);
            Err(e)
        }
    }
}

#[tauri::command]
async fn set_language_preference(language: String) -> Result<(), String> {
    let mut lang_pref = LANGUAGE_PREFERENCE
        .lock()
        .map_err(|e| format!("Failed to set language preference: {}", e))?;
    log_info!("Setting language preference to: {}", language);
    *lang_pref = language;
    Ok(())
}

// Internal helper function to get language preference (for use within Rust code)
pub fn get_language_preference_internal() -> Option<String> {
    LANGUAGE_PREFERENCE.lock().ok().map(|lang| lang.clone())
}

/// Shows the main window when its page has the colors that the user has chosen, so that no other ones flash.
fn show_with_theme(app: &AppHandle) {
    let (ready, is_ready) = std::sync::mpsc::channel();
    app.once("theme-ready", move |_| {
        let _ = ready.send(());
    });
    let app = app.clone();
    std::thread::spawn(move || {
        // A page that does not load must be seen too
        let _ = is_ready.recv_timeout(std::time::Duration::from_secs(3));
        let handle = app.clone();
        if let Err(e) = app.run_on_main_thread(move || tray::focus_main_window(&handle)) {
            log::error!("Failed to open the main window: {}", e);
        }
    });
}

pub fn run() {
    let context: tauri::Context = tauri::generate_context!();
    // Before anything opens a file of the app
    if !data_place::start(&context.config().identifier) {
        return;
    }
    let mut builder = tauri::Builder::default();

    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            log_info!(
                "Second app instance requested; argument_count={}, cwd_present={}",
                args.len(),
                !cwd.is_empty()
            );

            tray::focus_main_window(app);
        }));
    }
    #[cfg(target_os = "macos")]
    {
        builder = builder.menu(tray::app_menu);
    }

    let autostart = tauri_plugin_autostart::Builder::new().args([call_detection::BACKGROUND_FLAG]);
    // The entry of the app before it was called Tandem. On macOS `moved` looks after it.
    #[cfg(not(target_os = "macos"))]
    let autostart = autostart.app_name("meetily");

    builder
        .register_asynchronous_uri_scheme_protocol(audio::player::SCHEME, audio::player::respond)
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_log::Builder::new().skip_logger().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(autostart.build())
        .manage(whisper_engine::parallel_commands::ParallelProcessorState::new())
        .manage(Arc::new(RwLock::new(
            None::<notifications::manager::NotificationManager<tauri::Wry>>,
        )) as NotificationManagerState<tauri::Wry>)
        .manage(audio::init_system_audio_state())
        .manage(summary::summary_engine::ModelManagerState(Arc::new(tokio::sync::Mutex::new(None))))
        .setup(|_app| {
            let verbose = cfg!(debug_assertions)
                || std::env::var("MEETILY_DEBUG_LOG")
                    .map(|value| value == "1" || value.eq_ignore_ascii_case("true"))
                    .unwrap_or(false);
            let app_data_dir = _app.path().app_data_dir().ok();
            match split_startup_logger(_app.handle(), app_data_dir, verbose) {
                Ok(((level, logger), persistent)) => {
                    if tauri_plugin_log::attach_logger(level, logger).is_err() || !persistent {
                        eprintln!("Tandem logging is unavailable or degraded.");
                    }
                }
                Err(_) => eprintln!("Tandem logging is unavailable or degraded."),
            }

            log::info!("Starting application...");
            settings_files::start(_app.handle());

            #[cfg(target_os = "windows")]
            match _app.path().resolve(
                "onnxruntime.dll",
                tauri::path::BaseDirectory::Resource,
            ) {
                Ok(runtime_path) => {
                    match catch_onnx_runtime_init(|| {
                        ort::init_from(runtime_path.to_string_lossy().into_owned())
                            .with_telemetry(false)
                            .commit()
                            .map(|_| ())
                    }) {
                        Ok(()) => log::info!(
                            "Initialized bundled ONNX Runtime from {}",
                            runtime_path.display()
                        ),
                        Err(error) => record_onnx_runtime_failure(format!(
                            "Failed to initialize bundled ONNX Runtime from {}: {}",
                            runtime_path.display(),
                            error
                        )),
                    }
                }
                Err(error) => record_onnx_runtime_failure(format!(
                    "Failed to resolve bundled ONNX Runtime resource: {}",
                    error
                )),
            };
            log::info!("Application setup complete");

            // Initialize system tray
            if let Err(e) = tray::create_tray(_app.handle()) {
                log::error!("Failed to create system tray: {}", e);
            }

            // The window is created hidden. At login it stays so until the user opens it.
            // A restart to move the data has the same arguments, and its result must be seen.
            #[cfg(target_os = "macos")]
            let has_news = _app.path().app_data_dir().is_ok_and(|dir| data_place::has_news(&dir));
            #[cfg(not(target_os = "macos"))]
            let has_news = false;
            if has_news || !std::env::args().any(|arg| arg == call_detection::BACKGROUND_FLAG) {
                show_with_theme(_app.handle());
            }
            #[cfg(target_os = "macos")]
            moved::start(_app.handle());
            call_detection::start(_app.handle());
            calendar::start(_app.handle());

            // Initialize notification system with proper defaults
            log::info!("Initializing notification system...");
            let app_for_notif = _app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let notif_state = app_for_notif.state::<NotificationManagerState<tauri::Wry>>();
                match notifications::commands::initialize_notification_manager(app_for_notif.clone()).await {
                    Ok(manager) => {
                        // Set default consent and permissions on first launch
                        if let Err(e) = manager.set_consent(true).await {
                            log::error!("Failed to set initial consent: {}", e);
                        }
                        if let Err(e) = manager.request_permission().await {
                            log::error!("Failed to request initial permission: {}", e);
                        }

                        // Store the initialized manager
                        let mut state_lock = notif_state.write().await;
                        *state_lock = Some(manager);
                        log::info!("Notification system initialized with default permissions");
                    }
                    Err(e) => {
                        log::error!("Failed to initialize notification manager: {}", e);
                    }
                }
            });

            // Set models directory to use app_data_dir (unified storage location)
            whisper_engine::commands::set_models_directory(&_app.handle());

            // Initialize Whisper engine on startup
            tauri::async_runtime::spawn(async {
                if let Err(e) = whisper_engine::commands::whisper_init().await {
                    log::error!("Failed to initialize Whisper engine on startup: {}", e);
                }
            });

            // Set Parakeet models directory
            parakeet_engine::commands::set_models_directory(&_app.handle());

            // Initialize Parakeet engine on startup
            tauri::async_runtime::spawn(async {
                if let Err(e) = parakeet_engine::commands::parakeet_init().await {
                    log::error!("Failed to initialize Parakeet engine on startup: {}", e);
                }
            });

            // Set up TinyASR (no model is loaded until it is needed)
            if let Err(e) = tinyasr_engine::commands::init_engine(&_app.handle()) {
                log::error!("Failed to initialize TinyASR engine on startup: {}", e);
            }

            // Set up Cohere Transcribe in the same way
            if let Err(e) = cohere_engine::commands::init_engine(&_app.handle()) {
                log::error!("Failed to initialize Cohere engine on startup: {}", e);
            }

            if let Err(e) = diarization::models::set_directory(&_app.handle()) {
                log::error!("Failed to set the speaker models directory on startup: {}", e);
            }

            // Initialize ModelManager for summary engine (async, non-blocking)
            let app_handle_for_model_manager = _app.handle().clone();
            tauri::async_runtime::spawn(async move {
                match summary::summary_engine::commands::init_model_manager_at_startup(&app_handle_for_model_manager).await {
                    Ok(_) => log::info!("ModelManager initialized successfully at startup"),
                    Err(e) => {
                        log::warn!("Failed to initialize ModelManager at startup: {}", e);
                        log::warn!("ModelManager will be lazy-initialized on first use");
                    }
                }
            });

            // Trigger system audio permission request on startup (similar to microphone permission)
            // #[cfg(target_os = "macos")]
            // {
            //     tauri::async_runtime::spawn(async {
            //         if let Err(e) = audio::permissions::trigger_system_audio_permission() {
            //             log::warn!("Failed to trigger system audio permission: {}", e);
            //         }
            //     });
            // }

            // Initialize database (handles first launch detection and conditional setup)
            if !database::not_open::open(_app.handle()) {
                return Ok(());
            }

            // Initialize bundled templates directory for dynamic template discovery
            log::info!("Initializing bundled templates directory...");
            if let Ok(resource_path) = _app.handle().path().resource_dir() {
                let templates_dir = resource_path.join("templates");
                log::info!("Setting bundled templates directory to: {:?}", templates_dir);
                summary::templates::set_bundled_templates_dir(templates_dir);
            } else {
                log::warn!("Failed to resolve resource directory for templates");
            }

            // After the templates: the window offers them
            recording_window::start(_app.handle());
            recording_window::levels::start(_app.handle());
            dictation::start(_app.handle());
            agents::start(_app.handle());
            quit::start(_app.handle());
            #[cfg(target_os = "macos")]
            updates::start(_app.handle());
            #[cfg(target_os = "macos")]
            links::ready(_app.handle());

            Ok(())
        })
        .on_page_load(|webview, page| {
            // The page before cannot say any more that it does not watch, or does not show a recording
            if webview.label() == "main" && page.event() == tauri::webview::PageLoadEvent::Started {
                recording_window::levels::watch(webview.app_handle(), false);
                recording_window::set_in_front(false);
                #[cfg(target_os = "macos")]
                updates::page_begins();
            }
        })
        .on_window_event(|window, event| {
            // Its page cannot say that either
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                recording_window::set_in_front(false);
            }
            #[cfg(target_os = "macos")]
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Focused(true)) {
                updates::noticed();
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    // Hide the whole app like Command-H. Utilities that quit apps without
                    // windows would end the app, even during a recording, if only the window
                    // was hidden.
                    #[cfg(target_os = "macos")]
                    let hidden = window.app_handle().hide();
                    #[cfg(not(target_os = "macos"))]
                    let hidden = window.hide();
                    if let Err(e) = hidden {
                        log::error!("Failed to hide main window on close request: {}", e);
                    } else {
                        log::info!("Main window hidden to tray on close request");
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            start_recording,
            stop_recording,
            is_recording,
            get_transcription_status,
            doodle::doodle_sync,
            tray::stop_recording_from_any_page,
            whisper_engine::commands::whisper_init,
            whisper_engine::commands::whisper_get_available_models,
            whisper_engine::commands::whisper_load_model,
            whisper_engine::commands::whisper_get_current_model,
            whisper_engine::commands::whisper_is_model_loaded,
            whisper_engine::commands::whisper_has_available_models,
            whisper_engine::commands::whisper_validate_model_ready,
            whisper_engine::commands::whisper_transcribe_audio,
            whisper_engine::commands::whisper_get_models_directory,
            whisper_engine::commands::whisper_download_model,
            whisper_engine::commands::whisper_cancel_download,
            whisper_engine::commands::whisper_delete_corrupted_model,
            // Parakeet engine commands
            parakeet_engine::commands::parakeet_init,
            parakeet_engine::commands::parakeet_get_available_models,
            parakeet_engine::commands::parakeet_load_model,
            parakeet_engine::commands::parakeet_get_current_model,
            parakeet_engine::commands::parakeet_is_model_loaded,
            parakeet_engine::commands::parakeet_has_available_models,
            parakeet_engine::commands::parakeet_validate_model_ready,
            parakeet_engine::commands::parakeet_transcribe_audio,
            parakeet_engine::commands::parakeet_get_models_directory,
            parakeet_engine::commands::parakeet_download_model,
            parakeet_engine::commands::parakeet_retry_download,
            parakeet_engine::commands::parakeet_cancel_download,
            parakeet_engine::commands::parakeet_delete_corrupted_model,
            parakeet_engine::commands::open_parakeet_models_folder,
            // TinyASR engine commands
            tinyasr_engine::commands::tinyasr_init,
            tinyasr_engine::commands::tinyasr_get_available_models,
            tinyasr_engine::commands::tinyasr_has_available_models,
            tinyasr_engine::commands::tinyasr_download_model,
            tinyasr_engine::commands::tinyasr_cancel_download,
            tinyasr_engine::commands::tinyasr_delete_model,
            // Cohere Transcribe engine commands
            cohere_engine::commands::cohere_init,
            cohere_engine::commands::cohere_get_available_models,
            cohere_engine::commands::cohere_has_available_models,
            cohere_engine::commands::cohere_download_model,
            cohere_engine::commands::cohere_cancel_download,
            cohere_engine::commands::cohere_delete_model,
            // Speakers of saved meetings
            diarization::commands::get_meeting_speakers,
            diarization::commands::name_meeting_speaker,
            diarization::commands::merge_meeting_speakers,
            diarization::commands::has_speaker_models,
            diarization::commands::download_speaker_models,
            people::get_people,
            people::get_person_meetings,
            people::rename_person,
            people::merge_people,
            people::delete_person,
            voices::commands::remember_voice,
            voices::commands::get_voices,
            voices::commands::get_voice_answers,
            voices::commands::answer_voice,
            voices::commands::get_person_voices,
            voices::commands::get_meetings_for_voice,
            voices::commands::delete_voice,
            voices::commands::delete_all_voices,
            voices::commands::get_voice_sound,
            claude::commands::get_claude_access,
            summary::claude_code::get_claude_code_status,
            meeting_cards::get_meeting_cards,
            claude::commands::set_claude_access,
            claude::discuss::discuss_in_claude,
            settings_files::take_damaged_settings,
            claude::commands::connect_claude_desktop,
            call_detection::commands::get_call_settings,
            call_detection::commands::set_call_offers,
            call_detection::commands::unmute_call_app,
            call_detection::commands::set_open_at_login,
            recording_window::commands::get_recording_window_settings,
            recording_window::commands::set_recording_window_settings,
            recording_window::commands::set_recording_window_phase,
            recording_window::commands::pause_recording_shortcut,
            recording_window::commands::watch_recording_levels,
            recording_window::commands::set_recording_in_front,
            recording_window::commands::is_recording_microphone_silent,
            dictation::commands::get_dictation_overview,
            dictation::live::get_live_dictation,
            dictation::commands::set_dictation_settings,
            dictation::commands::set_dictation_modes,
            dictation::commands::set_dictation_vocabulary,
            dictation::commands::undo_claude_change,
            dictation::commands::keep_claude_changes,
            dictation::commands::pause_dictation_shortcuts,
            dictation::commands::refused_shortcuts,
            dictation::commands::toggle_dictation,
            dictation::commands::ask_for_dictation_permission,
            dictation::commands::list_dictations,
            dictation::commands::get_dictation_stats,
            calendar::commands::get_calendar_settings,
            calendar::commands::set_calendar_settings,
            calendar::commands::calendar_event_for_recording,
            cli::get_command_line_tool,
            cli::set_command_line_tool,
            dictation::commands::get_dictation_report,
            dictation::commands::delete_dictations,
            dictation::commands::get_voice_models,
            dictation::commands::set_voice_model_key,
            dictation::commands::list_microphones,
            dictation::commands::delete_dictation,
            dictation::commands::get_dictation_audio,
            dictation::commands::get_dictation_peaks,
            dictation::commands::get_dictation_pictures,
            dictation::commands::show_dictation_picture,
            dictation::commands::ask_for_drawing_permission,
            dictation::commands::process_dictation_again,
            links::get_link_question,
            links::answer_link_question,
            dictation::commands::rename_dictation_speaker,
            dictation::commands::merge_dictation_speakers,
            dictation::commands::list_programs,
            dictation::commands::get_program_icon,
            dictation::commands::play_dictation_sound,
            dictation::import::read_old_dictations,
            dictation::import::import_dictations,
            dictation::import::forget_old_dictations,
            dictation::mode_file::save_dictation_mode,
            dictation::mode_file::open_dictation_mode,
            dictation::script::get_dictation_script,
            dictation::script::choose_dictation_script,
            dictation::script::forget_dictation_script,
            agents::commands::get_agent_status,
            agents::commands::set_agent_connected,
            agents::commands::get_silent_projects,
            agents::commands::end_silence_of_project,
            // Parallel processing commands
            whisper_engine::parallel_commands::initialize_parallel_processor,
            whisper_engine::parallel_commands::start_parallel_processing,
            whisper_engine::parallel_commands::pause_parallel_processing,
            whisper_engine::parallel_commands::resume_parallel_processing,
            whisper_engine::parallel_commands::stop_parallel_processing,
            whisper_engine::parallel_commands::get_parallel_processing_status,
            whisper_engine::parallel_commands::get_system_resources,
            whisper_engine::parallel_commands::check_resource_constraints,
            whisper_engine::parallel_commands::calculate_optimal_workers,
            whisper_engine::parallel_commands::prepare_audio_chunks,
            whisper_engine::parallel_commands::test_parallel_processing_setup,
            get_audio_devices,
            trigger_microphone_permission,
            start_recording_with_devices,
            start_recording_with_devices_and_meeting,
            start_audio_level_monitoring,
            stop_audio_level_monitoring,
            is_audio_level_monitoring,
            // Recording pause/resume commands
            audio::recording_commands::pause_recording,
            audio::recording_commands::resume_recording,
            audio::recording_commands::cancel_recording,
            audio::recording_commands::get_preferred_microphone,
            audio::recording_commands::is_recording_paused,
            audio::recording_commands::get_recording_state,
            audio::recording_commands::get_meeting_folder_path,
            // Reload sync commands (retrieve transcript history and meeting name)
            audio::recording_commands::get_transcript_history,
            audio::recording_commands::get_recording_meeting_name,
            // Playback device detection (Bluetooth warning)
            audio::recording_commands::get_active_audio_output,
            // Audio recovery commands (for transcript recovery feature)
            audio::incremental_saver::recover_audio_from_checkpoints,
            audio::incremental_saver::cleanup_checkpoints,
            audio::incremental_saver::has_audio_checkpoints,
            console_utils::show_console,
            console_utils::hide_console,
            console_utils::toggle_console,
            ollama::get_ollama_models,
            ollama::pull_ollama_model,
            ollama::delete_ollama_model,
            ollama::get_ollama_model_context,
            openai::openai::get_openai_models,
            anthropic::anthropic::get_anthropic_models,
            groq::groq::get_groq_models,
            summary::hosted_models::get_gemini_models,
            summary::hosted_models::get_grok_models,
            api::api_get_meetings,
            api::api_search_transcripts,
            api::api_get_profile,
            api::api_save_profile,
            api::api_update_profile,
            api::api_get_model_config,
            api::api_save_model_config,
            api::api_get_api_key,
            api_keys::commands::check_api_keys,
            // api::api_get_auto_generate_setting,
            // api::api_save_auto_generate_setting,
            api::api_get_transcript_config,
            api::api_save_transcript_config,
            api::api_get_transcript_api_key,
            api::api_delete_meeting,
            audio::join::join_meetings,
            audio::player::find_meeting_sound,
            audio::player::get_meeting_peaks,
            export::save_meeting_file,
            export::share_meeting,
            export::open_meeting_in,
            export::drag_meeting,
            api::api_get_meeting,
            api::api_get_meeting_metadata,
            api::api_get_meeting_transcripts,
            api::api_save_meeting_title,
            api::api_save_transcript,
            api::meetings_of_recordings,
            api::open_meeting_folder,
            api::test_backend_connection,
            api::debug_backend_connection,
            api::open_external_url,
            help::get_help,
            // Custom OpenAI commands
            api::api_save_custom_openai_config,
            api::api_get_custom_openai_config,
            api::api_test_custom_openai_connection,
            // Summary commands
            summary::commands::api_process_transcript,
            summary::commands::api_get_summary,
            summary::commands::api_save_meeting_summary,
            summary::commands::api_get_meeting_summary_language,
            summary::commands::api_save_meeting_summary_language,
            summary::commands::api_get_meeting_detected_summary_language,
            summary::commands::api_save_meeting_detected_summary_language,
            summary::commands::api_detect_transcript_summary_language,
            summary::commands::api_cancel_summary,
            summary::commands::get_summary_versions,
            summary::commands::restore_summary_version,
            text_import::import_text_meeting,
            meeting_notes::get_meeting_notes,
            meeting_notes::save_meeting_notes,
            meeting_events::keep_calendar_event,
            meeting_events::get_meeting_attendees,
            // Template commands
            summary::template_commands::api_list_templates,
            summary::template_commands::api_get_template_details,
            summary::template_commands::api_validate_template,
            summary::template_commands::get_summary_template,
            summary::template_commands::save_summary_template,
            summary::template_commands::delete_summary_template,
            // Built-in AI commands
            summary::summary_engine::commands::builtin_ai_list_models,
            summary::summary_engine::commands::builtin_ai_get_model_info,
            summary::summary_engine::commands::builtin_ai_download_model,
            summary::summary_engine::commands::builtin_ai_cancel_download,
            summary::summary_engine::commands::builtin_ai_delete_model,
            summary::summary_engine::commands::builtin_ai_is_model_ready,
            summary::summary_engine::commands::builtin_ai_get_available_summary_model,
            summary::summary_engine::commands::builtin_ai_get_recommended_model,
            openrouter::get_openrouter_models,
            audio::recording_preferences::get_recording_preferences,
            audio::recording_preferences::set_recording_preferences,
            audio::recording_preferences::get_default_recordings_folder_path,
            audio::recording_preferences::open_recordings_folder,
            audio::recording_preferences::select_recording_folder,
            audio::recording_preferences::get_available_audio_backends,
            audio::recording_preferences::get_current_audio_backend,
            audio::recording_preferences::set_audio_backend,
            audio::recording_preferences::get_audio_backend_info,
            // Language preference commands
            set_language_preference,
            // Notification system commands
            notifications::commands::get_notification_settings,
            notifications::commands::set_notification_settings,
            notifications::commands::request_notification_permission,
            notifications::commands::show_notification,
            notifications::commands::show_test_notification,
            notifications::commands::is_dnd_active,
            notifications::commands::get_system_dnd_status,
            notifications::commands::set_manual_dnd,
            notifications::commands::set_notification_consent,
            notifications::commands::clear_notifications,
            notifications::commands::is_notification_system_ready,
            notifications::commands::initialize_notification_manager_manual,
            notifications::commands::test_notification_with_auto_consent,
            notifications::commands::get_notification_stats,
            // System audio capture commands
            audio::system_audio_commands::start_system_audio_capture_command,
            audio::system_audio_commands::list_system_audio_devices_command,
            audio::system_audio_commands::check_system_audio_permissions_command,
            audio::system_audio_commands::start_system_audio_monitoring,
            audio::system_audio_commands::stop_system_audio_monitoring,
            audio::system_audio_commands::get_system_audio_monitoring_status,
            // Screen Recording permission commands
            audio::permissions::check_screen_recording_permission_command,
            audio::permissions::request_screen_recording_permission_command,
            audio::permissions::trigger_system_audio_permission_command,
            // Database import commands
            database::commands::check_first_launch,
            database::commands::select_legacy_database_path,
            database::commands::detect_legacy_database,
            database::commands::check_default_legacy_database,
            database::commands::check_homebrew_database,
            database::commands::import_and_initialize_database,
            database::commands::initialize_fresh_database,
            // Database and Models path commands
            database::commands::get_database_directory,
            database::commands::open_database_folder,
            #[cfg(target_os = "macos")]
            data_place::commands::get_data_place,
            #[cfg(target_os = "macos")]
            data_place::commands::choose_data_folder,
            #[cfg(target_os = "macos")]
            data_place::commands::propose_usual_data_folder,
            #[cfg(target_os = "macos")]
            data_place::commands::change_data_folder,
            #[cfg(target_os = "macos")]
            data_place::commands::get_data_place_news,
            #[cfg(target_os = "macos")]
            data_place::commands::data_place_news_read,
            #[cfg(target_os = "macos")]
            data_place::commands::show_former_data,
            whisper_engine::commands::open_models_folder,
            // New versions. The page has no permission for the updater itself
            #[cfg(target_os = "macos")]
            updates::get_updates,
            #[cfg(target_os = "macos")]
            updates::set_daily_look,
            #[cfg(target_os = "macos")]
            updates::look_for_update,
            #[cfg(target_os = "macos")]
            updates::put_update_away,
            #[cfg(target_os = "macos")]
            updates::update_news_read,
            #[cfg(target_os = "macos")]
            updates::set_unfinished,
            #[cfg(target_os = "macos")]
            updates::get_update_readiness,
            #[cfg(target_os = "macos")]
            updates::install_update,
            #[cfg(target_os = "macos")]
            updates::cancel_update,
            // Onboarding commands
            onboarding::get_onboarding_status,
            onboarding::save_onboarding_status_cmd,
            onboarding::reset_onboarding_status_cmd,
            onboarding::complete_onboarding,
            // System settings commands
            #[cfg(target_os = "macos")]
            utils::open_system_settings,
            // Retranscription commands
            audio::retranscription::start_retranscription_command,
            audio::retranscription::has_separate_tracks,
            audio::retranscription::cancel_retranscription_command,
            audio::retranscription::is_retranscription_in_progress_command,
            // Import audio commands
            audio::import::select_and_validate_audio_command,
            audio::import::validate_audio_file_command,
            audio::import::start_import_audio_command,
            audio::import::cancel_import_command,
            audio::import::is_import_in_progress_command,
        ])
        .build(context)
        .expect("error while building tauri application")
        .run(|_app_handle, event| {
            match event {
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Reopen { .. } => {
                    tray::focus_main_window(_app_handle);
                }
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Opened { urls } => links::open(_app_handle, &urls),
                // A restart cannot be prevented
                tauri::RunEvent::ExitRequested { code, api, .. } if code != Some(tauri::RESTART_EXIT_CODE) => {
                    if !quit::may_quit(_app_handle) {
                        api.prevent_exit();
                    }
                }
                tauri::RunEvent::Exit => {
                    log::info!("Application exiting, cleaning up resources...");
                    dictation::restore_sound();
                    tauri::async_runtime::block_on(async {
                        audio::recording_commands::keep_for_recovery().await;
                        audio::import::end_before_quitting().await;

                        // Clean up database connection and checkpoint WAL
                        if let Some(app_state) = _app_handle.try_state::<state::AppState>() {
                            log::info!("Starting database cleanup...");
                            if let Err(e) = app_state.db_manager.cleanup().await {
                                log::error!("Failed to cleanup database: {}", e);
                            } else {
                                log::info!("Database cleanup completed successfully");
                            }
                        } else {
                            log::warn!("AppState not available for database cleanup (likely first launch)");
                        }

                        // Clean up sidecar
                        log::info!("Cleaning up sidecar...");
                        if let Err(e) = summary::summary_engine::force_shutdown_sidecar().await {
                            log::error!("Failed to force shutdown sidecar: {}", e);
                        }
                    });
                    log::info!("Application cleanup complete");
                    #[cfg(target_os = "macos")]
                    updates::open_again();
                }
                _ => {}
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{acquire_startup_logger, startup_log_directory, StartupLogDestination};
    use std::cell::RefCell;

    #[test]
    fn logging_startup_falls_back_when_log_path_is_a_file() {
        let temp_dir = tempfile::tempdir().unwrap();
        let app_data_dir = temp_dir.path().join("app-data");
        std::fs::write(&app_data_dir, "").unwrap();
        let attempts = RefCell::new(Vec::new());

        let logger = acquire_startup_logger(Some(app_data_dir), |destination| match destination {
            StartupLogDestination::Persistent(path) => {
                attempts.borrow_mut().push("persistent");
                std::fs::create_dir_all(path).map(|_| "persistent")
            }
            StartupLogDestination::Stream => {
                attempts.borrow_mut().push("stream");
                Ok("stream")
            }
        })
        .unwrap();

        assert_eq!(logger, ("stream", false));
        assert_eq!(*attempts.borrow(), ["persistent", "stream"]);
    }

    #[test]
    fn logging_startup_uses_persistent_sink_when_writable() {
        let temp_dir = tempfile::tempdir().unwrap();
        let app_data_dir = temp_dir.path().join("app-data");
        let expected_log_dir = startup_log_directory(&app_data_dir);

        let logger = acquire_startup_logger(Some(app_data_dir), |destination| match destination {
            StartupLogDestination::Persistent(path) => {
                std::fs::create_dir_all(&path)?;
                Ok::<_, std::io::Error>(path)
            }
            StartupLogDestination::Stream => unreachable!("stream fallback was not needed"),
        })
        .unwrap();

        assert!(logger.1);
        assert_eq!(logger.0, expected_log_dir);
        assert!(logger.0.is_dir());
    }

    #[test]
    fn logging_startup_handles_missing_data_dir() {
        let logger = acquire_startup_logger(None, |destination| match destination {
            StartupLogDestination::Persistent(_) => unreachable!("no persistent path was provided"),
            StartupLogDestination::Stream => Ok::<_, std::io::Error>("stream"),
        })
        .unwrap();

        assert_eq!(logger, ("stream", false));
    }
}
