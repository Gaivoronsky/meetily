//! One key for both ways to dictate: a tap starts and the next one stops, holding it talks until the release. Or two keys,
//! one for each way.

use super::KeyEvent;
use std::time::{Duration, Instant};

/// A press longer than this is holding
const HOLD: Duration = Duration::from_millis(350);
/// How long the first of two presses waits for the second one, as in DictationKeys.swift
const PAUSE: Duration = Duration::from_millis(400);
/// Two keys that are the same one tell of a press at nearly the same moment
const SAME_PRESS: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Start,
    Stop,
    /// Stop, and press Return after the text
    Send,
    /// A key that has to be held was only tapped
    Discard,
}

#[derive(Debug, Default)]
pub struct Key {
    /// When the press that started a dictation began
    started: Option<Instant>,
    /// A press that ends the dictation, unless a second one follows, which also sends it
    first: Option<Instant>,
    /// A tap of a key that has to be held. The dictation is discarded, unless a second press follows.
    tapped: Option<Instant>,
    /// When the press of another key has ended a dictation
    ended: Option<Instant>,
}

impl Key {
    pub fn press(&mut self, now: Instant, is_dictating: bool) -> Option<Wish> {
        // The key repeats while it is held
        if self.started.is_some() && is_dictating {
            return None;
        }
        self.started = (!is_dictating).then_some(now);
        Some(if is_dictating { Wish::Stop } else { Wish::Start })
    }

    /// For a key that ends a dictation with one press and sends it with two. The first press has to wait.
    pub fn press_or_send(&mut self, now: Instant, is_dictating: bool) -> Option<Wish> {
        if let Some(first) = self.first.take().filter(|_| is_dictating) {
            return Some(if now - first < PAUSE { Wish::Send } else { Wish::Stop });
        }
        let wish = self.press(now, is_dictating);
        if wish == Some(Wish::Stop) {
            self.first = Some(now);
            return None;
        }
        wish
    }

    /// When the press that waits ends the dictation
    pub fn stops_at(&self) -> Option<Instant> {
        self.first.or(self.tapped).map(|first| first + PAUSE)
    }

    /// Whether nothing of the dictation is wanted if it ends then
    pub fn is_only_tapped(&self) -> bool {
        self.tapped.is_some()
    }

    /// The dictation has ended in another way, or the press was for a shortcut of another program.
    pub fn forget_first(&mut self) {
        (self.first, self.tapped) = (None, None);
    }

    /// The dictation is wanted, although its key was only tapped.
    pub fn go_on(&mut self) {
        self.tapped = None;
    }

    /// For a key that only talks while it is held, because another one switches
    pub fn hold(&mut self, now: Instant, is_dictating: bool) -> Option<Wish> {
        // Of a key that is pressed twice, macOS may tell the second press first
        let has_just_ended = self.ended.and_then(|ended| now.checked_duration_since(ended)).is_some_and(|since| since < SAME_PRESS);
        if is_dictating || has_just_ended { None } else { self.press(now, false) }
    }

    /// The end of `hold`. `can_go_on`: a second press of the same key switches. It may follow, and the first words are
    /// already said then.
    pub fn let_go(&mut self, now: Instant, can_go_on: bool) -> Option<Wish> {
        let started = self.started?;
        let wish = self.release(now);
        if wish.is_none() && can_go_on {
            self.tapped = Some(started);
            return None;
        }
        wish.or(Some(Wish::Discard))
    }

    /// For the key that only switches. Its release means nothing.
    pub fn switch(&mut self, now: Instant, is_dictating: bool) -> Option<Wish> {
        let has_begun = self.tapped.take().is_some() || self.started.is_some();
        // A dictation goes on without the key: the release of the one that is held must not end it
        self.started = None;
        if has_begun && is_dictating {
            // The first press has begun this dictation
            return None;
        }
        if is_dictating {
            self.end(now);
        }
        Some(if is_dictating { Wish::Stop } else { Wish::Start })
    }

    /// A key that can be that of `hold`, pressed twice, ends the dictation. The same press must not start the next one.
    pub fn end(&mut self, now: Instant) {
        self.ended = Some(now);
    }

    /// The release of the key that switches, if it can also send with `press_or_send`
    pub fn rest(&mut self) {
        self.started = None;
    }

