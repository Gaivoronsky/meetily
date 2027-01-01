//! Asks macOS to show the notifications. Swift part: recording-window/Notices.swift

use super::settings::Settings;
use std::ffi::{c_char, c_void, CString};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Once, OnceLock};
use tauri::AppHandle;
use tokio::sync::oneshot;

type Answer = extern "C" fn(question: *mut c_void, answer: i32);

extern "C" {
    fn notices_start(clicked: extern "C" fn());
    fn notices_access(ask: bool, question: *mut c_void, answer: Answer);
    fn notices_show_recording(title: *const c_char, message: *const c_char, question: *mut c_void, answer: Answer);
    fn notices_take_back_recording();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    NotAsked,
    Allowed,
    /// Also if only the banners are off
    Denied,
}

static APP: OnceLock<AppHandle> = OnceLock::new();

/// Call it on the main thread, and early: macOS can have started the app with a click on a notification.
pub fn start(app: &AppHandle) {
    let _ = APP.set(app.clone());
    unsafe { notices_start(clicked) };
    // The switch can be older than the question of macOS. When a recording starts it would come in the middle of a call
    tauri::async_runtime::spawn(async {
        if Settings::load().is_ok_and(|settings| settings.is_on()) {
            access(true).await;
        }
    });
}

/// The page goes to a new recording and to its meeting by itself, so the window shows them as soon as it is open.
extern "C" fn clicked() {
    if let Some(app) = APP.get() {
        // Not in the callback of macOS, which waits for it
        tauri::async_runtime::spawn(async move { crate::tray::focus_main_window(app) });
    }
}

/// Swift answers exactly once, on a thread of its own. Nothing is blocked until then, because that can be the answer of the user.
fn ask(call: impl FnOnce(*mut c_void, Answer)) -> oneshot::Receiver<i32> {
    extern "C" fn answered(question: *mut c_void, answer: i32) {
        let question = unsafe { Box::from_raw(question.cast::<oneshot::Sender<i32>>()) };
        let _ = question.send(answer);
    }
    let (question, answer) = oneshot::channel();
    call(Box::into_raw(Box::new(question)).cast(), answered);
    answer
}

/// With `wants_question` macOS asks the user the first time, and this waits for the answer.
pub async fn access(wants_question: bool) -> Access {
    match ask(|question, answer| unsafe { notices_access(wants_question, question, answer) }).await {
        Ok(0) => Access::NotAsked,
        Ok(1) => Access::Allowed,
        _ => Access::Denied,
    }
}

/// The last thing that was to be told. macOS answers in its own time, and the start must not come after the end.
static LAST: AtomicU64 = AtomicU64::new(0);

pub fn show(title: &'static str, message: String) {
    let number = LAST.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn(async move {
        let access = access(false).await;
        if LAST.load(Ordering::SeqCst) != number {
            return;
        }
        // Without banners it still gets into the list of macOS
        let is_taken = is_taken(title, &message).await;
        if access != Access::Allowed || !is_taken {
            static TOLD: Once = Once::new();
            TOLD.call_once(|| log::warn!("macOS does not show the notifications about recordings. Access: {access:?}"));
        }
    });
}

async fn is_taken(title: &str, message: &str) -> bool {
    let answer = {
        // A zero would end the text
        let [title, message] = [title, message].map(|text| CString::new(text.replace('\0', "")).unwrap_or_default());
        ask(|question, answer| unsafe { notices_show_recording(title.as_ptr(), message.as_ptr(), question, answer) })
    };
    answer.await == Ok(1)
}

pub fn take_back() {
    LAST.fetch_add(1, Ordering::SeqCst);
    unsafe { notices_take_back_recording() };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test is no app, so macOS neither asks nor shows anything.
    #[tokio::test]
    async fn swift_answers_every_question() {
        assert_eq!((access(false).await, access(true).await), (Access::NotAsked, Access::NotAsked));
        assert!(!is_taken("Recording started", "a\0b").await);
        take_back();
    }
}
