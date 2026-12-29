use crate::audio::recording_commands::StopOutcome;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{
    Emitter,
    menu::{CheckMenuItemBuilder, MenuBuilder, MenuItem, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Runtime,
};
#[cfg(target_os = "macos")]
use tauri::menu::{Menu, HELP_SUBMENU_ID};

/// Before the ID of a microphone in the ID of its menu item. Nothing after it is the default of the system.
const MICROPHONE: &str = "microphone:";

/// The microphones for the menu, which is built where nothing may wait
#[derive(Clone, PartialEq)]
struct Microphones {
    names: Vec<String>,
    chosen: Option<String>,
    /// Taken if none is chosen, instead of the one of the system
    preferred: Option<String>,
    starred: Vec<String>,
}

#[derive(Debug, PartialEq)]
struct MicrophoneItem {
    id: String,
    label: String,
    is_chosen: bool,
}

impl Microphones {
    fn new(there: Vec<String>, starred: Vec<String>, hidden: &[String], chosen: Option<String>, preferred: Option<String>) -> Self {
        let is_offered = |name: &String| !hidden.contains(name) || chosen.as_ref() == Some(name);
        Self { names: there.into_iter().filter(is_offered).collect(), chosen, preferred, starred }
    }

    fn items(&self) -> Vec<MicrophoneItem> {
        // What is used if none is chosen
        let automatic = self.preferred.as_ref().map_or_else(|| "System Default".to_string(), |name| format!("Automatic ({name})"));
        let mut items = vec![MicrophoneItem { id: MICROPHONE.into(), label: automatic, is_chosen: self.chosen.is_none() }];
        let gone = self.chosen.iter().filter(|chosen| !self.names.contains(chosen));
        let label = |name: &String| if self.starred.contains(name) { format!("{name} ★") } else { name.clone() };
        let names = self.names.iter().map(|name| (name, label(name)));
        for (name, label) in names.chain(gone.map(|name| (name, format!("{name} (not connected)")))) {
            items.push(MicrophoneItem { id: format!("{MICROPHONE}{name}"), label, is_chosen: self.chosen.as_ref() == Some(name) });
        }
        items
    }
}

static MICROPHONES: Mutex<Option<Microphones>> = Mutex::new(None);

/// A click on the icon dictates, and the other mouse button opens the menu
static CLICK_DICTATES: AtomicBool = AtomicBool::new(false);
/// Without a place in the Dock the app lives in the menu bar
static IS_IN_DOCK: AtomicBool = AtomicBool::new(true);

pub fn let_click_dictate<R: Runtime>(app: &AppHandle<R>, is_on: bool) {
    if CLICK_DICTATES.swap(is_on, Ordering::Relaxed) == is_on {
        return;
    }
    if let Some(tray) = app.tray_by_id("main-tray") {
        if let Err(e) = tray.set_show_menu_on_left_click(!is_on) {
            log::error!("Tray: The click was not changed: {}", e);
        }
    }
}

pub fn show_in_dock<R: Runtime>(app: &AppHandle<R>, is_shown: bool) {
    if IS_IN_DOCK.swap(is_shown, Ordering::Relaxed) == is_shown {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        if let Err(e) = app.set_dock_visibility(is_shown) {
            log::error!("The Dock was not changed: {}", e);
        }
        // Tao forbids its windows to be hidden then, and Command-H and the red button would do nothing
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let window = app.get_webview_window("main");
            let _ = app.run_on_main_thread(move || {
                if let Some(Ok(window)) = window.map(|window| window.ns_window()) {
                    unsafe { objc2::msg_send![window as *mut objc2::runtime::AnyObject, setCanHide: true] }
                }
            });
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// What a dot at the icon tells
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Waiting,
    Recording,
    Processing,
    Done,
}

const JOIN: &str = "join_meeting";
/// Before the ID of a mode in the ID of its menu item
const DICTATION_MODE: &str = "dictation-mode:";

#[derive(Debug, Clone)]
pub enum RecordingState {
    Stopped,
    Starting,
    Recording,
    Pausing,
    Paused,
    Resuming,
    Stopping,
}

pub fn create_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    // Start with default menu, will update with actual state after initialization
    // Pass can_record=true initially, will be updated by update_tray_menu immediately
    let menu = build_menu(app, RecordingState::Stopped, true)?;

    TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("Meetily")
        .icon(app.default_window_icon().unwrap().clone())
        .on_menu_event(|app, event| handle_menu_event(app, event.id.as_ref()))
        .on_tray_icon_event(|tray, event| {
            let is_click = matches!(event, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. });
            if is_click && CLICK_DICTATES.load(Ordering::Relaxed) {
                crate::dictation::send(crate::dictation::Message::Toggle);
            }
            // Headphones may have come since the menu was built. The pointer arrives before the click.
            if matches!(event, TrayIconEvent::Enter { .. }) {
                let app = tray.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    if read_microphones(&app).await {
                        update_tray_menu_async(&app).await;
                    }
                });
            }
        })
        .build(app)?;

    // Update tray menu with actual recording state after creation
    update_tray_menu(app);

    Ok(())
}

fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, item_id: &str) {
    match item_id {
        "toggle_recording" => toggle_recording_handler(app),
        "pause_recording" => pause_recording_handler(app),
        "resume_recording" => resume_recording_handler(app),
        "stop_recording" => stop_recording_handler(app),
        "open_window" => focus_main_window(app),
        "settings" => {
            focus_main_window(app);
            // Not a page load: that would lose the frontend state, such as waiting speaker jobs.
            if let Err(e) = app.emit("open-settings", ()) {
                log::error!("Tray: Failed to open the settings: {}", e);
            }
        }
        "help" => {
            focus_main_window(app);
            if let Err(e) = app.emit("open-help", ()) {
                log::error!("Tray: Failed to open the help: {}", e);
            }
        }
        "transcribe_file" => transcribe_file(app),
        JOIN => {
            if let Some((_, Some(link))) = crate::calendar::for_menu() {
                if let Err(e) = open::that_detached(link) {
                    log::error!("Tray: The call did not open: {}", e);
                }
            }
        }
        "dictations" => {
            focus_main_window(app);
            if let Err(e) = app.emit("open-dictations", ()) {
                log::error!("Tray: Failed to open the dictations: {}", e);
            }
        }
        "toggle_dictation" => crate::dictation::send(crate::dictation::Message::Toggle),
        "quit" => app.exit(0),
        id => {
            if let Some(mode) = id.strip_prefix(DICTATION_MODE) {
                crate::dictation::send(crate::dictation::Message::ChooseMode(mode.to_string()));
            } else if let Some(name) = id.strip_prefix(MICROPHONE) {
                choose_microphone(app, (!name.is_empty()).then(|| name.to_string()));
            }
        }
    }
}
fn toggle_recording_handler<R: Runtime>(app: &AppHandle<R>) {
    focus_main_window(app);
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        if crate::is_recording().await {
            stop_recording(&app_clone);
        } else {
            // Immediately show starting state
            set_tray_state(&app_clone, RecordingState::Starting);

            log::info!("Requesting a recording from tray");
            // Not a page load: that would lose the frontend state, such as waiting speaker jobs.
            crate::recording_window::report_start_request();
            if let Err(e) = app_clone.emit("start-recording-requested", ()) {
                log::error!("Tray toggle: Failed to request a recording: {}", e);
            }
            // The interface can refuse, for example without a model. Then nothing else changes the menu.
            tokio::time::sleep(std::time::Duration::from_secs(20)).await;
            if !crate::is_recording().await {
                update_tray_menu_async(&app_clone).await;
            }
        }
    });
}

