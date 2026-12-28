//! Reminds of meetings in the calendars of the Mac, and shows the next one in the menu bar. macOS only.
//! Off until the user switches it on, and only then macOS is asked for the calendars. Nothing of them is stored.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

pub mod commands;
#[cfg(target_os = "macos")]
mod macos;

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

#[cfg(target_os = "macos")]
pub use macos::start;

#[cfg(not(target_os = "macos"))]
pub fn start(_app: &tauri::AppHandle) {}

const FILE: &str = "calendar.json";
/// So long before its start a meeting stands next to the icon
const SHOWN_BEFORE: f64 = 15.0 * 60.0;
const REMINDED_BEFORE: f64 = 60.0;
/// After a start that was missed, for example because the Mac slept
const STILL_REMINDED: f64 = 120.0;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// A card a minute before a meeting
    pub reminds: bool,
    /// The next meeting next to the icon in the menu bar
    pub shows_next: bool,
}

impl Settings {
    /// Off if nothing is saved.
    pub fn load(data_dir: &Path) -> Self {
        std::fs::read(data_dir.join(FILE)).ok().and_then(|content| serde_json::from_slice(&content).ok()).unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        Ok(std::fs::write(data_dir.join(FILE), serde_json::to_vec_pretty(self)?)?)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Meeting {
    pub id: String,
    pub title: String,
    /// Seconds since 1970
    pub start: f64,
    pub end: f64,
    /// Where a link to the call can be
    pub texts: Vec<String>,
}

/// Calls in the browser or in an app that a link opens
static CALL: LazyLock<Regex> = LazyLock::new(|| {
    let sites = [
        r"(?:[\w-]+\.)*zoom\.(?:us|com)/(?:j|my|w|s)/", r"meet\.google\.com/", r"teams\.(?:microsoft|live)\.com/", r"(?:[\w-]+\.)*webex\.com/",
        r"whereby\.com/", r"telemost\.yandex\.ru/", r"telemost\.360\.yandex\.ru/", r"meet\.jit\.si/", r"facetime\.apple\.com/", r"app\.slack\.com/huddle/",
        r"(?:[\w-]+\.)*ktalk\.ru/", r"jazz\.sber\.ru/", r"salutejazz\.ru/", r"discord\.(?:gg|com)/",
    ];
    Regex::new(&format!(r#"(?i)https://(?:{})[^\s<>"'\\]*"#, sites.join("|"))).expect("a valid pattern")
});

impl Meeting {
    pub fn link(&self) -> Option<String> {
        let found = self.texts.iter().find_map(|text| CALL.find(text))?;
        Some(found.as_str().trim_end_matches(['.', ',', ';', ')', ']']).to_string())
    }

    /// For the menu bar: the name, and how long until it begins
    fn label(&self, now: f64) -> String {
        let name: String = self.title.trim().chars().take(24).collect();
        let name = if self.title.trim().chars().count() > 24 { format!("{}…", name.trim_end()) } else { name };
        let minutes = ((self.start - now) / 60.0).ceil() as i64;
        if minutes > 0 { format!("{name}, {minutes} min") } else { format!("{name}, now") }
    }
}

/// What stands next to the icon: what begins soon, otherwise what goes on
fn shown(meetings: &[Meeting], now: f64) -> Option<&Meeting> {
    let soon = meetings.iter().filter(|meeting| meeting.start > now && meeting.start - now <= SHOWN_BEFORE);
    let running = meetings.iter().filter(|meeting| meeting.start <= now && meeting.end > now);
    soon.min_by(|a, b| a.start.total_cmp(&b.start)).or_else(|| running.max_by(|a, b| a.start.total_cmp(&b.start)))
}

fn needs_reminder(meeting: &Meeting, now: f64) -> bool {
    meeting.start - now <= REMINDED_BEFORE && now - meeting.start <= STILL_REMINDED && meeting.end > now
}

/// Title and link of the meeting in the menu
static NEXT: Mutex<Option<(String, Option<String>)>> = Mutex::new(None);

pub fn for_menu() -> Option<(String, Option<String>)> {
    NEXT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meeting(title: &str, start: f64, end: f64, text: &str) -> Meeting {
        Meeting { id: title.into(), title: title.into(), start, end, texts: vec![text.into()] }
    }

    #[test]
    fn a_link_to_a_call_is_found() {
        let link = |text: &str| meeting("a", 0.0, 1.0, text).link();
        assert_eq!(link("Join: https://us02web.zoom.us/j/123?pwd=a.b, ID 123").as_deref(), Some("https://us02web.zoom.us/j/123?pwd=a.b"));
        assert_eq!(link("<a href=\"https://meet.google.com/abc-defg-hij\">").as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        assert_eq!(link("(https://telemost.yandex.ru/j/42)").as_deref(), Some("https://telemost.yandex.ru/j/42"));
        assert_eq!(link("https://example.com/zoom.us/j/1 or http://zoom.us/j/1"), None);
        assert_eq!(link("https://zoom.us.example.com/j/1"), None);
    }

    #[test]
    fn the_next_meeting_is_shown_in_time() {
        let meetings = [meeting("Long", 0.0, 7200.0, ""), meeting("Next one with a very long name", 3600.0, 5400.0, ""), meeting("Later", 90_000.0, 91_000.0, "")];
        let label = |now: f64| shown(&meetings, now).map(|meeting| meeting.label(now));
        assert_eq!(label(1000.0).as_deref(), Some("Long, now"));
        assert_eq!(label(3000.0).as_deref(), Some("Next one with a very lon…, 10 min"));
        assert_eq!(label(3601.0).as_deref(), Some("Next one with a very lon…, now"));
        assert_eq!(label(6000.0).as_deref(), Some("Long, now"));
        assert_eq!(label(8000.0), None);
    }

    #[test]
    fn a_reminder_comes_a_minute_before() {
        let meeting = meeting("a", 1000.0, 2000.0, "");
        let times = [939.0, 940.0, 1000.0, 1119.0, 1121.0];
        assert_eq!(times.map(|now| needs_reminder(&meeting, now)), [false, true, true, true, false]);
    }
}
