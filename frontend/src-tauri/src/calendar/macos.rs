//! Looks at the calendars from time to time. Swift part: recording-window/Calendar.swift

use super::{choose, needs_reminder, shown, Meeting, Settings, KNOWN, NEXT};
use std::collections::HashSet;
use std::ffi::{c_char, CStr};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const LOOK: Duration = Duration::from_secs(10);
/// Calendars change rarely
const READ: Duration = Duration::from_secs(60);

extern "C" {
    fn calendar_access(ask: bool) -> i32;
    fn calendar_meetings(hours: f64) -> *mut c_char;
    fn dictation_free(text: *mut c_char);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    NotAsked,
    Allowed,
    Denied,
}

/// With `ask` it waits for the answer of the user.
pub async fn access(ask: bool) -> Access {
    match tokio::task::spawn_blocking(move || unsafe { calendar_access(ask) }).await {
        Ok(0) => Access::NotAsked,
        Ok(1) => Access::Allowed,
        _ => Access::Denied,
    }
}

async fn meetings() -> Vec<Meeting> {
    let read = || {
        let json = unsafe { calendar_meetings(24.0) };
        if json.is_null() {
            return Vec::new();
        }
        let text = unsafe { CStr::from_ptr(json) }.to_string_lossy().into_owned();
        unsafe { dictation_free(json) };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            log::error!("The calendars are not readable: {}", e);
            Vec::new()
        })
    };
    tokio::task::spawn_blocking(read).await.unwrap_or_default()
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut known: (Option<Instant>, Vec<Meeting>) = (None, Vec::new());
        let mut reminded: HashSet<(String, i64)> = HashSet::new();
        loop {
            tokio::time::sleep(LOOK).await;
            let Ok(dir) = app.path().app_data_dir() else { continue };
            let settings = Settings::load(&dir).unwrap_or_default();
            if !settings.is_on() || access(false).await != Access::Allowed {
                known = (None, Vec::new());
                KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
                show(&app, None, 0.0);
                continue;
            }
            if known.0.is_none_or(|read| read.elapsed() >= READ) {
                known = (Some(Instant::now()), meetings().await);
                KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clone_from(&known.1);
            }
            let now = chrono::Utc::now().timestamp_millis() as f64 / 1000.0;
            show(&app, shown(&known.1, now).filter(|_| settings.shows_next), now);
            for meeting in known.1.iter().filter(|meeting| settings.reminds && needs_reminder(meeting, now)) {
                let is_new = reminded.insert((meeting.id.clone(), meeting.start as i64));
                // Who records already is in a meeting
                if is_new && !crate::audio::recording_commands::is_recording().await {
                    let chosen = meeting.clone();
                    crate::call_detection::remind(&app, meeting.title.clone(), meeting.link(), move || choose(&chosen));
                }
            }
        }
    });
}

/// Next to the icon, and as a line in its menu
fn show(app: &AppHandle, meeting: Option<&Meeting>, now: f64) {
    let label = meeting.map(|meeting| meeting.label(now));
    if let Some(tray) = app.tray_by_id("main-tray") {
        // Without a text nothing would change
        let _ = tray.set_title(Some(label.unwrap_or_default()));
    }
    let next = meeting.map(|meeting| (meeting.title.clone(), meeting.link()));
    let mut shown = NEXT.lock().unwrap_or_else(|e| e.into_inner());
    if *shown != next {
        *shown = next;
        crate::tray::update_tray_menu(app);
    }
}
