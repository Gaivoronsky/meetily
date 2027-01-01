//! Two notifications of the system about a recording: it has started, and it has ended. Off until the user switches them on
//! in Settings > Application > Notifications, and only with this switch macOS is asked whether they may be shown.

pub mod commands;
#[cfg(target_os = "macos")]
mod macos;
mod settings;

use settings::Settings;
use tauri::{AppHandle, Runtime};

#[cfg(target_os = "macos")]
pub use macos::start;

#[cfg(not(target_os = "macos"))]
pub fn start(_app: &AppHandle) {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Started,
    Ended,
}

impl Event {
    /// The title and the text. The system shows the name of the app itself. Only the page reminds the user to tell the
    /// others: there the reminder can be turned off.
    fn words(self, meeting: Option<String>) -> (&'static str, String) {
        let title = match self {
            Self::Started => "Recording started",
            Self::Ended => "Recording ended",
        };
        (title, meeting.filter(|name| !name.trim().is_empty() && !is_made_up(name)).unwrap_or_default())
    }
}

/// A recording without a name gets one from its time: "Meeting 31_12_26_09_30_00" from the page, or
/// "Meeting 2026-12-31_09-30-00". The system shows the time anyway.
fn is_made_up(name: &str) -> bool {
    let is_time = |rest: &str| rest.contains('_') && rest.chars().all(|c| c.is_ascii_digit() || matches!(c, '_' | '-'));
    name.strip_prefix("Meeting ").is_some_and(is_time)
}

pub fn recording_started<R: Runtime>(app: &AppHandle<R>, meeting: Option<String>) {
    tell(app, Event::Started, meeting);
}

/// Call it when the sound has ended. The meeting is saved later, so nothing is said about that.
pub fn recording_ended<R: Runtime>(app: &AppHandle<R>, meeting: Option<String>) {
    tell(app, Event::Ended, meeting);
}

/// Nothing is left of the recording, so the notification about its start goes too. Other systems cannot do that.
pub fn recording_discarded() {
    #[cfg(target_os = "macos")]
    macos::take_back();
}

/// The name of a meeting is private: it must not get into the log.
fn tell<R: Runtime>(app: &AppHandle<R>, event: Event, meeting: Option<String>) {
    match Settings::load() {
        Ok(settings) if settings.wants(event) => {}
        Ok(_) => return,
        Err(e) => return log::error!("The settings of the notifications are not readable: {e:#}"),
    }
    let (title, message) = event.words(meeting);
    show(app, title, message);
}

#[cfg(target_os = "macos")]
fn show<R: Runtime>(_app: &AppHandle<R>, title: &'static str, message: String) {
    macos::show(title, message);
}

#[cfg(not(target_os = "macos"))]
fn show<R: Runtime>(app: &AppHandle<R>, title: &'static str, message: String) {
    use tauri_plugin_notification::NotificationExt;
    let mut notification = app.notification().builder().title(title);
    if !message.is_empty() {
        notification = notification.body(message);
    }
    if let Err(e) = notification.show() {
        log::warn!("The system does not show a notification about a recording: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_says_what_has_happened_and_to_which_meeting() {
        let words = |event: Event, meeting: &str| {
            let (title, message) = event.words(Some(meeting.into()));
            format!("{title}|{message}")
        };
        assert_eq!(words(Event::Started, "Weekly sync"), "Recording started|Weekly sync");
        assert_eq!(words(Event::Ended, "Weekly sync"), "Recording ended|Weekly sync");
        // Neither a time nor nothing is a name
        for name in ["Meeting 31_12_26_09_30_00", "Meeting 2026-12-31_09-30-00", "  "] {
            assert_eq!(words(Event::Started, name), "Recording started|");
            assert_eq!(words(Event::Ended, name), "Recording ended|");
        }
        for event in [Event::Started, Event::Ended] {
            assert_eq!(event.words(None).1, "");
        }
        for name in ["Meeting with Anna", "Meeting 2026", "Meeting ", "31_12"] {
            assert!(!is_made_up(name), "{name}");
        }
    }
}
