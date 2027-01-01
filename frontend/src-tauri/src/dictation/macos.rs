//! The parts of dictation in Swift: recording-window/OtherApp.swift and DictationKeys.swift.

use super::around::Piece;
use super::commands::Refused;
use super::settings::Settings;
use super::{KeyEvent, Message};
use super::modes::OtherSound;
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, CStr, CString};
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::oneshot;

extern "C" {
    fn dictation_free(text: *mut c_char);
    fn dictation_is_trusted(ask: bool) -> bool;
    fn dictation_target(text_length: i32, looks_around: bool) -> *mut c_char;
    fn dictation_raise_microphone(is_raised: bool);
    fn dictation_is_lid_closed() -> bool;
    fn dictation_user_name() -> *mut c_char;
    fn dictation_computer_name() -> *mut c_char;
    fn dictation_copied_text(seconds: f64) -> *mut c_char;
    fn dictation_watch_copies(is_wanted: bool);
    fn dictation_copy_count() -> i32;
    fn dictation_copy(text: *const c_char, is_transient: bool);
    fn dictation_program() -> i32;
    fn dictation_watch_cursor();
    fn dictation_is_untouched() -> bool;
    fn dictation_refused_keys(json: *const c_char) -> *mut c_char;
    fn dictation_type(text: *const c_char, program: i32, is_transient: bool, presses_return: bool, on_done: extern "C" fn(i32));
    fn dictation_paste(
        json: *const c_char,
        program: i32,
        keeps_clipboard: bool,
        is_transient: bool,
        presses_return: bool,
        tries_again: bool,
        on_done: extern "C" fn(i32),
    );
    fn draw_finish() -> i32;
    fn draw_start(on_event: extern "C" fn(*const c_char));
    fn draw_set(is_on: bool, is_dictating: bool);
    fn draw_is_allowed(ask: bool) -> bool;
    fn dictation_keys(json: *const c_char, on_key: extern "C" fn(*const c_char, i32));
    fn dictation_effect(style: *const c_char, kind: i32, volume: f32);
    fn dictation_other_sound(part: f32, delay: f64);
    fn dictation_restore_sound_now();
    fn dictation_pause_media(is_paused: bool, delay: f64);
    fn dictation_mute_rest(delay: f64);
    fn dictation_muffle(is_on: bool, delay: f64);
    fn dictation_is_shift_down() -> bool;
    fn dictation_are_modifiers_down() -> bool;
    fn dictation_programs() -> *mut c_char;
    fn dictation_markdown_programs() -> *mut c_char;
    fn dictation_program_icon(id: *const c_char) -> *mut c_char;
    fn dictation_unknown_words(json: *const c_char, text: *const c_char) -> *mut c_char;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Field {
    Text,
    Other,
    Secure,
    #[default]
    Unknown,
}

/// The program in front and the field with the cursor
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Target {
    /// The process, or 0 if nobody knows it
    pub pid: i32,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub field: Field,
    pub url: Option<String>,
    pub selected_text: Option<String>,
    pub window_title: Option<String>,
    pub text_before: Option<String>,
    pub text_after: Option<String>,
    /// Other texts of the window, the nearest first. Only if they were asked for.
    pub around: Vec<Piece>,
    /// A line break would send what is there, or go to the next field
    pub is_single_line: bool,
    /// The text there cannot be changed. Terminals say this too.
    pub is_read_only: bool,
    /// The cursor is in a terminal, which can be a part of an editor
    pub is_terminal: bool,
    /// The program is for code or for commands, so it may have a terminal somewhere
    pub is_for_code: bool,
    /// The program opens web pages
    pub is_browser: bool,
    /// The field is in a page with an address. Otherwise `url` is only what the window shows, such as the page behind a
    /// panel of the browser.
    pub is_in_page: bool,
    /// Addresses of the pages inside of that page that hold the field, such as a chat from somewhere else or of an extension
    pub frames: Vec<String>,
    /// What the program says about itself, such as "public.app-category.healthcare-fitness"
    pub category: Option<String>,
}

/// A shortcut and the name that comes back when it is pressed
#[derive(Serialize)]
pub struct Shortcut<'a> {
    pub name: &'a str,
    pub keys: &'a str,
}

/// A text that Swift gives away
pub(crate) fn take(text: *mut c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    let owned = unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned();
    unsafe { dictation_free(text) };
    Some(owned)
}

