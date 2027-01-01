//! Reminds of meetings in the calendars of the Mac, and shows the next one in the menu bar. macOS only.
//! Off until the user switches it on, and only then macOS is asked for the calendars. Nothing of them is stored, except
//! the title and the people of a recorded meeting, if the user has switched on that too.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

pub mod commands;
#[cfg(target_os = "macos")]
mod macos;

use crate::meeting_events::Event;
use crate::settings_files::{self, LastRead};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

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
/// So long before something changes, macOS must not slow Tandem down any more
const READY_BEFORE: f64 = 5.0 * 60.0;
/// Who records so long before a meeting is early for it
const EARLY: f64 = 5.0 * 60.0;
/// More people do not help to find a name
const MOST_PEOPLE: usize = 50;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// A card a minute before a meeting
    pub reminds: bool,
    /// The next meeting next to the icon in the menu bar
    pub shows_next: bool,
    /// A recording gets the title of its meeting, and the names of the people for the speakers. They are kept with the
    /// meeting, and the summary model gets the names
    pub names_recordings: bool,
}

impl Settings {
    pub fn is_on(&self) -> bool {
        self.reminds || self.shows_next || self.names_recordings
    }

    /// Off if nothing is saved.
    pub fn load(data_dir: &Path) -> anyhow::Result<Self> {
        settings_files::load(&data_dir.join(FILE))
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        settings_files::save(&data_dir.join(FILE), self)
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
    /// Names of the people. Some calendars only have addresses
    #[serde(default)]
    pub people: Vec<String>,
}

/// Calls in the browser or in an app that a link opens
static CALL: LazyLock<Regex> = LazyLock::new(|| {
    // Only the addresses of a meeting itself: such a site can also have pages that lead somewhere else
    let sites = [
        r"(?:[\w-]+\.)*zoom\.(?:us|com)/(?:j|my|w|s|wc/join)/[\w.-]+", r"meet\.google\.com/(?:[a-z]{3}-[a-z]{4}-[a-z]{3}\b|lookup/[\w-]+)",
        r"teams\.microsoft\.com/(?:l/meetup-join|meet)/", r"teams\.live\.com/meet/", r"(?:[\w-]+\.)+webex\.com/(?:meet|join|wbxmjs/joinservice)/[\w./-]+",
        r"(?:[\w-]+\.)+webex\.com/[\w-]+/j\.php\?", r"whereby\.com/[\w-]+", r"telemost\.(?:360\.)?yandex\.ru/j/\d+", r"meet\.jit\.si/[\w-]+",
        r"facetime\.apple\.com/join\b", r"app\.slack\.com/huddle/\w+", r"[\w-]+\.ktalk\.ru/\w+", r"(?:jazz\.sber|salutejazz)\.ru/[\w-]+",
        r"discord\.gg/[\w-]+", r"discord\.com/(?:invite|channels)/[\w@-]+",
    ];
    Regex::new(&format!(r#"(?i)https://(?:{})[^\s<>"'\\]*"#, sites.join("|"))).expect("a valid pattern")
});

impl Meeting {
    pub fn link(&self) -> Option<String> {
        let found = self.texts.iter().find_map(|text| CALL.find(text))?;
        Some(found.as_str().trim_end_matches(['.', ',', ';', ')', ']']).to_string())
    }

    /// The site of a link, so that the user sees where a button leads
    pub fn site(link: &str) -> &str {
        link.trim_start_matches("https://").split('/').next().unwrap_or(link)
    }

    /// For the menu bar: the name, and how long until it begins
    fn label(&self, now: f64) -> String {
        let name: String = self.title.trim().chars().take(24).collect();
        let name = if self.title.trim().chars().count() > 24 { format!("{}…", name.trim_end()) } else { name };
        let minutes = ((self.start - now) / 60.0).ceil() as i64;
        if minutes > 0 { format!("{name}, {minutes} min") } else { format!("{name}, now") }
    }
}

/// How the calendar names somebody, or a name from an address: "anna.smith@example.com" is probably Anna Smith.
fn person(name: &str) -> Option<String> {
    let name = name.trim();
    let Some((user, host)) = name.split_once('@').filter(|_| !name.contains(char::is_whitespace)) else {
        return (!name.is_empty()).then(|| name.chars().take(80).collect());
    };
    // Rooms and groups of Google
    if host.ends_with("calendar.google.com") {
        return None;
    }
    let capitalized = |word: &str| {
        let mut letters = word.chars();
        letters.next().map(|first| first.to_uppercase().chain(letters).collect::<String>())
    };
    let user = user.split('+').next().unwrap_or_default();
    let words = user.split(['.', '_', '-']).map(|word| word.trim_matches(|c: char| c.is_ascii_digit()));
    let words: Vec<String> = words.filter_map(capitalized).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// The event that a recording belongs to which begins now: the nearest one with other people or a call. Nothing if two
/// begin at the same time, because a wrong name is worse than none. The same event can be in several calendars.
fn for_recording(meetings: &[Meeting], now: f64) -> Option<&Meeting> {
    let runs = |meeting: &&Meeting| meeting.start - EARLY <= now && now < meeting.end;
    let distance = |meeting: &Meeting| (meeting.start - now).abs();
    let fitting: Vec<&Meeting> = meetings.iter().filter(runs).filter(|meeting| !meeting.people.is_empty() || meeting.link().is_some()).collect();
    let nearest = *fitting.iter().min_by(|a, b| distance(a).total_cmp(&distance(b)).then(b.people.len().cmp(&a.people.len())))?;
    let is_certain = fitting.iter().all(|other| other.start != nearest.start || other.title == nearest.title);
    is_certain.then_some(nearest)
}

impl From<&Meeting> for Event {
    fn from(meeting: &Meeting) -> Self {
        let mut attendees: Vec<String> = Vec::new();
        for name in meeting.people.iter().filter_map(|name| person(name)) {
            if !attendees.contains(&name) && attendees.len() < MOST_PEOPLE {
                attendees.push(name);
            }
        }
        Self { title: meeting.title.trim().to_string(), attendees }
    }
}

/// What the calendars say now. Only in the memory
static KNOWN: Mutex<Vec<Meeting>> = Mutex::new(Vec::new());
/// The reminder that the user has just answered with a recording
static CHOSEN: Mutex<Option<(Instant, Meeting)>> = Mutex::new(None);
/// The first start can wait for a model
const CHOICE_COUNTS: Duration = Duration::from_secs(2 * 60);

/// The next recording is about this one.
pub fn choose(meeting: &Meeting) {
    *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), meeting.clone()));
}

fn event_for_recording(now: f64) -> Option<Event> {
    let chosen = CHOSEN.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|(at, _)| at.elapsed() < CHOICE_COUNTS);
    if let Some((_, meeting)) = chosen {
        return Some(Event::from(&meeting));
    }
    for_recording(&KNOWN.lock().unwrap_or_else(|e| e.into_inner()), now).map(Event::from)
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

/// The time counts now or in the next minutes: for the minutes next to the icon, for a reminder, or for an end
fn is_time_near(meetings: &[Meeting], now: f64) -> bool {
    let is_near = |from: f64, to: f64| from - READY_BEFORE <= now && now <= to;
    meetings.iter().any(|meeting| is_near(meeting.start - SHOWN_BEFORE, meeting.start + STILL_REMINDED) || is_near(meeting.end, meeting.end))
}

/// Whether there can be something to do later without any news: also if nobody knows now what is switched on
fn looks_again(read: &LastRead<Settings>) -> bool {
    read.is_old || read.settings.is_on()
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
        Meeting { id: title.into(), title: title.into(), start, end, texts: vec![text.into()], people: Vec::new() }
    }