/// Any sound or video, written down in the active mode of dictation
fn transcribe_file<R: Runtime>(app: &AppHandle<R>) {
    use tauri_plugin_dialog::DialogExt;
    focus_main_window(app);
    app.dialog().file().add_filter("Audio and video", crate::audio::constants::AUDIO_EXTENSIONS).pick_file(|file| {
        if let Some(path) = file.and_then(|file| file.into_path().ok()) {
            crate::dictation::send(crate::dictation::Message::File(path));
        }
    });
}

/// Returns whether the menu has to change.
async fn read_microphones<R: Runtime>(app: &AppHandle<R>) -> bool {
    // On Linux the recorder knows its microphones by other names
    if !cfg!(target_os = "macos") {
        return false;
    }
    let there = tokio::task::spawn_blocking(crate::audio::devices::microphone_names).await.unwrap_or_default();
    let preferred = crate::audio::recording_commands::get_preferred_microphone(app.clone()).await;
    let chosen = match crate::audio::recording_preferences::load_recording_preferences(app).await {
        Ok(preferences) => preferences.preferred_mic_device,
        Err(_) => return false,
    };
    let dictation = app.path().app_data_dir().ok().and_then(|dir| crate::dictation::settings::Settings::load(&dir).ok()).unwrap_or_default();
    let now = Some(Microphones::new(there, dictation.starred_microphones, &dictation.hidden_microphones, chosen, preferred));
    let mut known = MICROPHONES.lock().unwrap_or_else(|e| e.into_inner());
    let is_new = *known != now;
    *known = now;
    is_new
}

/// The settings of dictation have changed, which say what the menu tells about the microphones.
pub fn update_microphones<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        read_microphones(&app).await;
        update_tray_menu_async(&app).await;
    });
}

/// For the next recordings and dictations
fn choose_microphone<R: Runtime>(app: &AppHandle<R>, name: Option<String>) {
    use crate::audio::recording_preferences::{load_recording_preferences, save_recording_preferences};
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let saved = async {
            let mut preferences = load_recording_preferences(&app).await?;
            preferences.device_selection_version[0] = 1;
            preferences.preferred_mic_device = name;
            save_recording_preferences(&app, &preferences).await
        };
        if let Err(e) = saved.await {
            log::error!("Tray: The microphone was not changed: {}", e);
        }
        let _ = app.emit("recording-preferences-changed", ());
        crate::dictation::send(crate::dictation::Message::MicrophoneChosen);
        read_microphones(&app).await;
        update_tray_menu_async(&app).await;
    });
}

/// Draws a dot at the icon, or takes it away.
pub fn show_status<R: Runtime>(app: &AppHandle<R>, status: Option<Status>) {
    let (Some(tray), Some(icon)) = (app.tray_by_id("main-tray"), app.default_window_icon()) else { return };
    let (width, height) = (icon.width(), icon.height());
    let mut pixels = icon.rgba().to_vec();
    if let Some(status) = status {
        let color = match status {
            Status::Waiting => [255, 204, 0],
            Status::Recording => [255, 69, 58],
            Status::Processing => [10, 132, 255],
            Status::Done => [48, 209, 88],
        };
        draw_dot(&mut pixels, width, height, color);
    }
    if let Err(e) = tray.set_icon(Some(tauri::image::Image::new_owned(pixels, width, height))) {
        log::error!("Tray: Failed to change the icon: {}", e);
    }
}

/// In the lower right corner, with a gap around it, so that it stands out from the icon
fn draw_dot(pixels: &mut [u8], width: u32, height: u32, [red, green, blue]: [u8; 3]) {
    let radius = width.min(height) as f32 * 0.23;
    let gap = radius * 1.3;
    let (x0, y0) = (width as f32 - gap, height as f32 - gap);
    for (index, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((index as u32 % width) as f32 + 0.5, (index as u32 / width) as f32 + 0.5);
        let distance = ((x - x0).powi(2) + (y - y0).powi(2)).sqrt();
        if distance <= radius {
            pixel.copy_from_slice(&[red, green, blue, 255]);
        } else if distance <= gap {
            pixel[3] = 0;
        }
    }
}

