//! The small window over all programs that shows and controls a recording. macOS only.
//! Design and contract: docs/RECORDING_WINDOW.md

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

pub mod commands;
#[cfg(target_os = "macos")]
mod controller;
pub(crate) mod levels;
#[cfg(target_os = "macos")]
mod macos;
mod phrases;
pub(crate) mod protocol;
mod settings;
pub(crate) mod state;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use tokio::sync::mpsc::UnboundedSender;

#[cfg(target_os = "macos")]
pub use controller::start;

#[cfg(not(target_os = "macos"))]
pub fn start(_app: &tauri::AppHandle) {}

/// What the controller has to know
enum Message {
    Recording(state::Event),
    /// See `time_goes_on`
    TimeGoesOn,
    /// The audio system reported a problem. Most of them do not end the recording.
    AudioError(String),
    Transcript { sequence_id: u64, text: String },
    Settings(settings::Settings),
    /// The user has written, changed or deleted one
    TemplatesChanged,
    PauseShortcut(bool),
    Request(protocol::Asked),
    /// `None` when the window is free again
    Dictation(Option<DictationView>),
    Offer(DictationOffer),
    /// What was said in the running dictation until now
    DictationText(String),
    /// What the language model has written until now
    DictationAnswer(String),
    /// The menu bar has shown long enough that something is done
    DoneShown,
    /// See `set_in_front`
    InFront(bool),
}

/// A dictation in the window. It covers a meeting that is recorded.
#[derive(Debug, Clone, PartialEq)]
pub struct DictationView {
    pub phase: state::Phase,
    pub title: Option<String>,
    pub message: Option<String>,
    /// `message` is the text of a dictation, and nothing has failed
    pub is_text: bool,
    /// The message says that a text is there
    pub is_done: bool,
    /// See `protocol::View`
    pub offers_models: bool,
    pub download_mb: Option<u32>,
    pub started: std::time::Instant,
    /// Ends the dictation, and its text is written
    pub shortcut: Option<String>,
    /// Works in every program
    pub cancel: Option<String>,
    pub modes: Vec<protocol::Template>,
    pub mode: String,
    /// The mode that is marked in the open list, while the keys for it are held
    pub choosing: Option<String>,
    /// See `protocol::View`, also for the next ones
    pub is_list_open: bool,
    pub place: Option<String>,
    pub captured: Vec<protocol::Captured>,
    pub progress: Option<u8>,
    /// The choice of its mode. `None`: the one of the settings
    pub live_text: Option<bool>,
}

/// What the large window offers without a recording, besides one
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DictationOffer {
    pub modes: Vec<protocol::Template>,
    pub mode: String,
    /// Starts a dictation
    pub shortcut: Option<String>,
}

static LIVE_TEXT: AtomicBool = AtomicBool::new(false);
static HIDDEN: AtomicBool = AtomicBool::new(false);
static MICROPHONE_SILENT: AtomicBool = AtomicBool::new(false);

/// The window shows words instead of the wave.
pub fn wants_live_text() -> bool {
    LIVE_TEXT.load(Ordering::Relaxed)
}

/// The choice of the settings, whatever the window can show now. Not if it cannot be read.
pub fn has_live_text<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    settings::load(app).is_ok_and(|settings| settings.choices.live_text)
}

/// The user wants no window: macOS tells the notices.
pub fn is_hidden() -> bool {
    HIDDEN.load(Ordering::Relaxed)
}

/// The microphone of the meeting that is recorded has sent nothing for a while. The page also gets
/// `recording-microphone-silent` when that changes.
fn is_microphone_silent() -> bool {
    MICROPHONE_SILENT.load(Ordering::Relaxed)
}

/// The main window is in front, on a page that shows a recording, or is not any more. This window makes room meanwhile.
pub fn set_in_front(on: bool) {
    send(Message::InFront(on));
}

/// The first sound after a pause has come, and the clock of the window goes on.
pub fn time_goes_on() {
    send(Message::TimeGoesOn);
}

/// Can be told as often as you like.
pub fn show_offer(offer: DictationOffer) {
    send(Message::Offer(offer));
}

pub fn show_dictation_text(text: String) {
    send(Message::DictationText(text));
}

/// Not for words of the voice: it is shown as the text that comes.
pub fn show_dictation_answer(text: String) {
    send(Message::DictationAnswer(text));
}

pub fn show_dictation(view: Option<DictationView>) {
    send(Message::Dictation(view));
}

static CONTROLLER: OnceLock<UnboundedSender<Message>> = OnceLock::new();

/// Never waits: senders are the main thread and threads that hold locks of the recording.
fn send(message: Message) {
    if let Some(controller) = CONTROLLER.get() {
        let _ = controller.send(message);
    }
}

/// The window offers the templates of summaries.
pub fn templates_changed() {
    send(Message::TemplatesChanged);
}

/// Call it before the interface is asked for a recording. The window and its shortcut do not need it.
pub fn report_start_request() {
    send(Message::Recording(state::Event::RequestedElsewhere));
}

/// The start of a recording has begun. It ends with a recording or with `report_start_failure`.
pub fn report_start() {
    send(Message::Recording(state::Event::Begun));
}

/// A recording did not start: the window tells why, if it waits for one.
pub fn report_start_failure(reason: &str) {
    // Another start was faster, and its recording runs
    if !reason.contains("already in progress") {
        let reason = crate::audio::recording_commands::start_error_text(reason);
        send(Message::Recording(state::Event::StartFailed(reason.to_string())));
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::audio::{recording_state::{AudioChunk, DeviceType}, RecordingState};

    #[test]
    fn the_window_hears_when_the_time_goes_on_after_a_pause() {
        let (sender, mut messages) = tokio::sync::mpsc::unbounded_channel();
        CONTROLLER.set(sender).unwrap_or_else(|_| panic!("No other test listens"));
        let mut hears = || std::iter::from_fn(|| messages.try_recv().ok()).any(|message| matches!(message, Message::TimeGoesOn));
        let recording = RecordingState::new();
        let (sender, _chunks) = tokio::sync::mpsc::unbounded_channel();
        recording.set_audio_sender(sender);
        recording.start_recording().unwrap();
        recording.pause_recording().unwrap();
        recording.resume_recording().unwrap();
        recording.send_audio_chunk(AudioChunk {
            data: vec![0.1; 480], sample_rate: 48000, timestamp: 0.0, chunk_id: 0, device_type: DeviceType::System, source: None, apart: None,
        }).unwrap();
        assert!(hears());
    }
}