    pub fn release(&mut self, now: Instant) -> Option<Wish> {
        let started = self.started.take()?;
        (now - started >= HOLD).then_some(Wish::Stop)
    }
}

/// The key of a mode ends a dictation in this mode. One in another mode goes on, and only its mode changes: what was said
/// is not lost, and the next press ends it.
#[derive(Debug, Default)]
pub struct ModeKey {
    /// It has changed the mode and is still down. Its release ends nothing, also if another key is held to talk.
    changed: Option<String>,
}

impl ModeKey {
    /// Whether this event only changes the mode of what runs in `running`
    pub fn changes(&mut self, mode: &str, event: KeyEvent, running: Option<&str>) -> bool {
        if event == KeyEvent::Down {
            self.changed = running.filter(|running| *running != mode).map(|_| mode.to_string());
            return self.changed.is_some();
        }
        self.changed.take_if(|changed| changed == mode).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_of_another_mode_changes_the_mode_and_ends_nothing() {
        let mut key = ModeKey::default();
        // Nothing runs, so it starts
        assert!(!key.changes("mail", KeyEvent::Down, None) && !key.changes("mail", KeyEvent::Up, Some("mail")));
        // In its own mode it ends the dictation
        assert!(!key.changes("mail", KeyEvent::Down, Some("mail")) && !key.changes("mail", KeyEvent::Up, None));
        assert!(key.changes("note", KeyEvent::Down, Some("mail")));
        // The release of the key that is held to talk still counts
        assert!(!key.changes("mail", KeyEvent::Up, Some("note")));
        assert!(key.changes("note", KeyEvent::Up, Some("note")));
        // From now on it is the key of what runs
        assert!(!key.changes("note", KeyEvent::Down, Some("note")) && !key.changes("note", KeyEvent::Up, None));
        // A release that never came does not swallow the next press
        assert!(key.changes("note", KeyEvent::Down, Some("mail")));
        assert!(!key.changes("note", KeyEvent::Down, Some("note")) && !key.changes("note", KeyEvent::Up, None));
    }

    #[test]
    fn taps_switch_and_holding_talks() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut key = Key::default();
        assert_eq!(key.press(start, false), Some(Wish::Start));
        assert_eq!(key.press(after(50), true), None);
        assert_eq!(key.release(after(100)), None);
        assert_eq!(key.press(after(3000), true), Some(Wish::Stop));
        assert_eq!(key.release(after(4000)), None);
        assert_eq!(key.press(after(5000), false), Some(Wish::Start));
        assert_eq!(key.release(after(6000)), Some(Wish::Stop));
    }

    #[test]
    fn a_second_press_sends_and_the_first_one_waits_for_it() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut key = Key::default();
        // Nothing waits at the start, and what was held ends with the release
        assert_eq!(key.press_or_send(start, false), Some(Wish::Start));
        assert_eq!(key.release(after(900)), Some(Wish::Stop));
        assert_eq!(key.stops_at(), None);