fn pause_recording_handler<R: Runtime>(app: &AppHandle<R>) {
    // Immediately show pausing state
    set_tray_state(app, RecordingState::Pausing);

    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = crate::audio::recording_commands::pause_recording(app_clone.clone()).await {
            log::error!("Failed to pause recording from tray: {}", e);
            // Revert to current state on error
            update_tray_menu_async(&app_clone).await;
        } else {
            log::info!("Recording paused from tray");
            // The pause_recording function will call update_tray_menu, so no need to call it here
        }
    });
}

fn resume_recording_handler<R: Runtime>(app: &AppHandle<R>) {
    // Immediately show resuming state
    set_tray_state(app, RecordingState::Resuming);

    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = crate::audio::recording_commands::resume_recording(app_clone.clone()).await
        {
            log::error!("Failed to resume recording from tray: {}", e);
            // Revert to current state on error
            update_tray_menu_async(&app_clone).await;
        } else {
            log::info!("Recording resumed from tray");
            // The resume_recording function will call update_tray_menu, so no need to call it here
        }
    });
}

fn stop_recording_handler<R: Runtime>(app: &AppHandle<R>) {
    focus_main_window(app);
    stop_recording(app);
}

/// Stop and save the recording from any page. The page is told by `recording-stop-complete`.
#[tauri::command]
pub fn stop_recording_from_any_page<R: Runtime>(app: AppHandle<R>) {
    stop_recording(&app);
}

/// Stop and save the recording without opening the main window.
pub(crate) fn stop_recording<R: Runtime>(app: &AppHandle<R>) {
    // Immediately show stopping state
    set_tray_state(app, RecordingState::Stopping);

    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        log::info!("Tray: Stopping recording...");

        // Generate save path (same as RecordingControls.tsx)
        let data_dir = match app_clone.path().app_data_dir() {
            Ok(dir) => dir,
            Err(e) => {
                log::error!("Failed to get app data dir: {}", e);
                update_tray_menu_async(&app_clone).await;
                return;
            }
        };

        let timestamp = chrono::Local::now().format("%Y-%m-%dT%H-%M-%S").to_string();
        let save_path = data_dir.join(format!("recording-{}.wav", timestamp));

        // Call Rust stop_recording command (like pause/resume pattern)
        let stop_result = crate::audio::recording_commands::stop_recording(
            app_clone.clone(),
            crate::audio::recording_commands::RecordingArgs {
                save_path: save_path.to_string_lossy().to_string(),
            },
        )
        .await;

        // Handle result
        match stop_result {
            Ok(StopOutcome::Stopped) => {
                log::info!("Tray: Recording stopped successfully");

                // Trigger frontend post-processing via event (works from any page)
                // (SQLite save, navigation, analytics)
                if let Err(e) = app_clone.emit("recording-stop-complete", true) {
                    log::error!("Tray: Failed to emit recording-stop-complete event: {}", e);
                }
            }
            Ok(StopOutcome::AlreadyStopping) => {},
            Ok(StopOutcome::NotActive) => update_tray_menu_async(&app_clone).await,
            Err(e) => {
                log::error!("Tray: Failed to stop recording: {}", e);
                // Otherwise the app would end much later, after the next stop
                crate::quit::stay_open();
                // Revert tray state on error
                update_tray_menu_async(&app_clone).await;
            }
        }
    });
}

pub fn update_tray_menu<R: Runtime>(app: &AppHandle<R>) {
    // For sync update, spawn async task to get current state
    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        // Small delay to ensure recording state has been updated
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        update_tray_menu_async(&app_clone).await;
    });
}

