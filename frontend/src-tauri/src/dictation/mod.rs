//! Dictation into other programs. macOS only. Design: docs/DICTATION.md

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

mod capture;
pub mod commands;
#[cfg(target_os = "macos")]
mod controller;
mod history;
mod key;
#[cfg(target_os = "macos")]
mod macos;
mod modes;
mod pictures;
#[cfg(target_os = "macos")]
mod process;
mod prompt;
mod settings;
mod speech;
mod store;
mod text;
mod vocabulary;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::OnceLock;
use tokio::sync::mpsc::UnboundedSender;

#[cfg(target_os = "macos")]
pub use controller::start;

#[cfg(not(target_os = "macos"))]
pub fn start(_app: &tauri::AppHandle) {}

/// What the controller has to know
pub enum Message {
    Key { name: String, event: KeyEvent, at: std::time::Instant },
    Toggle,
    /// Nothing if a dictation runs already
    Start,
    Stop,
    /// The device has gone. What was said until then is still good.
    MicrophoneLost(u64),
    Cancel,
    Dismiss,
    /// Left Shift was tapped twice
    DrawStart,
    /// Something was drawn, and the user began it `age` seconds ago. Its picture follows.
    Drawn { number: u32, age: f64 },
    /// The picture, or nothing if it failed
    Shot { number: u32, path: Option<std::path::PathBuf> },
    /// The card of Claude Code has appeared or is gone
    Card(bool),
    /// Speak an answer to this request of Claude Code
    Answer(u64),
    /// Write down what is said in a file, into the history
    File(std::path::PathBuf),
    ChooseMode(String),
    /// Files have changed
    Reload,
    /// The settings wait for new keys
    PauseShortcuts(bool),
    Done(Outcome),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEvent {
    Down,
    Up,
    /// Another key was added to a lone modifier
    Mixed,
}

/// How a dictation ended
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Inserted,
    /// Pasted, but the program does not tell whether it has a text field
    MaybeInserted { is_copied: bool },
    /// The text could not be inserted
    Copied { needs_permission: bool },
    /// The user has gone to another program in the middle of it
    Interrupted,
    NoSpeech,
    Failed(String),
    /// The text of a file is in the history
    FileWritten(String),
}

static CONTROLLER: OnceLock<UnboundedSender<Message>> = OnceLock::new();
static LISTENING: AtomicBool = AtomicBool::new(false);
/// Dictations that are being written. The window shows them.
static PROCESSING: AtomicUsize = AtomicUsize::new(0);
/// Files, and dictations that are written again. They need the model, but nobody waits at the window.
static IN_BACKGROUND: AtomicUsize = AtomicUsize::new(0);

pub fn send(message: Message) {
    if let Some(controller) = CONTROLLER.get() {
        let _ = controller.send(message);
    }
}

/// The volume of the computer as it was before a dictation. Call it on the main thread before the app ends.
pub fn restore_sound() {
    #[cfg(target_os = "macos")]
    macos::restore_other_sound_now();
}

/// Whether the user lets links control dictation. Not if the settings cannot be read.
pub fn allows_links<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    use tauri::Manager;
    let settings = app.path().app_data_dir().ok().and_then(|dir| settings::Settings::load(&dir).ok());
    settings.is_some_and(|settings| settings.allow_links)
}

/// ID, name and whether it is the active one. `None` where there is no dictation.
pub fn modes_for_menu<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Option<Vec<(String, String, bool)>> {
    use tauri::Manager;
    if !cfg!(target_os = "macos") {
        return None;
    }
    let modes = modes::Modes::load(&app.path().app_data_dir().ok()?).ok()?;
    let active = modes.active().id.clone();
    Some(modes.modes.into_iter().map(|mode| (mode.id.clone(), mode.name, mode.id == active)).collect())
}

/// The microphone belongs to a dictation. Called from audio callbacks.
pub fn is_listening() -> bool {
    LISTENING.load(Ordering::Relaxed)
}

/// The transcription model is needed now or soon.
pub fn is_busy() -> bool {
    is_listening() || PROCESSING.load(Ordering::Relaxed) + IN_BACKGROUND.load(Ordering::Relaxed) > 0
}