        assert_eq!(key.press_or_send(after(2000), false), Some(Wish::Start));
        assert_eq!(key.release(after(2100)), None);
        assert_eq!(key.press_or_send(after(5000), true), None);
        assert_eq!(key.release(after(5100)), None);
        assert_eq!(key.stops_at(), Some(after(5400)));
        assert_eq!(key.press_or_send(after(5300), true), Some(Wish::Send));
        assert_eq!(key.stops_at(), None);
    }

    #[test]
    fn a_key_that_has_to_be_held_does_nothing_when_tapped() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut key = Key::default();
        assert_eq!(key.hold(start, false), Some(Wish::Start));
        assert_eq!(key.let_go(after(1000), false), Some(Wish::Stop));
        assert_eq!(key.hold(after(2000), false), Some(Wish::Start));
        assert_eq!(key.let_go(after(2100), false), Some(Wish::Discard));
        assert_eq!(key.stops_at(), None);
        // The other key has started this one
        assert_eq!(key.switch(after(3000), false), Some(Wish::Start));
        key.rest();
        assert_eq!(key.hold(after(4000), true), None);
        assert_eq!(key.let_go(after(5000), false), None);
        assert_eq!(key.switch(after(6000), true), Some(Wish::Stop));
    }

    #[test]
    fn the_second_press_of_a_held_key_goes_on_without_it() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut key = Key::default();
        // One tap alone is discarded
        assert_eq!(key.hold(start, false), Some(Wish::Start));
        assert_eq!(key.let_go(after(100), true), None);
        assert!(key.is_only_tapped() && key.stops_at() == Some(after(400)));
        key.forget_first();
        assert!(!key.is_only_tapped() && key.stops_at().is_none());
        // Unless another key has changed its mode in the meantime
        assert_eq!(key.hold(after(500), false), Some(Wish::Start));
        assert_eq!(key.let_go(after(600), true), None);
        key.go_on();
        assert!(!key.is_only_tapped() && key.stops_at().is_none());
        // With the second press the dictation of the first one goes on. Both keys tell it, in any order.
        for is_switch_first in [false, true] {
            assert_eq!(key.hold(after(1000), false), Some(Wish::Start));
            assert_eq!(key.let_go(after(1100), true), None);
            if is_switch_first {
                assert_eq!(key.switch(after(1300), true), None);
                assert_eq!(key.hold(after(1300), true), None);
            } else {
                assert_eq!(key.hold(after(1300), true), None);
                assert_eq!(key.switch(after(1300), true), None);
            }
            key.rest();
            assert_eq!(key.let_go(after(2300), true), None);
            assert!(!key.is_only_tapped() && key.stops_at().is_none());
            // And two presses end it, of which the first one alone does nothing
            assert_eq!(key.hold(after(5000), true), None);
            assert_eq!(key.let_go(after(5100), true), None);
            assert_eq!(key.stops_at(), None);
            assert_eq!(key.hold(after(5300), true), None);
            assert_eq!(key.switch(after(5300), true), Some(Wish::Stop));
            key.rest();
            assert_eq!(key.let_go(after(5400), true), None);
        }
        // Held as usual
        assert_eq!(key.hold(after(9000), false), Some(Wish::Start));
        assert_eq!(key.let_go(after(9900), true), Some(Wish::Stop));
        // The second press comes when the first one is already discarded
        assert_eq!(key.hold(after(12_000), false), Some(Wish::Start));
        assert_eq!(key.switch(after(12_000), true), None);
        assert_eq!(key.let_go(after(12_100), true), None);
        assert!(!key.is_only_tapped());
    }

    #[test]
    fn the_press_that_ends_a_dictation_starts_no_new_one() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut key = Key::default();
        // macOS may tell of the second press first, and the other way round. Both are the same press.
        assert_eq!(key.switch(after(0), false), Some(Wish::Start));
        assert_eq!(key.hold(after(1), true), None);
        // The release of the one that is held does not end what the other one has started
        assert_eq!(key.let_go(after(100), true), None);
        key.rest();
        assert!(!key.is_only_tapped() && key.stops_at().is_none());
        assert_eq!(key.switch(after(5000), true), Some(Wish::Stop));
        assert_eq!(key.hold(after(5001), false), None);
        assert_eq!(key.let_go(after(5900), true), None);
        key.rest();
        // The next press is a new one
        assert_eq!(key.hold(after(6100), false), Some(Wish::Start));
        assert_eq!(key.let_go(after(7000), true), Some(Wish::Stop));
        // The same with two presses that send
        key.end(after(8000));
        assert_eq!(key.hold(after(8001), false), None);
        assert_eq!(key.let_go(after(8100), false), None);
    }

    #[test]
    fn a_waiting_press_does_not_send_the_next_dictation() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut key = Key::default();
        assert_eq!(key.press_or_send(start, true), None);
        // Another key has ended it meanwhile
        assert_eq!(key.press_or_send(after(200), false), Some(Wish::Start));
        assert_eq!(key.stops_at(), None);
        assert_eq!(key.release(after(300)), None);
        assert_eq!(key.press_or_send(after(1000), true), None);
        key.forget_first();
        assert_eq!(key.stops_at(), None);
        assert_eq!(key.press_or_send(after(1200), true), None);
        // Too late for a second one. It only comes here if the program was busy.
        assert_eq!(key.press_or_send(after(1700), true), Some(Wish::Stop));
    }
}