pub fn set_tray_state<R: Runtime>(app: &AppHandle<R>, state: RecordingState) {
    log::info!("Tray: Setting intermediate state: {:?}", state);
    // During recording state transitions, we assume recording is allowed (we're already recording)
    if let Ok(menu) = build_menu(app, state, true) {
        if let Some(tray) = app.tray_by_id("main-tray") {
            let result = tray.set_menu(Some(menu));
            log::info!("Tray: Intermediate state menu update result: {:?}", result);
        } else {
            log::warn!("Tray: Could not find tray with id 'main-tray'");
        }
    } else {
        log::error!("Tray: Failed to build menu for intermediate state");
    }
}

async fn get_current_recording_state() -> RecordingState {
    // Check if currently recording
    let is_recording = crate::audio::recording_commands::is_recording().await;
    log::info!(
        "Tray: get_current_recording_state - is_recording: {}",
        is_recording
    );

    if !is_recording {
        log::info!("Tray: Recording state is Stopped");
        return RecordingState::Stopped;
    }

    // Check if paused
    let is_paused = crate::audio::recording_commands::is_recording_paused().await;
    log::info!("Tray: is_paused: {}", is_paused);

    if is_paused {
        log::info!("Tray: Recording state is Paused");
        RecordingState::Paused
    } else {
        log::info!("Tray: Recording state is Recording");
        RecordingState::Recording
    }
}

/// Check if recording is allowed based on onboarding status and transcription model availability
/// Returns true if:
/// - Onboarding is complete (user may prefer Whisper later), OR
/// - Parakeet transcription model is ready (downloaded)
async fn check_can_record<R: Runtime>(app: &AppHandle<R>) -> bool {
    // First check if onboarding is complete
    let onboarding_complete = match crate::onboarding::load_onboarding_status(app).await {
        Ok(status) => status.completed,
        Err(e) => {
            log::warn!("Tray: Failed to load onboarding status: {}, assuming complete", e);
            true // Assume complete if we can't check (safe default)
        }
    };

    // If onboarding is complete, always allow recording
    // (user may prefer Whisper or have their own transcription setup)
    if onboarding_complete {
        return true;
    }

    // During onboarding, check if Parakeet transcription model is ready
    match crate::parakeet_engine::commands::parakeet_has_available_models().await {
        Ok(has_models) => has_models,
        Err(e) => {
            log::warn!("Tray: Failed to check Parakeet models: {}, assuming not ready", e);
            false
        }
    }
}

pub async fn update_tray_menu_async<R: Runtime>(app: &AppHandle<R>) {
    log::info!("Tray: update_tray_menu_async called");
    // Get the current recording state
    let recording_state = get_current_recording_state().await;
    log::info!("Tray: Current recording state: {:?}", recording_state);

    // Determine if recording should be allowed
    // Only block recording during incomplete onboarding when no transcription model is ready
    let can_record = check_can_record(app).await;
    log::info!("Tray: can_record: {}", can_record);

    if MICROPHONES.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
        read_microphones(app).await;
    }

    if let Ok(menu) = build_menu(app, recording_state, can_record) {
        if let Some(tray) = app.tray_by_id("main-tray") {
            let result = tray.set_menu(Some(menu));
            log::info!("Tray: Menu update result: {:?}", result);
        } else {
            log::warn!("Tray: Could not find tray with id 'main-tray'");
        }
    } else {
        log::error!("Tray: Failed to build menu");
    }
}

