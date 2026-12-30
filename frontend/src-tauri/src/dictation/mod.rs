//! Dictation into other programs. macOS only. Design: docs/DICTATION.md

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

pub(crate) mod ahead;
mod around;
pub(crate) mod by_claude;
pub(crate) mod capture;
mod categories;
pub mod cli;
pub(crate) mod cloud;
pub mod commands;
#[cfg(target_os = "macos")]
mod controller;
#[cfg(target_os = "macos")]
mod gate;
mod history;
pub mod import;
mod key;
pub mod live;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
mod microphones;
pub mod mode_file;
mod modes;
mod pictures;
#[cfg(target_os = "macos")]
mod process;
mod progress;
mod prompt;
mod rows;
pub mod script;
mod segments;
pub(crate) mod settings;
pub(crate) mod speech;
#[cfg(target_os = "macos")]
mod stream;
pub(crate) mod store;
pub(crate) mod text;
mod vocabulary;

use crate::audio::transcription::engine::Missing;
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
    /// The device has gone
    MicrophoneLost(u64),
    /// The user has chosen another one
    MicrophoneChosen,
    /// One that needed its time hears something now, and can take over, unless it is `unwanted` meanwhile
    MicrophoneReady { capture: capture::Capture, is_default: bool, unwanted: tokio_util::sync::CancellationToken },
    Cancel,
    Dismiss,
    /// The text that the window shows
    CopyText,
    /// Left Shift was tapped twice
    DrawStart,
    /// Something was drawn, and the user began it `age` seconds ago. Its picture follows.
    Drawn { number: u32, age: f64 },
    /// The picture, or nothing if it failed
    Shot { number: u32, path: Option<std::path::PathBuf> },
    /// A card that can be answered has appeared or is gone
    Card(bool),
    /// Speak an answer to this request of Claude Code
    Answer(u64),
    /// Write down what is said in a file, into the history
    File(std::path::PathBuf),
    ChooseMode(String),
    /// The keys that were held for the choice of a mode are up
    ModeKeysUp,
    /// The list of modes for the pill, which shows them only while nothing runs
    ShowModes,
    /// Esc in the list of modes
    StopChoosing,
    /// A click on the wave or the words, in a dictation whose mode has its own choice. It counts only for this one.
    LiveText(bool),
    /// Files have changed
    Reload,
    /// The settings wait for new keys
    PauseShortcuts(bool),
    /// `SLOW` has changed
    Slow,
    /// How much of the dictation that is being written is done, in percent
    Progress(Option<u8>),
    /// Nothing can write a dictation with this voice model of a mode, or something can again. `download_mb`: see
    /// `speech::offered_download`
    NoModel { voice_model: Option<String>, missing: Option<Missing>, download_mb: Option<u32> },
    /// The user wants the usual voice model
    Download,
    /// The sound of a dictation is only in this folder, or nowhere. The user has to know it.
    SoundElsewhere(Option<std::path::PathBuf>),
    /// How it ended, and the text
    Done(Outcome, String),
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
    /// The text is there, but something is missing: Return was not pressed, or a picture is not there
    Incomplete(&'static str),
    /// Something was drawn and nothing said, and the picture could not be inserted
    OnlyPictures,
    /// With the reason that is most likely
    NoSpeech(&'static str),
    Failed(String),
    /// There is nothing to transcribe with. The sound is in the history.
    NoModel(Missing),
    /// The text of a file is in the history
    FileWritten(String),
    /// A link has asked for it, and the new text is in the history
    WrittenAgain,
}

/// 16-bit WAV, 16 kHz mono
fn wav(samples: &[f32]) -> Vec<u8> {
    let mut wav = wav_header(capture::SAMPLE_RATE, samples.len() as u32 * 2).to_vec();
    wav.reserve(samples.len() * 2);
    samples.iter().for_each(|sample| wav.extend_from_slice(&to_i16(*sample).to_le_bytes()));
    wav
}

fn to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
}

/// `size` is the number of bytes after it
fn wav_header(rate: u32, size: u32) -> [u8; 44] {
    let mut header = [0; 44];
    let fields: [&[u8]; 13] = [
        b"RIFF", &(36 + size).to_le_bytes(), b"WAVE", b"fmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes(),
        &rate.to_le_bytes(), &(rate * 2).to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &size.to_le_bytes(),
    ];
    header.copy_from_slice(&fields.concat());
    header
}

/// Beginnings of the bundle identifiers of terminals, in small letters
const TERMINALS: &[&str] = &[
    "com.apple.terminal", "com.googlecode.iterm2", "dev.warp", "com.mitchellh.ghostty", "net.kovidgoyal.kitty",
    "org.alacritty", "io.alacritty", "com.github.wez", "co.zeit.hyper", "org.tabby", "com.termius", "com.raphaelamorim.rio",
    "dev.commandline.waveterm", "com.panic.prompt", "com.vandyke.securecrt", "com.cmuxterm", "com.emtec.zoc", "org.electerm",
    "com.raphaelamorim.canario", "com.calyx.terminal", "dev.archipelago", "fun.tw93.kaku", "sh.kero", "io.appmakes.otty", "com.oxideterm", "com.superlogical.rex",
    "so.stencil.tern", "io.vlinx.vlxterm", "be.zenjoy.zentty", "com.netsarang", "com.kkterm", "app.crynta.terax", "com.nodeterm", "com.supaterm", "app.supabit.supacode",
    "dev.herdr", "com.dirijor.diri", "com.nashaofu.shell360", "com.shellrs", "com.lollipopkit.toolbox",
];

static CONTROLLER: OnceLock<UnboundedSender<Message>> = OnceLock::new();
static LISTENING: AtomicBool = AtomicBool::new(false);
/// Dictations that are being written. The window shows them.
static PROCESSING: AtomicUsize = AtomicUsize::new(0);
/// Files, and dictations that are written again. They need the model, but nobody waits at the window.
static IN_BACKGROUND: AtomicUsize = AtomicUsize::new(0);

/// A company that has not answered for a while. The window says so.
static SLOW: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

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

/// `None` if they cannot be read
fn stored_settings<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Option<settings::Settings> {
    use tauri::Manager;
    settings::Settings::load(&app.path().app_data_dir().ok()?).ok()
}

/// Whether the user lets links control dictation. Not if the settings cannot be read: the answer could not be kept then.
pub fn links<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> settings::Links {
    stored_settings(app).map_or(settings::Links::Refused, |settings| settings.links())
}

/// Microphones that are not offered anywhere
pub fn hidden_microphones<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Vec<String> {
    stored_settings(app).map(|settings| settings.hidden_microphones).unwrap_or_default()
}

/// The microphone for a meeting if the user has chosen none: by the same stars as for a dictation, and not the one of a
/// closed Mac. `None`: the one of the system. `gone` is a device that was just disconnected and may still be listed.
pub fn preferred_microphone<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    of_system: Option<&str>,
    gone: Option<&str>,
) -> Option<String> {
    let settings = stored_settings(app).filter(|_| cfg!(target_os = "macos"))?;
    #[cfg(target_os = "macos")]
    let is_closed = macos::is_lid_closed();
    #[cfg(not(target_os = "macos"))]
    let is_closed = false;
    // Listing the devices takes time, and most people have no stars
    if !is_closed && settings.starred_microphones.is_empty() && settings.hidden_microphones.is_empty() {
        return None;
    }
    let mut there = crate::audio::devices::microphones();
    there.retain(|microphone| Some(microphone.name.as_str()) != gone);
    let choice = microphones::choose(&there, None, of_system, &settings, is_closed)?;
    (!choice.is_default).then_some(choice.name)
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
