use crate::audio::recording_commands::StopOutcome;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{
    Emitter,
    menu::{CheckMenuItemBuilder, MenuBuilder, MenuItem, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Runtime,
};
#[cfg(target_os = "macos")]
use tauri::menu::{Menu, HELP_SUBMENU_ID};
use tokio::sync::watch;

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

    let builder = TrayIconBuilder::with_id("main-tray");
    #[cfg(target_os = "macos")]
    let builder = builder.icon(MARK).icon_as_template(true);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.icon(app.default_window_icon().unwrap().clone());
    builder
        .menu(&menu)
        .tooltip("Tandem")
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
        "help" | "report" => {
            focus_main_window(app);
            // The page for both has a part for reports
            if let Err(e) = app.emit("open-help", (item_id == "report").then_some("report")) {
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

/// Moves the dot at the icon to a status, or takes it away. `is_still`: "Reduce motion" is on.
pub fn show_status<R: Runtime>(app: &AppHandle<R>, status: Option<Status>, is_still: bool) {
    static WANTED: OnceLock<watch::Sender<(Option<Status>, bool)>> = OnceLock::new();
    // One task draws all of it, so that an old picture never comes after a new one
    let wanted = WANTED.get_or_init(|| {
        let (wanted, changes) = watch::channel((None, is_still));
        let app = app.clone();
        #[cfg(not(target_os = "macos"))]
        let icon = app.default_window_icon().map(|icon| shrink(icon.rgba(), icon.width(), icon.height()));
        tauri::async_runtime::spawn(follow(changes, move |dot| {
            let Some(tray) = app.tray_by_id("main-tray") else { return };
            #[cfg(target_os = "macos")]
            let drawn = show_mark(&tray, dot);
            #[cfg(not(target_os = "macos"))]
            let drawn = icon.as_ref().map_or(Ok(()), |(icon, width, height)| {
                let mut pixels = icon.clone();
                draw_dot(&mut pixels, *width, *height, dot, &ON_ICON);
                tray.set_icon(Some(tauri::image::Image::new_owned(pixels, *width, *height)))
            });
            if let Err(e) = drawn {
                log::error!("Tray: Failed to change the icon: {}", e);
            }
        }));
        wanted
    });
    wanted.send_replace((status, is_still));
}

/// The mark of the app. As a template picture macOS draws it light or dark, as the menu bar needs it.
#[cfg(target_os = "macos")]
const MARK: tauri::image::Image<'static> = tauri::include_image!("icons/menu_bar.png");

#[cfg(target_os = "macos")]
extern "C" {
    fn menu_bar_show(item: *const std::ffi::c_void, mark: *const u8, dot: *const u8, side: i32);
}

/// A template picture has no colors. So with a dot the mark and the dot go to recording-window/MenuBar.swift one by one.
#[cfg(target_os = "macos")]
fn show_mark<R: Runtime>(tray: &tauri::tray::TrayIcon<R>, dot: Dot) -> tauri::Result<()> {
    if dot.size == 0.0 {
        return tray.set_icon_with_as_template(Some(MARK), true);
    }
    let side = MARK.width();
    let [mark, dot] = mark_and_dot(MARK.rgba(), side, dot);
    tray.with_inner_tray_icon(move |tray| {
        if let Some(item) = tray.ns_status_item() {
            unsafe { menu_bar_show(objc2::rc::Retained::as_ptr(&item).cast(), mark.as_ptr(), dot.as_ptr(), side as i32) };
        }
    })
}

/// The mark with the gap for the dot, and the dot alone
#[cfg(target_os = "macos")]
fn mark_and_dot(mark: &[u8], side: u32, dot: Dot) -> [Vec<u8>; 2] {
    let (mut mark, mut alone) = (mark.to_vec(), vec![0; mark.len()]);
    draw_dot(&mut mark, side, side, Dot { opacity: 0.0, ..dot }, &ON_MARK);
    draw_dot(&mut alone, side, side, dot, &ON_MARK);
    [mark, alone]
}

/// The dot on its way from one status to the next
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Dot {
    color: [f32; 3],
    /// A part of the full size. 0 is no dot.
    size: f32,
    opacity: f32,
}

/// The way to another status takes 200 ms.
const STEPS: u16 = 5;
const STEP: Duration = Duration::from_millis(40);
/// While something is written down, the dot gets paler and back in 1.8 seconds.
const BREATH_STEPS: u16 = 12;
const BREATH_STEP: Duration = Duration::from_millis(150);

impl Dot {
    /// Without a status the dot shrinks and keeps its color.
    fn of(status: Option<Status>, last: Dot) -> Self {
        let color = match status {
            None => return Self { size: 0.0, ..last },
            Some(Status::Waiting) => [255.0, 204.0, 0.0],
            Some(Status::Recording) => [255.0, 69.0, 58.0],
            Some(Status::Processing) => [10.0, 132.0, 255.0],
            Some(Status::Done) => [48.0, 209.0, 88.0],
        };
        Self { color, size: 1.0, opacity: 1.0 }
    }

    /// `part` of the way to `end`, slower at its end. A dot that appears has its color from the start.
    fn towards(self, end: Dot, part: f32) -> Self {
        let from = if self.size == 0.0 { Self { size: 0.0, ..end } } else { self };
        let part = 1.0 - (1.0 - part).powi(2);
        let between = |a: f32, b: f32| a + (b - a) * part;
        Self {
            color: std::array::from_fn(|index| between(from.color[index], end.color[index])),
            size: between(from.size, end.size),
            opacity: between(from.opacity, end.opacity),
        }
    }

    fn breathing(self, step: u16) -> Self {
        let turn = f32::from(step % BREATH_STEPS) / f32::from(BREATH_STEPS) * std::f32::consts::TAU;
        Self { opacity: self.opacity * (0.7 + 0.3 * turn.cos()), ..self }
    }
}

/// The dots on the way to a status, each with its time. After them the icon stands still, so that a recording of hours
/// costs nothing. Only the dot for writing goes on, which takes seconds.
fn dots(from: Dot, (status, is_still): (Option<Status>, bool)) -> impl Iterator<Item = (Dot, Duration)> {
    let end = Dot::of(status, from);
    let steps = if is_still { 1 } else { STEPS };
    let way = (1..=steps).map(move |step| (from.towards(end, f32::from(step) / f32::from(steps)), STEP));
    let breathes = status == Some(Status::Processing) && !is_still;
    way.chain((1..=BREATH_STEPS).cycle().take_while(move |_| breathes).map(move |step| (end.breathing(step), BREATH_STEP)))
}

async fn follow(mut wanted: watch::Receiver<(Option<Status>, bool)>, draw: impl Fn(Dot)) {
    let mut dot = Dot::default();
    while wanted.changed().await.is_ok() {
        let mut coming = dots(dot, *wanted.borrow_and_update());
        while let Some((next, time)) = coming.next() {
            dot = next;
            draw(dot);
            // Another status does not wait for the end of the way
            if let Ok(changed) = tokio::time::timeout(time, wanted.changed()).await {
                if changed.is_err() {
                    return;
                }
                coming = dots(dot, *wanted.borrow_and_update());
            }
        }
    }
}

/// The icon of the app has 1024 pixels, and every picture is packed on the main thread.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn shrink(pixels: &[u8], width: u32, height: u32) -> (Vec<u8>, u32, u32) {
    let factor = (height / 72).max(1);
    let (small_width, small_height) = (width / factor, height / factor);
    let mut small = Vec::with_capacity((small_width * small_height * 4) as usize);
    for index in 0..small_width * small_height {
        let (left, top) = (index % small_width * factor, index / small_width * factor);
        // Transparent pixels have no part in the color
        let mut sum = [0u32; 4];
        for pixel in (0..factor * factor).map(|index| ((top + index / factor) * width + left + index % factor) as usize * 4) {
            let alpha = u32::from(pixels[pixel + 3]);
            (0..3).for_each(|channel| sum[channel] += u32::from(pixels[pixel + channel]) * alpha);
            sum[3] += alpha;
        }
        small.extend((0..3).map(|channel| (sum[channel] / sum[3].max(1)) as u8));
        small.push((sum[3] / (factor * factor)) as u8);
    }
    (small, small_width, small_height)
}

/// Where the middle of the dot is, and its size, as parts of the side of the picture
struct Place {
    x: f32,
    y: f32,
    radius: f32,
}

/// In the lower right corner of the icon of the app
#[cfg_attr(target_os = "macos", allow(dead_code))]
const ON_ICON: Place = Place { x: 0.7, y: 0.7, radius: 0.23 };
/// The mark leaves its upper right corner free.
#[cfg(target_os = "macos")]
const ON_MARK: Place = Place { x: 0.82, y: 0.19, radius: 0.18 };

/// With a gap around it, so that it stands out from the icon
fn draw_dot(pixels: &mut [u8], width: u32, height: u32, dot: Dot, place: &Place) {
    if dot.size == 0.0 {
        return;
    }
    let radius = width.min(height) as f32 * place.radius * dot.size;
    let gap = radius * 1.3;
    let (x0, y0) = (width as f32 * place.x, height as f32 * place.y);
    for (index, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((index as u32 % width) as f32 + 0.5, (index as u32 / width) as f32 + 0.5);
        let distance = ((x - x0).powi(2) + (y - y0).powi(2)).sqrt();
        // How much of the pixel is inside
        let inside = |radius: f32| (radius - distance + 0.5).clamp(0.0, 1.0);
        let (of_dot, of_icon) = (inside(radius) * dot.opacity, f32::from(pixel[3]) / 255.0 * (1.0 - inside(gap)));
        if inside(gap) == 0.0 {
            continue;
        }
        let alpha = of_dot + of_icon * (1.0 - of_dot);
        for (channel, color) in dot.color.iter().enumerate() {
            let mixed = color * of_dot + f32::from(pixel[channel]) * of_icon * (1.0 - of_dot);
            pixel[channel] = (mixed / alpha.max(f32::EPSILON)).round() as u8;
        }
        pixel[3] = (alpha * 255.0).round() as u8;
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
        .item(&MenuItemBuilder::with_id("report", "Report a Problem...").build(app)?)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&MenuItemBuilder::new(format!("Tandem {}", app.package_info().version)).enabled(false).build(app)?)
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
        help.append(&MenuItemBuilder::with_id("help", "Tandem Help").build(app)?)?;
        help.append(&MenuItemBuilder::with_id("report", "Report a Problem...").build(app)?)?;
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
        let draw = |size, opacity| {
            let mut pixels = [9u8, 9, 9, 255].repeat(32 * 32);
            draw_dot(&mut pixels, 32, 32, Dot { color: [1.0, 2.0, 3.0], size, opacity }, &ON_ICON);
            move |x: usize, y: usize| <[u8; 4]>::try_from(&pixels[(y * 32 + x) * 4..][..4]).unwrap()
        };
        let whole = draw(1.0, 1.0);
        assert_eq!(whole(0, 0), [9, 9, 9, 255]);
        assert_eq!(whole(16, 8), [9, 9, 9, 255]);
        assert_eq!(whole(22, 22), [1, 2, 3, 255]);
        // The gap
        assert_eq!(whole(22, 14)[3], 0);
        // Paler, the gap stays as it is
        let pale = draw(1.0, 0.4);
        assert_eq!((pale(22, 22), pale(22, 14)[3]), ([1, 2, 3, 102], 0));
        // It grows from its middle
        let half = draw(0.5, 1.0);
        assert_eq!((half(22, 22), half(22, 14)), ([1, 2, 3, 255], [9, 9, 9, 255]));
        let none = draw(0.0, 1.0);
        assert!((0..32 * 32).all(|index| none(index % 32, index / 32) == [9, 9, 9, 255]));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_mark_leaves_room_for_the_dot_and_has_no_color_of_its_own() {
        let side = MARK.width();
        assert_eq!((side, MARK.height()), (36, 36));
        let red = Dot::of(Some(Status::Recording), Dot::default());
        let [mark, dot] = mark_and_dot(MARK.rgba(), side, red);
        let at = |pixels: &[u8], x: usize, y: usize| <[u8; 4]>::try_from(&pixels[(y * 36 + x) * 4..][..4]).unwrap();
        // A side of the lower ring, far from the dot
        assert_eq!((at(&mark, 30, 24), at(&dot, 30, 24)), ([0, 0, 0, 255], [0; 4]));
        assert_eq!(at(&dot, 29, 6), [255, 69, 58, 255]);
        // The gap cuts the corner of the upper ring
        assert_eq!((at(MARK.rgba(), 22, 9)[3], at(&mark, 22, 9)[3], at(&dot, 22, 9)[3]), (255, 0, 0));
        // The rest of the mark is as it was, most of it
        let covered = |pixels: &[u8]| pixels.chunks(4).filter(|pixel| pixel[3] > 127).count();
        assert!(covered(&mark) * 10 > covered(MARK.rgba()) * 8, "{} of {}", covered(&mark), covered(MARK.rgba()));
    }

    #[test]
    fn only_writing_moves_the_dot_for_long() {
        let recording = Dot::of(Some(Status::Recording), Dot::default());
        for status in [None, Some(Status::Waiting), Some(Status::Recording), Some(Status::Done)] {
            let way: Vec<_> = dots(recording, (status, false)).take(100).collect();
            assert_eq!(way.len(), 5, "{status:?}");
            assert_eq!(way[4].0, Dot::of(status, recording));
            assert_eq!(way.iter().map(|(_, time)| time.as_millis()).sum::<u128>(), 200);
        }
        let written: Vec<_> = dots(recording, (Some(Status::Processing), false)).take(100).collect();
        let end = Dot::of(Some(Status::Processing), recording);
        assert_eq!((written.len(), written[4].0, written[4 + 12].0), (100, end, end));
        let palest = written.iter().map(|(dot, _)| dot.opacity).fold(1.0, f32::min);
        assert!((0.39..0.41).contains(&palest), "{palest}");
        assert!(written[5..].iter().all(|(dot, time)| dot.size == 1.0 && *time >= Duration::from_millis(100)));
    }

    #[test]
    fn nothing_moves_with_reduced_motion() {
        for status in [None, Some(Status::Recording), Some(Status::Processing)] {
            let shown: Vec<_> = dots(Dot::default(), (status, true)).take(100).map(|(dot, _)| dot).collect();
            assert_eq!(shown, [Dot::of(status, Dot::default())], "{status:?}");
        }
    }

    #[test]
    fn a_dot_appears_in_its_own_color() {
        let green = Dot::of(Some(Status::Done), Dot::default());
        let gone = Dot { size: 0.0, ..Dot::of(Some(Status::Recording), Dot::default()) };
        assert!(dots(gone, (Some(Status::Done), false)).all(|(dot, _)| dot.color == green.color));
        // And goes in the same
        assert!(dots(green, (None, false)).all(|(dot, _)| dot.color == green.color && dot.opacity == 1.0));
    }

    #[tokio::test]
    async fn the_dot_follows_the_last_status_and_then_rests() {
        let (wanted, changes) = watch::channel((None, false));
        let (seen, mut drawn) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio::spawn(follow(changes, move |dot| seen.send(dot).unwrap()));
        let mut rested = || {
            let mut last = None;
            let mut count = 0;
            while let Ok(dot) = drawn.try_recv() {
                (last, count) = (Some(dot), count + 1);
            }
            (last, count)
        };
        wanted.send_replace((Some(Status::Processing), false));
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert!(rested().1 > 5, "it breathes");
        wanted.send_replace((Some(Status::Done), false));
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert_eq!(rested().0, Some(Dot::of(Some(Status::Done), Dot::default())));
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(rested(), (None, 0));
        drop(wanted);
        task.await.unwrap();
    }

    #[test]
    fn a_big_icon_gets_small() {
        // Red to the left, nothing to the right
        let big: Vec<u8> = (0..144 * 144).flat_map(|index| if index % 144 < 73 { [200, 0, 0, 255] } else { [0, 0, 0, 0] }).collect();
        let (small, width, height) = shrink(&big, 144, 144);
        let at = |x: usize| <[u8; 4]>::try_from(&small[(10 * 72 + x) * 4..][..4]).unwrap();
        assert_eq!((width, height, small.len()), (72, 72, 72 * 72 * 4));
        // The edge is half as strong, and not darker
        assert_eq!([at(35), at(36), at(37)], [[200, 0, 0, 255], [200, 0, 0, 127], [0, 0, 0, 0]]);
        assert_eq!(shrink(&small, 72, 72).0, small);
    }
}
