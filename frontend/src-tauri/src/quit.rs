//! Quitting does not lose the end of a meeting: Tandem asks while it records, and waits while a meeting is saved
//! or a recording is discarded.
//!
//! The menu bar comes here through `RunEvent::ExitRequested`. Command-Q, the Dock and the end of the session of macOS
//! do not: recording-window/Quit.swift asks for them. If the app ends in another way, `keep_for_recovery` in
//! audio/recording_commands.rs is the last chance.

use crate::audio::awake::Awake;
use crate::audio::recording_commands::{self, Recording};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

/// The interface has saved a meeting long before this. If it has not, nobody has to wait any more.
const SAVING_LIMIT: Duration = Duration::from_secs(90);
/// The page still writes small things after a meeting is saved
const LAST_WORDS: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Quit,
    Ask,
    /// Asked already, or the app ends when the meeting is saved
    Wait,
}

struct Quitting {
    /// Since when the interface saves the meeting of a recording that has ended, or a discarded one is put away
    saving_since: Option<Instant>,
    is_asking: bool,
    is_wanted: bool,
}

static QUITTING: Mutex<Quitting> = Mutex::new(Quitting::new());

fn quitting() -> MutexGuard<'static, Quitting> {
    QUITTING.lock().unwrap_or_else(|e| e.into_inner())
}

impl Quitting {
    const fn new() -> Self {
        Self { saving_since: None, is_asking: false, is_wanted: false }
    }

    fn is_saving(&self, now: Instant) -> bool {
        self.saving_since.is_some_and(|since| now - since < SAVING_LIMIT)
    }

    fn request(&mut self, now: Instant, recording: Recording) -> Answer {
        let is_saving = self.is_saving(now);
        match recording {
            Recording::Running if self.is_asking => Answer::Wait,
            Recording::Running => {
                self.is_asking = true;
                Answer::Ask
            }
            Recording::Ending => self.wait(),
            Recording::None if is_saving => self.wait(),
            Recording::None => Answer::Quit,
        }
    }

    fn wait(&mut self) -> Answer {
        self.is_wanted = true;
        Answer::Wait
    }

    /// Whether the app ends now. After a failure the user has to see it.
    fn saved(&mut self, is_saved: bool) -> bool {
        self.saving_since = None;
        std::mem::take(&mut self.is_wanted) && is_saved
    }

    /// Whether the app ends now. A recording that has started meanwhile has forgotten the discarded one.
    fn discarded(&mut self, since: Instant) -> bool {
        self.saving_since == Some(since) && self.saved(true)
    }
}

/// Whether the app can end at once. Otherwise it ends by itself later, unless the user wants to go on recording.
pub fn may_quit<R: Runtime>(app: &AppHandle<R>) -> bool {
    let answer = quitting().request(Instant::now(), recording_commands::recording());
    let app = app.clone();
    match answer {
        Answer::Quit => return true,
        Answer::Ask => ask(app),
        // The page shows how the saving goes
        Answer::Wait => {
            tauri::async_runtime::spawn(async move { crate::tray::focus_main_window(&app) });
        }
    }
    false
}

/// Whether nothing is being recorded or saved. The new Tandem of a restart waits only for a moment.
pub fn is_free() -> bool {
    recording_commands::recording() == Recording::None && !quitting().is_saving(Instant::now())
}

/// Not on the thread that has asked: it is the main thread, and macOS waits for it.
fn ask<R: Runtime>(app: AppHandle<R>) {
    log::info!("Asking whether to quit during a recording");
    tauri::async_runtime::spawn(async move {
        crate::tray::focus_main_window(&app);
        let mut question = app
            .dialog()
            .message("Tandem can stop the recording, save the meeting and quit then.")
            .title("A meeting is being recorded")
            .buttons(MessageDialogButtons::OkCancelCustom("Save and Quit".into(), "Keep Recording".into()));
        // Without a window macOS itself shows the question, and it stays on the screen if Tandem ends meanwhile
        if let Some(window) = app.get_webview_window("main") {
            question = question.parent(&window);
        }
        question.show(move |is_confirmed| {
            quitting().is_asking = false;
            if !is_confirmed {
                return;
            }
            quitting().is_wanted = true;
            match recording_commands::recording() {
                Recording::Running => crate::tray::stop_recording(&app),
                // It has ended while the question was open
                _ => app.exit(0),
            }
        });
    });
}

/// A new recording has nothing to do with what was wanted before.
pub fn recording_started() {
    *quitting() = Quitting::new();
}

