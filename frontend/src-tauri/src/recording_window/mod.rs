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
mod protocol;
mod settings;
mod state;

use std::sync::OnceLock;
use tokio::sync::mpsc::UnboundedSender;

#[cfg(target_os = "macos")]
pub use controller::start;

#[cfg(not(target_os = "macos"))]
pub fn start(_app: &tauri::AppHandle) {}

/// What the controller has to know
enum Message {
    Recording(state::Event),
    /// The audio system reported a problem. Most of them do not end the recording.
    AudioError(String),
    Transcript { sequence_id: u64, text: String },
    Settings(settings::Settings),
    PauseShortcut(bool),
    Request(protocol::Request),
}

static CONTROLLER: OnceLock<UnboundedSender<Message>> = OnceLock::new();

/// Never waits: senders are the main thread and threads that hold locks of the recording.
fn send(message: Message) {
    if let Some(controller) = CONTROLLER.get() {
        let _ = controller.send(message);
    }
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
