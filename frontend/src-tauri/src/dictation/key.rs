//! One key for both ways to dictate: a tap starts and the next one stops, holding it talks until the release.

use std::time::{Duration, Instant};

/// A press longer than this is holding
const HOLD: Duration = Duration::from_millis(350);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Start,
    Stop,
}

#[derive(Debug, Default)]
pub struct Key {
    /// When the press that started a dictation began
    started: Option<Instant>,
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
}