/// The recording has ended, and the interface makes a meeting of it. Or it goes to the Trash.
pub fn saving_started() -> Instant {
    let now = Instant::now();
    quitting().saving_since = Some(now);
    // The page waits with timers, and only then it begins the work after a recording, which has an `Awake` of its own.
    // This one can last longer than the saving, which `is_free` knows.
    tauri::async_runtime::spawn(async {
        let _awake = Awake::while_waiting("Saving a meeting");
        tokio::time::sleep(SAVING_LIMIT).await;
    });
    now
}

/// The interface is ready with the meeting, or could not save it.
pub fn saving_ended<R: Runtime>(app: &AppHandle<R>, is_saved: bool) {
    let ends = quitting().saved(is_saved);
    if ends {
        end(app);
    }
}

/// The files of the discarded recording are put away. `since` is from `saving_started`.
pub fn discarding_ended<R: Runtime>(app: &AppHandle<R>, since: Instant) {
    let ends = quitting().discarded(since);
    if ends {
        end(app);
    }
}

/// Something went wrong, and the user has to see it before the app ends.
pub fn stay_open() {
    quitting().is_wanted = false;
}

fn end<R: Runtime>(app: &AppHandle<R>) {
    log::info!("Nothing of the recording is open any more, quitting now");
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(LAST_WORDS).await;
        app.exit(0);
    });
}

/// Call it on the main thread, when the app runs.
#[cfg(target_os = "macos")]
pub fn start(app: &AppHandle) {
    static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();
    extern "C" {
        fn quit_ask_first(may_quit: extern "C" fn() -> bool) -> bool;
    }
    extern "C" fn answer() -> bool {
        APP.get().is_none_or(may_quit)
    }
    if APP.set(app.clone()).is_ok() && !unsafe { quit_ask_first(answer) } {
        log::error!("Command-Q will not ask during a recording");
    }
}

#[cfg(not(target_os = "macos"))]
pub fn start(_app: &AppHandle) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_recording_is_asked_about_once() {
        let (mut quitting, now) = (Quitting::new(), Instant::now());
        assert_eq!(quitting.request(now, Recording::None), Answer::Quit);
        assert_eq!(quitting.request(now, Recording::Running), Answer::Ask);
        assert_eq!(quitting.request(now, Recording::Running), Answer::Wait);
        // The user goes on recording, and the meeting is saved much later
        quitting.is_asking = false;
        assert!(!quitting.saved(true));
        assert_eq!(quitting.request(now, Recording::Running), Answer::Ask);
    }

    #[test]
    fn the_app_ends_when_the_meeting_is_saved() {
        let (mut quitting, now) = (Quitting::new(), Instant::now());
        // The transcription goes on after the stop, then the interface saves
        assert_eq!(quitting.request(now, Recording::Ending), Answer::Wait);
        quitting.saving_since = Some(now);
        assert_eq!(quitting.request(now, Recording::None), Answer::Wait);
        assert!(quitting.saved(true));
        assert_eq!(quitting.request(now, Recording::None), Answer::Quit);
        assert!(!quitting.saved(true));
    }

    #[test]
    fn what_the_user_has_to_see_keeps_the_app_open() {
        assert_eq!(quitting().request(Instant::now(), Recording::Ending), Answer::Wait);
        // The sound was not saved, but the meeting is
        stay_open();
        assert!(!quitting().saved(true));
    }

    #[test]
    fn a_discarded_recording_is_put_away_first() {
        let (mut quitting, now) = (Quitting::new(), Instant::now());
        assert_eq!(quitting.request(now, Recording::Ending), Answer::Wait);
        quitting.saving_since = Some(now);
        assert!(quitting.discarded(now));
        // The next recording has started and ended before that, and its meeting is still being saved
        let later = now + Duration::from_secs(1);
        quitting.saving_since = Some(later);
        assert_eq!(quitting.request(later, Recording::None), Answer::Wait);
        assert!(!quitting.discarded(now));
        assert_eq!(quitting.request(later, Recording::None), Answer::Wait);
        assert!(quitting.saved(true));
    }

    #[test]
    fn a_failure_keeps_the_app_open_but_not_for_ever() {
        let (mut quitting, now) = (Quitting::new(), Instant::now());
        quitting.saving_since = Some(now);
        assert_eq!(quitting.request(now, Recording::None), Answer::Wait);
        assert!(!quitting.saved(false));
        assert_eq!(quitting.request(now, Recording::None), Answer::Quit);
        // The page never answers
        quitting.saving_since = Some(now);
        assert_eq!(quitting.request(now + SAVING_LIMIT, Recording::None), Answer::Quit);
    }
}
