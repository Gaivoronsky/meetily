//! Offers to record a call when another program starts using the microphone.
//!
//! macOS tells which programs use the microphone. No sound is read, and no permission is needed.
//! The same idea is used by other note takers. macOS 14.2 or later.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

mod apps;
#[cfg(target_os = "macos")]
mod card;
pub mod commands;
mod detector;
#[cfg(target_os = "macos")]
mod macos;
mod settings;

#[cfg(target_os = "macos")]
pub use macos::{look_now, remind, start};

#[cfg(not(target_os = "macos"))]
pub fn start(_app: &tauri::AppHandle) {}

#[cfg(not(target_os = "macos"))]
pub fn look_now() {}

pub fn is_supported() -> bool {
    #[cfg(target_os = "macos")]
    return macos::is_supported();
    #[cfg(not(target_os = "macos"))]
    false
}

static START_FAILURE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// A recording did not start: the card tells why, if the recording was requested there.
pub fn report_start_failure(reason: &str) {
    *START_FAILURE.lock().unwrap_or_else(|e| e.into_inner()) = Some(reason.to_string());
}

fn take_start_failure() -> Option<String> {
    START_FAILURE.lock().unwrap_or_else(|e| e.into_inner()).take()
}

static START_CANCELLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The user has cancelled the start in the recording window: the card has nothing to tell.
pub fn report_start_cancelled() {
    START_CANCELLED.store(true, std::sync::atomic::Ordering::SeqCst);
}

fn take_start_cancel() -> bool {
    START_CANCELLED.swap(false, std::sync::atomic::Ordering::SeqCst)
}

/// Argument of a start at login: the main window stays hidden.
pub const BACKGROUND_FLAG: &str = "--background";
