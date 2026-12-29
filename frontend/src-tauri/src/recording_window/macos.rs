//! The window itself is written in Swift: recording-window/, compiled by build/recording_window.rs.

use super::levels::BARS;
use super::protocol::View;
use super::Message;
use std::ffi::{c_char, CStr, CString};

extern "C" {
    fn recording_window_start(on_event: extern "C" fn(*const c_char));
    fn recording_window_update(json: *const c_char);
    fn recording_window_levels(peaks: *const f32, count: i32);
    fn recording_window_text(text: *const c_char);
    fn recording_window_is_motion_reduced() -> bool;
}

/// Swift calls this on the main thread.
extern "C" fn on_event(json: *const c_char) {
    if json.is_null() {
        return;
    }
    // Valid until this function returns
    let json = unsafe { CStr::from_ptr(json) }.to_string_lossy();
    match serde_json::from_str(&json) {
        Ok(request) => super::send(Message::Request(request)),
        Err(e) => log::error!("The recording window sent an unknown event: {}", e),
    }
}

/// Call it on the main thread, before the other functions.
pub fn start() {
    unsafe { recording_window_start(on_event) };
}

pub fn update(view: &View) {
    match serde_json::to_string(view) {
        Ok(json) => with_c_string(&json, |json| unsafe { recording_window_update(json) }),
        Err(e) => log::error!("Failed to describe the recording window: {}", e),
    }
}

pub fn show_levels(bars: &[f32; BARS]) {
    unsafe { recording_window_levels(bars.as_ptr(), BARS as i32) };
}

pub fn show_text(text: &str) {
    with_c_string(text, |text| unsafe { recording_window_text(text) });
}

/// "Reduce motion" in the settings of macOS
pub fn is_motion_reduced() -> bool {
    unsafe { recording_window_is_motion_reduced() }
}

fn with_c_string(text: &str, action: impl FnOnce(*const c_char)) {
    // A zero would end the string
    let text = CString::new(text.replace('\0', "")).unwrap_or_default();
    action(text.as_ptr());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_is_linked() {
        let state = CString::new("{}").unwrap();
        unsafe { recording_window_update(state.as_ptr()) };
    }

    #[test]
    fn text_with_a_zero_is_not_cut() {
        with_c_string("a\0b", |text| assert_eq!(unsafe { CStr::from_ptr(text) }.to_str(), Ok("ab")));
    }
}