fn build_menu<R: Runtime>(
    app: &AppHandle<R>,
    state: RecordingState,
    can_record: bool, // True if recording is allowed (onboarding complete OR transcription model ready)
) -> tauri::Result<tauri::menu::Menu<R>> {
    let mut builder = MenuBuilder::new(app);

    if let Some((title, link)) = crate::calendar::for_menu() {
        let name = match &link {
            Some(link) => format!("Join “{title}” at {}", crate::calendar::Meeting::site(link)),
            None => title,
        };
        builder = builder
            .item(&MenuItemBuilder::with_id(JOIN, name).enabled(link.is_some()).build(app)?)
            .item(&PredefinedMenuItem::separator(app)?);
    }

    // If recording is not allowed (during onboarding, no transcription model), show disabled message
    if !can_record {
        builder = builder.item(
            &MenuItemBuilder::new("⏳ Downloading transcription model...")
                .enabled(false)
                .build(app)?,
        );
    } else {
        match state {
            RecordingState::Stopped => {
                builder = builder
                    .item(&MenuItemBuilder::with_id("toggle_recording", "Start Recording").build(app)?);
            }
            RecordingState::Starting => {
                builder = builder.item(
                    &MenuItemBuilder::new("🔄 Starting Recording...")
                        .enabled(false)
                        .build(app)?,
                );
            }
            RecordingState::Recording => {
                builder = builder
                    .item(&MenuItemBuilder::with_id("pause_recording", "⏸ Pause Recording").build(app)?)
                    .item(&MenuItemBuilder::with_id("stop_recording", "⏹ Stop Recording").build(app)?);
            }
            RecordingState::Pausing => {
                builder = builder
                    .item(
                        &MenuItemBuilder::new("⏸ Pausing...")
                            .enabled(false)
                            .build(app)?,
                    )
                    .item(&MenuItemBuilder::with_id("stop_recording", "⏹ Stop Recording").build(app)?);
            }
            RecordingState::Paused => {
                builder = builder
                    .item(
                        &MenuItemBuilder::with_id("resume_recording", "▶ Resume Recording")
                            .build(app)?,
                    )
                    .item(&MenuItemBuilder::with_id("stop_recording", "⏹ Stop Recording").build(app)?);
            }
            RecordingState::Resuming => {
                builder = builder
                    .item(
                        &MenuItemBuilder::new("▶ Resuming...")
                            .enabled(false)
                            .build(app)?,
                    )
                    .item(&MenuItemBuilder::with_id("stop_recording", "⏹ Stop Recording").build(app)?);
            }
            RecordingState::Stopping => {
                builder = builder.item(
                    &MenuItemBuilder::new("⏹ Stopping...")
                        .enabled(false)
                        .build(app)?,
                );
            }
        }
    }

    if can_record {
        if let Some(modes) = crate::dictation::modes_for_menu(app) {
            builder = builder.item(&MenuItemBuilder::with_id("toggle_dictation", "Start or Stop Dictation").build(app)?);
            // One mode is no choice
            if modes.len() > 1 {
                let mut submenu = SubmenuBuilder::new(app, "Dictation Mode");
                for (id, name, is_active) in modes {
                    let item = CheckMenuItemBuilder::with_id(format!("{DICTATION_MODE}{id}"), name).checked(is_active);
                    submenu = submenu.item(&item.build(app)?);
                }
                builder = builder.item(&submenu.build()?);
            }
            builder = builder
                .item(&MenuItemBuilder::with_id("transcribe_file", "Transcribe File...").build(app)?)
                .item(&MenuItemBuilder::with_id("dictations", "Dictations").build(app)?);
        }
        // A copy: every item waits for the main thread, which may want the same lock
        let microphones = MICROPHONES.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(microphones) = microphones {
            let mut submenu = SubmenuBuilder::new(app, "Microphone");
            let item = |id: &str, name: &str, is_chosen| CheckMenuItemBuilder::with_id(id, name).checked(is_chosen).build(app);
            for MicrophoneItem { id, label, is_chosen } in microphones.items() {
                submenu = submenu.item(&item(&id, &label, is_chosen)?);
            }
            builder = builder.item(&PredefinedMenuItem::separator(app)?).item(&submenu.build()?);
        }
    }

    builder
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&MenuItemBuilder::with_id("open_window", "Open Main Window").build(app)?)
        .item(&settings_item(app, "Settings")?)
        .item(&MenuItemBuilder::with_id("help", "Help").build(app)?)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&MenuItemBuilder::new(format!("Meetily {}", app.package_info().version)).enabled(false).build(app)?)
        .item(&MenuItemBuilder::with_id("quit", "Quit").build(app)?)
        .build()
}

