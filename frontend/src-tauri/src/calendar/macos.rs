//! Looks at the calendars from time to time. Swift part: recording-window/Calendar.swift

use super::{choose, is_time_near, looks_again, needs_reminder, shown, Meeting, Settings, KNOWN, NEXT};
use crate::audio::awake::Awake;
use crate::settings_files::LastRead;
use std::collections::HashSet;
use std::ffi::{c_char, CStr};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;

const LOOK: Duration = Duration::from_secs(10);
/// Calendars change rarely
const READ: Duration = Duration::from_secs(60);
/// After a change more of them often come, for example when the Mac gets the news of an account
const MORE_CHANGES: Duration = Duration::from_secs(2);

extern "C" {
    fn calendar_access(ask: bool) -> i32;
    fn calendar_meetings(hours: f64) -> *mut c_char;
    fn calendar_on_wake(woke: extern "C" fn());
    fn calendar_on_change(changed: extern "C" fn());
    fn dictation_free(text: *mut c_char);
}

/// A setting was changed, or the Mac has slept and something is late already.
static NEWS: Notify = Notify::const_new();

pub extern "C" fn look_now() {
    NEWS.notify_one();
}

/// Something in the calendars is new. It is not in `NEWS`, because it does not matter while they are off.
static CHANGED: Notify = Notify::const_new();

extern "C" fn calendars_changed() {
    CHANGED.notify_one();
}

/// Returns whether the calendars are to be read at once. If there is nothing more to do, only `news` ends it.
async fn wait(has_more: bool, news: &Notify, changed: &Notify) -> bool {
    if !has_more {
        news.notified().await;
        return true;
    }
    tokio::select! {
        _ = news.notified() => true,
        _ = changed.notified() => {
            // The next meeting can begin in a minute, and macOS can delay a timer for longer
            let _awake = Awake::while_waiting("Reading the calendars");
            tokio::time::sleep(MORE_CHANGES).await;
            true
        }
        _ = tokio::time::sleep(LOOK) => false,
    }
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
    unsafe {
        calendar_on_wake(look_now);
        calendar_on_change(calendars_changed);
    }
    tauri::async_runtime::spawn(async move {
        let mut known: (Option<Instant>, Vec<Meeting>) = (None, Vec::new());
        let mut reminded: HashSet<(String, i64)> = HashSet::new();
        let mut label = String::new();
        let mut awake = None;
        let mut read = LastRead::default();
        let mut has_more = true;
        loop {
            let is_told = wait(has_more, &NEWS, &CHANGED).await;
            let Ok(dir) = app.path().app_data_dir() else { continue };
            read.update(Settings::load(&dir));
            has_more = looks_again(&read);
            let settings = &read.settings;
            if !settings.is_on() || access(false).await != Access::Allowed {
                known = (None, Vec::new());
                KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
                show(&app, None, 0.0, &mut label);
                awake = None;
                continue;
            }
            if is_told || known.0.is_none_or(|read| read.elapsed() >= READ) {
                known = (Some(Instant::now()), meetings().await);
                KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clone_from(&known.1);
            }
            let now = chrono::Utc::now().timestamp_millis() as f64 / 1000.0;
            show(&app, shown(&known.1, now).filter(|_| settings.shows_next), now, &mut label);
            if (settings.shows_next || settings.reminds) && is_time_near(&known.1, now) {
                awake.get_or_insert_with(|| Awake::while_waiting("Waiting for a meeting"));
            } else {
                awake = None;
            }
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

/// Next to the icon, where `label` stands until now, and as a line in its menu
fn show(app: &AppHandle, meeting: Option<&Meeting>, now: f64, label: &mut String) {
    let next = meeting.map(|meeting| meeting.label(now)).unwrap_or_default();
    // With `None` an old text would stay
    if *label != next && app.tray_by_id("main-tray").is_some_and(|tray| tray.set_title(Some(&next)).is_ok()) {
        *label = next;
    }
    let next = meeting.map(|meeting| (meeting.title.clone(), meeting.link()));
    let mut shown = NEXT.lock().unwrap_or_else(|e| e.into_inner());
    if *shown != next {
        *shown = next;
        crate::tray::update_tray_menu(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_change_in_the_calendars_is_read_soon() {
        let (news, changed) = (Notify::new(), Notify::new());
        let ends = |has_more, limit| tokio::time::timeout(limit, wait(has_more, &news, &changed));
        let moment = Duration::from_millis(100);
        changed.notify_one();
        assert!(ends(false, moment).await.is_err(), "the calendars are off");
        // What comes just after the first change is read with it
        assert!(ends(true, moment).await.is_err());
        changed.notify_one();
        assert_eq!(ends(true, LOOK / 2).await, Ok(true));
        for has_more in [false, true] {
            news.notify_one();
            assert_eq!(ends(has_more, moment).await, Ok(true), "a setting, or the Mac has slept");
        }
    }
}