pub(crate) fn c_text(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

pub fn is_trusted(ask: bool) -> bool {
    unsafe { dictation_is_trusted(ask) }
}

/// Other programs answer slowly, so not on a thread that must not wait.
pub async fn target() -> Target {
    target_with(40, false).await
}

/// With so many letters before the cursor, and with what stands around it if the mode wants that
pub async fn target_with(text_length: i32, looks_around: bool) -> Target {
    let read = move || take(unsafe { dictation_target(text_length, looks_around) }).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
    tokio::task::spawn_blocking(read).await.unwrap_or_default()
}

/// The process that gets the keys now
pub fn program() -> i32 {
    unsafe { dictation_program() }
}

/// Before a text is inserted: from now on it is noticed when a key or a button of the mouse is pressed.
pub fn watch_cursor() {
    unsafe { dictation_watch_cursor() }
}

/// Nothing was pressed since `watch_cursor`, except for the shortcuts of Tandem.
pub fn is_untouched() -> bool {
    unsafe { dictation_is_untouched() }
}

/// What the user has copied in this last time, also while a dictation is on the clipboard for a moment. Needs
/// `watch_copies`.
pub fn copied_text(within: Duration) -> Option<String> {
    take(unsafe { dictation_copied_text(within.as_secs_f64()) })
}

/// macOS does not tell when something was copied, so Swift looks every second, but only if a mode needs it.
pub fn watch_copies(is_wanted: bool) {
    unsafe { dictation_watch_copies(is_wanted) }
}

/// Another number after every copy. It tells nothing about what was copied.
pub fn copy_count() -> i32 {
    unsafe { dictation_copy_count() }
}

pub fn copy(text: &str, is_transient: bool) {
    unsafe { dictation_copy(c_text(text).as_ptr(), is_transient) }
}

pub async fn type_text(text: &str, way: Way) -> Ending {
    let text = c_text(text);
    insert(|| unsafe { dictation_type(text.as_ptr(), way.program, way.is_transient, way.presses_return, on_inserted) }).await
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Pasted {
    Text(String),
    /// Path of a PNG
    Picture(String),
}

/// How an insertion ended
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// The user has gone to another program before the end. The rest of the text is on the clipboard.
    Left,
    Whole,
    /// The same, but the whole text was there already. Return or a picture is missing.
    Unfinished,
    /// Nothing took the text from the clipboard. It is still there.
    Ignored,
    /// The user has copied something else before the program took the text
    Overtaken,
    /// The program does not take pictures. The text is there, and Return was not pressed.
    WithoutPicture,
}

/// How a text gets into a program
pub struct Way {
    /// The process that was looked at. Nothing goes to another one.
    pub program: i32,
    /// What was copied before comes back
    pub keeps_clipboard: bool,
    pub is_transient: bool,
    pub presses_return: bool,
    /// The program is known to drop a paste now and then. Only if it surely has, it gets another one.
    pub tries_again: bool,
}

static INSERTED: Mutex<Option<oneshot::Sender<Ending>>> = Mutex::new(None);

/// On the main thread
extern "C" fn on_inserted(ending: i32) {
    let ending = match ending {
        1 => Ending::Whole,
        2 => Ending::Unfinished,
        3 => Ending::Ignored,
        4 => Ending::Overtaken,
        5 => Ending::WithoutPicture,
        _ => Ending::Left,
    };
    if let Some(inserted) = INSERTED.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = inserted.send(ending);
    }
}

/// Waits until everything is written. Only one insertion at a time.
async fn insert(begin: impl FnOnce()) -> Ending {
    let (inserted, done) = oneshot::channel();
    *INSERTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(inserted);
    begin();
    // Typing takes the longest: 20 letters in 8 milliseconds
    tokio::time::timeout(Duration::from_secs(120), done).await.ok().and_then(Result::ok).unwrap_or(Ending::Left)
}

