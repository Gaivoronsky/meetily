//! One key for both ways to dictate: a tap starts and the next one stops, holding it talks until the release.

use std::time::{Duration, Instant};

/// A press longer than this is holding
const HOLD: Duration = Duration::from_millis(350);
/// How long the first of two presses waits for the second one, as in DictationKeys.swift
const PAUSE: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Start,
    Stop,
    /// Stop, and press Return after the text
    Send,
}

#[derive(Debug, Default)]
pub struct Key {
    /// When the press that started a dictation began
    started: Option<Instant>,
    /// A press that ends the dictation, unless a second one follows, which also sends it
    first: Option<Instant>,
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
        self.first.map(|first| first + PAUSE)
    }

    /// The dictation has ended in another way, or the press was for a shortcut of another program.
    pub fn forget_first(&mut self) {
        self.first = None;
    }

    pub fn release(&mut self, now: Instant) -> Option<Wish> {
        let started = self.started.take()?;
        (now - started >= HOLD).then_some(Wish::Stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