    #[test]
    fn a_link_to_a_call_is_found() {
        let link = |text: &str| meeting("a", 0.0, 1.0, text).link();
        assert_eq!(link("Join: https://us02web.zoom.us/j/123?pwd=a.b, ID 123").as_deref(), Some("https://us02web.zoom.us/j/123?pwd=a.b"));
        assert_eq!(link("<a href=\"https://meet.google.com/abc-defg-hij\">").as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        assert_eq!(link("(https://telemost.yandex.ru/j/42)").as_deref(), Some("https://telemost.yandex.ru/j/42"));
        assert_eq!(link("https://example.com/zoom.us/j/1 or http://zoom.us/j/1"), None);
        assert_eq!(link("https://zoom.us.example.com/j/1"), None);
        for other in ["https://meet.google.com/linkredirect?dest=https://example.com", "https://discord.com/login?redirect_to=x", "https://acme.webex.com/redirect?u=x", "https://teams.microsoft.com/dl/launcher?url=x"] {
            assert_eq!(link(other), None, "{other}");
        }
        assert_eq!(link("https://acme.webex.com/acme/j.php?MTID=m1").as_deref(), Some("https://acme.webex.com/acme/j.php?MTID=m1"));
        for meeting in ["https://acme.my.webex.com/meet/anna", "https://meet.google.com/lookup/abc1def", "https://meet.google.com/abc-defg-hij?authuser=0"] {
            assert_eq!(link(meeting).as_deref(), Some(meeting));
        }
        assert_eq!(Meeting::site("https://us02web.zoom.us/j/1"), "us02web.zoom.us");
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

    #[test]
    fn tandem_is_ready_before_anything_changes() {
        let meetings = [meeting("Long", 10_000.0, 20_000.0, ""), meeting("Next", 16_000.0, 17_000.0, ""), meeting("Night", 60_000.0, 61_000.0, "")];
        let state = |now: f64| (shown(&meetings, now).map(|meeting| meeting.label(now)), meetings.iter().any(|meeting| needs_reminder(meeting, now)));
        let seconds = || (0..70_000).map(f64::from);
        let changes: Vec<f64> = seconds().filter(|now| state(*now) != state(now + 1.0)).collect();
        assert!(changes.len() > 45);
        for change in changes {
            assert!(is_time_near(&meetings, change) && is_time_near(&meetings, change - READY_BEFORE + 1.0), "{change}");
        }
        // Not for the whole day: around three beginnings, and before the ends
        let ready = seconds().filter(|now| is_time_near(&meetings, *now)).count() as f64;
        assert!(ready <= 3.0 * (READY_BEFORE + SHOWN_BEFORE + STILL_REMINDED) + 3.0 * READY_BEFORE + 6.0, "{ready}");
    }

    #[test]
    fn people_have_names_also_if_the_calendar_has_only_addresses() {
        let event = |people: &[&str]| Event::from(&Meeting { people: people.iter().map(|name| name.to_string()).collect(), ..meeting(" Sync ", 0.0, 1.0, "") });
        let people = ["Анна Смирнова", "boris.petrov@example.com", "maria_k2+cal@example.com", " ", "room-5@resource.calendar.google.com", "42@example.com", "Boris Petrov"];
        assert_eq!(event(&people), Event { title: "Sync".into(), attendees: vec!["Анна Смирнова".into(), "Boris Petrov".into(), "Maria K".into()] });
        let many: Vec<String> = (0..200).map(|number| format!("Guest {number}")).collect();
        assert_eq!(event(&many.iter().map(String::as_str).collect::<Vec<_>>()).attendees.len(), MOST_PEOPLE);
    }

    #[test]
    fn a_recording_belongs_to_the_nearest_meeting_with_others() {
        let with = |title: &str, start: f64, end: f64| Meeting { people: vec!["Anna".into()], ..meeting(title, start, end, "") };
        let day = [
            meeting("Focus time", 0.0, 30_000.0, "Do not disturb"), with("Planning", 3600.0, 7200.0),
            meeting("Call", 7200.0, 9000.0, "https://zoom.us/j/1"), with("One", 20_000.0, 21_000.0), with("Two", 20_000.0, 22_000.0),
        ];
        let title = |now: f64| for_recording(&day, now).map(|meeting| meeting.title.as_str());
        assert_eq!(title(1000.0), None, "alone");
        assert_eq!([title(3301.0), title(5000.0)], [Some("Planning"); 2]);
        assert_eq!([title(7000.0), title(8999.0)], [Some("Call"); 2]);
        assert_eq!(title(9000.0), None);
        assert_eq!(title(20_010.0), None, "nobody knows which one");
        assert_eq!(title(21_500.0), Some("Two"));
        // In the calendars of two accounts, and one of them does not tell the people
        let link = "https://zoom.us/j/1";
        let twice = [meeting("Sync", 0.0, 60.0, link), with("Sync", 0.0, 60.0), meeting("Other", 0.0, 60.0, link)];
        assert_eq!(for_recording(&twice[..2], 1.0).map(|meeting| meeting.people.len()), Some(1));
        assert_eq!(for_recording(&twice, 1.0), None);
    }

    #[test]
    fn the_answered_reminder_counts_for_one_recording() {
        choose(&meeting("Chosen", 0.0, 1.0, ""));
        assert_eq!(event_for_recording(9e9).map(|event| event.title).as_deref(), Some("Chosen"));
        assert_eq!(event_for_recording(9e9), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_disk_that_is_away_for_a_moment_switches_nothing_off() {
        let dir = tempfile::tempdir().unwrap();
        let (disk, away, data) = (dir.path().join("disk"), dir.path().join("away"), dir.path().join("data"));
        std::fs::create_dir(&disk).unwrap();
        std::os::unix::fs::symlink(&disk, &data).unwrap();
        let mut read = LastRead::default();
        let mut look = || {
            read.update(Settings::load(&data));
            (read.settings.reminds, looks_again(&read))
        };
        let [plug_out, plug_in] = [(&disk, &away), (&away, &disk)].map(|(from, to)| move || std::fs::rename(from, to).unwrap());
        assert_eq!(look(), (false, false));
        // Tandem starts without the disk
        Settings { reminds: true, ..Default::default() }.save(&data).unwrap();
        plug_out();
        assert_eq!(look(), (false, true));
        plug_in();
        assert_eq!(look(), (true, true));
        // It goes while the Mac sleeps
        plug_out();
        assert_eq!([look(), look()], [(true, true); 2]);
        plug_in();
        assert_eq!(look(), (true, true));
        // The user switches it off
        Settings::default().save(&data).unwrap();
        assert_eq!(look(), (false, false));
    }

    #[test]
    fn a_file_from_before_leaves_the_names_off() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), r#"{"reminds": true, "shows_next": false}"#).unwrap();
        let settings = Settings::load(dir.path()).unwrap();
        assert!(settings.reminds && !settings.names_recordings && settings.is_on() && !Settings::default().is_on());
        // Off, until the user switches it on again
        std::fs::write(dir.path().join(FILE), r#"{"reminds": true, "#).unwrap();
        assert!(!Settings::load(dir.path()).unwrap().is_on());
        let old = r#"{"id": "1", "title": "a", "start": 0, "end": 1, "texts": []}"#;
        assert!(serde_json::from_str::<Meeting>(old).unwrap().people.is_empty());
    }
}