/// Texts and pictures one after another, because no program takes both at once
pub async fn paste(parts: &[Pasted], way: Way) -> Ending {
    let Ok(json) = serde_json::to_string(parts) else { return Ending::Left };
    let json = c_text(&json);
    let begin = move || unsafe { dictation_paste(json.as_ptr(), way.program, way.keeps_clipboard, way.is_transient, way.presses_return, way.tries_again, on_inserted) };
    // It may ask the program about its field first, which answers slowly
    insert(|| drop(tokio::task::spawn_blocking(begin))).await
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum DrawEvent {
    Start,
    Drawn { number: u32, age: f64 },
    Shot { number: u32, path: Option<std::path::PathBuf> },
}

extern "C" fn on_draw(json: *const c_char) {
    if json.is_null() {
        return;
    }
    match serde_json::from_str(&unsafe { CStr::from_ptr(json) }.to_string_lossy()) {
        Ok(DrawEvent::Start) => super::send(Message::DrawStart),
        Ok(DrawEvent::Drawn { number, age }) => super::send(Message::Drawn { number, age }),
        Ok(DrawEvent::Shot { number, path }) => super::send(Message::Shot { number, path }),
        Err(e) => log::error!("Drawing sent an unknown event: {}", e),
    }
}

pub fn listen_to_drawing() {
    unsafe { draw_start(on_draw) }
}

/// Whether Left Shift draws, and whether there is a dictation for it
pub fn let_draw(is_on: bool, is_dictating: bool) {
    unsafe { draw_set(is_on, is_dictating) }
}

/// The dictation ends, and what is being drawn now belongs to it. Returns the number of its picture.
pub async fn finish_drawing() -> Option<u32> {
    let number = tokio::task::spawn_blocking(|| unsafe { draw_finish() }).await.unwrap_or(0);
    u32::try_from(number).ok().filter(|number| *number > 0)
}

/// The microphone of the system as loud as it can be, and back
pub fn raise_microphone(is_raised: bool) {
    unsafe { dictation_raise_microphone(is_raised) }
}

/// The microphone of a closed MacBook is off.
pub fn is_lid_closed() -> bool {
    unsafe { dictation_is_lid_closed() }
}

pub fn user_name() -> Option<String> {
    take(unsafe { dictation_user_name() }).filter(|name| !name.trim().is_empty())
}

pub fn computer_name() -> Option<String> {
    take(unsafe { dictation_computer_name() }).filter(|name| !name.trim().is_empty())
}

pub fn may_take_pictures(ask: bool) -> bool {
    unsafe { draw_is_allowed(ask) }
}

pub fn is_shift_down() -> bool {
    unsafe { dictation_is_shift_down() }
}

/// Command, Option, Control or Shift
pub fn are_modifiers_down() -> bool {
    unsafe { dictation_are_modifiers_down() }
}

/// As Swift numbers them
#[derive(Debug, Clone, Copy)]
pub enum Effect {
    Start = 0,
    End = 1,
    /// No text comes, because nothing was heard
    Empty = 2,
}

pub fn play_effect(settings: &Settings, effect: Effect) {
    if let Some(style) = settings.effects.name() {
        unsafe { dictation_effect(c_text(style).as_ptr(), effect as i32, settings.volume.clamp(0.0, 1.0)) }
    }
}

/// For a pause, after the start sound: what plays on in spite of it becomes mute. The restore counts for it too.
pub fn mute_what_plays_on(delay: f64) {
    unsafe { dictation_mute_rest(delay) }
}

/// A restore before the end of `delay` seconds takes it back.
pub fn quiet_other_sound(wanted: OtherSound, delay: f64) {
    match wanted {
        OtherSound::Keep => {}
        OtherSound::Pause => unsafe { dictation_pause_media(true, delay) },
        OtherSound::Muffle => unsafe { dictation_muffle(true, delay) },
        OtherSound::Lower => unsafe { dictation_other_sound(0.3, delay) },
        OtherSound::Mute => unsafe { dictation_other_sound(0.0, delay) },
    }
}

pub fn restore_other_sound() {
    unsafe {
        dictation_other_sound(-1.0, 0.0);
        dictation_pause_media(false, 0.0);
        dictation_muffle(false, 0.0);
    }
}

/// Before the program ends. Main thread only.
pub fn restore_other_sound_now() {
    unsafe { dictation_restore_sound_now() }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Program {
    pub id: String,
    pub name: String,
}

/// Reads folders, so not on a thread that must not wait.
pub fn programs() -> Vec<Program> {
    take(unsafe { dictation_programs() }).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
}

/// Those that open a Markdown file, the usual one first
pub fn markdown_programs() -> Vec<Program> {
    take(unsafe { dictation_markdown_programs() }).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
}

/// A PNG in base64
pub fn program_icon(id: &str) -> Option<String> {
    take(unsafe { dictation_program_icon(c_text(id).as_ptr()) })
}

/// Those that are in no dictionary of macOS. None, if it does not answer, or has no dictionary for the language of the
/// `text` where they stand.
pub async fn unknown_words(words: &[String], text: &str) -> Vec<String> {
    let Some(json) = serde_json::to_string(words).ok().filter(|_| !words.is_empty()) else { return Vec::new() };
    let text = c_text(text);
    let ask = move || take(unsafe { dictation_unknown_words(c_text(&json).as_ptr(), text.as_ptr()) }).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
    tokio::task::spawn_blocking(ask).await.unwrap_or_default()
}

/// Which of these shortcuts macOS does not give to Tandem. Waits for the main thread, so it must not be called there.
pub fn refused_keys(shortcuts: &[String]) -> Vec<Refused> {
    let ask = |json: String| take(unsafe { dictation_refused_keys(c_text(&json).as_ptr()) });
    serde_json::to_string(shortcuts).ok().and_then(ask).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
}

/// Replaces all shortcuts of dictation.
pub fn listen_to_keys(shortcuts: &[Shortcut]) {
    if let Ok(json) = serde_json::to_string(shortcuts) {
        unsafe { dictation_keys(c_text(&json).as_ptr(), on_key) }
    }
}

/// On the main thread
extern "C" fn on_key(name: *const c_char, event: i32) {
    if !name.is_null() {
        let name = unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned();
        let event = match event {
            0 => KeyEvent::Up,
            1 => KeyEvent::Down,
            _ => KeyEvent::Mixed,
        };
        super::send(Message::Key { name, event, at: std::time::Instant::now() });
    }
}