fn settings_item<R: Runtime>(app: &AppHandle<R>, name: &str) -> tauri::Result<MenuItem<R>> {
    let item = MenuItemBuilder::with_id("settings", name);
    // Other systems have no such keys
    if cfg!(target_os = "macos") { item.accelerator("Cmd+,").build(app) } else { item.build(app) }
}

/// The menu of the app in front: the usual one of macOS, which has no item for the settings and an empty "Help".
/// Its events come to `handle_menu_event` as well.
#[cfg(target_os = "macos")]
pub fn app_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let menu = Menu::default(app)?;
    let items = menu.items()?;
    if let Some(own) = items.first().and_then(|item| item.as_submenu()) {
        // After "About" and its line
        own.insert_items(&[&settings_item(app, "Settings...")?, &PredefinedMenuItem::separator(app)?], 2)?;
    }
    if let Some(help) = items.iter().find(|item| item.id() == HELP_SUBMENU_ID).and_then(|item| item.as_submenu()) {
        help.append(&MenuItemBuilder::with_id("help", "Meetily Help").build(app)?)?;
    }
    Ok(menu)
}

pub(crate) fn focus_main_window<R: Runtime>(app: &AppHandle<R>) {
    log::info!("Opening the main window");
    #[cfg(target_os = "macos")]
    if let Err(e) = app.show() {
        log::error!("Failed to unhide the app: {}", e);
    }
    if let Some(window) = app.get_webview_window("main") {
        if let Err(e) = window.unminimize() {
            log::error!("Failed to unminimize main window: {}", e);
        }

        if let Err(e) = window.show() {
            log::error!("Failed to show main window: {}", e);
        }

        if let Err(e) = window.set_focus() {
            log::error!("Failed to focus main window: {}", e);
        }

        if let Err(e) = window.eval("window.focus()") {
            log::error!("Failed to focus main webview: {}", e);
        }
    } else {
        log::warn!("Could not find main window");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_names_the_microphone_that_is_used() {
        let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        let (there, starred, hidden) = (names(&["Camera", "Mac", "Headset"]), names(&["Headset", "Studio"]), names(&["Camera"]));
        let shown = |chosen: Option<&str>, preferred: Option<&str>| {
            let known = Microphones::new(there.clone(), starred.clone(), &hidden, chosen.map(str::to_string), preferred.map(str::to_string));
            known.items().into_iter().map(|item| (item.label, item.is_chosen)).collect::<Vec<_>>()
        };
        let item = |label: &str, is_chosen| (label.to_string(), is_chosen);
        // A crossed-out one is offered only if it is chosen
        assert_eq!(shown(None, Some("Headset")), [item("Automatic (Headset)", true), item("Mac", false), item("Headset ★", false)]);
        assert_eq!(shown(Some("Camera"), None), [item("System Default", false), item("Camera", true), item("Mac", false), item("Headset ★", false)]);
        assert_eq!(shown(Some("Studio"), None).last(), Some(&item("Studio (not connected)", true)));
        assert_eq!(Microphones::new(there, starred, &hidden, None, None).items()[2].id, "microphone:Headset");
    }

    #[test]
    fn the_dot_covers_only_its_corner() {
        let mut pixels = [9u8, 9, 9, 255].repeat(32 * 32);
        draw_dot(&mut pixels, 32, 32, [1, 2, 3]);
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&pixels[(y * 32 + x) * 4..][..4]).unwrap();
        assert_eq!(at(0, 0), [9, 9, 9, 255]);
        assert_eq!(at(16, 8), [9, 9, 9, 255]);
        assert_eq!(at(22, 22), [1, 2, 3, 255]);
        // The gap
        assert_eq!(at(22, 14)[3], 0);
    }
}
