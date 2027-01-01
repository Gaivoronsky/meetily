//! What Tandem knows about updates. Without this file it knows nothing, and asks nobody but the user.

use rand::Rng;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

pub const FILE: &str = "updates.json";
const DAY: i64 = 24 * 60 * 60;
/// Seconds. Nobody has to know when somebody opens Tandem
const DELAY: std::ops::Range<i64> = 60..30 * 60;
/// Letters. The page of a release has the rest
const LONGEST_NOTES: usize = 20_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// Whether Tandem looks once a day. Nothing until the user has answered
    pub looks: Option<bool>,
    /// Seconds since 1970, also if it has failed
    pub last_look: Option<i64>,
    /// The latest release, if it was newer than the version that has looked
    pub found: Option<Release>,
    /// A version that Home does not show any more
    pub put_away: Option<String>,
    /// The version of the last update, until the user has seen that it is there
    pub installed: Option<Release>,
    /// Home says that since this start of it
    pub is_told: bool,
}

impl Memory {
    /// At every start. That a version is new is told once: until the user closes it, or until the next start.
    pub fn begin(&mut self, own: &str) {
        self.is_told = !self.is_told && self.installed.as_ref().is_some_and(|release| release.version == own);
        if !self.is_told {
            self.installed = None;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    /// Markdown from the internet
    pub notes: String,
}

impl Release {
    pub fn new(version: &str, notes: Option<&str>) -> Self {
        Self { version: version.to_string(), notes: notes.unwrap_or_default().trim().chars().take(LONGEST_NOTES).collect() }
    }
}

/// `own` is the version of the app as Tauri has it.
pub fn is_newer<V: FromStr + PartialOrd>(version: &str, own: &V) -> bool {
    version.parse::<V>().is_ok_and(|version| version > *own)
}

/// When Tandem looks the next time
#[derive(Debug)]
pub struct Plan {
    /// The look from which it was counted
    last: Option<i64>,
    due: Option<i64>,
    delay: std::ops::Range<i64>,
}

impl Default for Plan {
    fn default() -> Self {
        Self::new(DELAY)
    }
}

impl Plan {
    /// So many seconds come on top, as chance has it
    pub fn new(delay: std::ops::Range<i64>) -> Self {
        Self { last: None, due: None, delay }
    }

    /// A day after the last look. Not at once if that is long ago, or at the same moment after every start.
    pub fn due(&mut self, last: Option<i64>, now: i64) -> i64 {
        // Somebody can set the clock
        let is_far = |due: i64| due - now > DAY + self.delay.end;
        match self.due {
            Some(due) if self.last == last && !is_far(due) => due,
            _ => {
                let next = last.filter(|last| *last <= now).map_or(now, |last| now.max(last + DAY));
                self.last = last;
                *self.due.insert(next + rand::thread_rng().gen_range(self.delay.clone()))
            }
        }
    }

    /// Counts also if the time of the look cannot be written down
    pub fn looked(&mut self, now: i64) {
        self.due = Some(now + DAY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    #[test]
    fn tandem_looks_once_a_day_and_not_at_the_second_of_its_start() {
        let mut plan = Plan::default();
        let first = plan.due(None, NOW);
        assert!(DELAY.contains(&(first - NOW)));
        // The time stays when the window comes to the front, and when it is over
        assert_eq!((plan.due(None, NOW + 10), plan.due(None, first + 5)), (first, first));
        // It is written down that Tandem has looked
        plan.looked(first);
        let second = plan.due(Some(first), first + 1);
        assert!((DAY + DELAY.start..DAY + DELAY.end).contains(&(second - first)));
        // It is not
        plan.looked(second);
        assert_eq!(plan.due(Some(first), second + 1), second + DAY);

        // After a start: yesterday, last year, and with a clock that was wrong
        for (last, earliest) in [(NOW - 100, NOW - 100 + DAY), (NOW - 400 * DAY, NOW), (NOW + 400 * DAY, NOW)] {
            assert!(DELAY.contains(&(Plan::default().due(Some(last), NOW) - earliest)), "{last}");
        }
        // The clock is set back while Tandem runs
        assert!(plan.due(Some(first), NOW - 400 * DAY) < NOW - 398 * DAY);
    }

    #[test]
    fn nothing_is_known_before_the_user_has_answered() {
        assert_eq!(serde_json::from_str::<Memory>("{}").unwrap(), Memory::default());
        assert_eq!(Memory::default().looks, None);
    }

    #[test]
    fn a_new_version_is_told_until_the_next_start() {
        let mut memory = Memory { installed: Some(Release::new("0.2.0", None)), ..Default::default() };
        memory.begin("0.2.0");
        assert!(memory.is_told && memory.installed.is_some());
        memory.begin("0.2.0");
        assert_eq!(memory, Memory::default());
        // Somebody has put the old version back
        memory.installed = Some(Release::new("0.2.0", None));
        memory.begin("0.1.0");
        assert_eq!(memory, Memory::default());
    }

    #[test]
    fn notes_have_an_end() {
        assert_eq!(Release::new("1.0.0", Some(" New: ы \n")).notes, "New: ы");
        assert_eq!(Release::new("1.0.0", Some(&"ы".repeat(LONGEST_NOTES + 1))).notes.chars().count(), LONGEST_NOTES);
        assert_eq!(Release::new("1.0.0", None).notes, "");
    }
}
