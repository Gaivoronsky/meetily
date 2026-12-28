//! The parts of dictation in Swift: recording-window/OtherApp.swift and DictationKeys.swift.

use super::settings::Settings;
use super::{KeyEvent, Message};
use super::modes::OtherSound;
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, CStr, CString};

extern "C" {
    fn dictation_free(text: *mut c_char);
    fn dictation_is_trusted(ask: bool) -> bool;
    fn dictation_target() -> *mut c_char;
    fn dictation_copied_text() -> *mut c_char;
    fn dictation_copy(text: *const c_char, is_transient: bool);
    fn dictation_paste(text: *const c_char, keeps_clipboard: bool, is_transient: bool, presses_return: bool);
    fn dictation_keys(json: *const c_char, on_key: extern "C" fn(*const c_char, i32));
    fn dictation_effect(style: *const c_char, is_start: bool, volume: f32);
    fn dictation_other_sound(part: f32, delay: f64);
    fn dictation_restore_sound_now();
    fn dictation_pause_media(is_paused: bool, delay: f64);
    fn dictation_is_shift_down() -> bool;
    fn dictation_programs() -> *mut c_char;
    fn dictation_program_icon(id: *const c_char) -> *mut c_char;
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
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub field: Field,
    pub url: Option<String>,
    pub selected_text: Option<String>,
    pub text_before: Option<String>,
}

/// A shortcut and the name that comes back when it is pressed
#[derive(Serialize)]
pub struct Shortcut<'a> {
    pub name: &'a str,
    pub keys: &'a str,
}

fn take(text: *mut c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    let owned = unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned();
    unsafe { dictation_free(text) };
    Some(owned)
}

fn c_text(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

pub fn is_trusted(ask: bool) -> bool {
    unsafe { dictation_is_trusted(ask) }
}

/// Other programs answer slowly, so not on a thread that must not wait.
pub async fn target() -> Target {
    let read = || take(unsafe { dictation_target() }).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
    tokio::task::spawn_blocking(read).await.unwrap_or_default()
}

pub fn copied_text() -> Option<String> {
    take(unsafe { dictation_copied_text() })
}

pub fn copy(text: &str, is_transient: bool) {
    unsafe { dictation_copy(c_text(text).as_ptr(), is_transient) }
}

pub fn paste(text: &str, keeps_clipboard: bool, is_transient: bool, presses_return: bool) {
    unsafe { dictation_paste(c_text(text).as_ptr(), keeps_clipboard, is_transient, presses_return) }
}

pub fn is_shift_down() -> bool {
    unsafe { dictation_is_shift_down() }
}

pub fn play_effect(settings: &Settings, is_start: bool) {
    if let Some(style) = settings.effects.name() {
        unsafe { dictation_effect(c_text(style).as_ptr(), is_start, settings.volume.clamp(0.0, 1.0)) }
    }
}

/// A restore before the end of `delay` seconds takes it back.
pub fn quiet_other_sound(wanted: OtherSound, delay: f64) {
    match wanted {
        OtherSound::Keep => {}
        OtherSound::Pause => unsafe { dictation_pause_media(true, delay) },
        OtherSound::Lower => unsafe { dictation_other_sound(0.3, delay) },
        OtherSound::Mute => unsafe { dictation_other_sound(0.0, delay) },
    }
}

pub fn restore_other_sound() {
    unsafe {
        dictation_other_sound(-1.0, 0.0);
        dictation_pause_media(false, 0.0);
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

/// A PNG in base64
pub fn program_icon(id: &str) -> Option<String> {
    take(unsafe { dictation_program_icon(c_text(id).as_ptr()) })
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
