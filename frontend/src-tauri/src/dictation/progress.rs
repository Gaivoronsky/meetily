//! How much of a long sound is written down, in percent.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A shorter sound is written before anybody has read a number.
const LONG_SECONDS: f64 = 60.0;
const INTERVAL: Duration = Duration::from_millis(500);
/// A number that comes earlier than this, or first near the end, only flickers.
const APPEARS_AFTER: Duration = Duration::from_secs(2);
const LATEST_START: f64 = 0.7;

/// The number of one dictation or file. It ends when nobody holds this any more.
pub struct Progress {
    count: Mutex<Count>,
    tell: Box<dyn Fn(Option<u8>) + Send + Sync>,
}

impl Progress {
    /// `tell` gets every new number, and nothing at the end. There is no progress for a short sound.
    pub fn start(seconds: f64, tell: impl Fn(Option<u8>) + Send + Sync + 'static) -> Option<Arc<Self>> {
        if seconds < LONG_SECONDS {
            return None;
        }
        let progress = Arc::new(Self { count: Mutex::new(Count::new(seconds, Instant::now())), tell: Box::new(tell) });
        let watched = Arc::downgrade(&progress);
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(INTERVAL).await;
                let Some(progress) = watched.upgrade() else { return };
                let new = progress.change(|count| count.look(Instant::now()));
                if new.is_some() {
                    (progress.tell)(new);
                }
            }
        });
        Some(progress)
    }

    fn change<T>(&self, change: impl FnOnce(&mut Count) -> T) -> T {
        change(&mut self.count.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Everything up to this second is written down, and the next part begins.
    pub fn begin_part(&self, second: f64) {
        self.change(|count| count.begin_part(second));
    }

    /// Another model writes the same part once more.
    pub fn start_over(&self) {
        self.change(Count::start_over);
    }

    pub fn has_estimate(&self) -> bool {
        self.change(|count| count.cost.is_some())
    }

    /// `cost`: seconds of work for one second of sound
    pub fn expect(&self, cost: Option<f64>) {
        self.change(|count| count.cost = cost.filter(|cost| *cost > 0.0));
    }

    /// A model gets this much sound at once. What is before this second of the part is written down, or it was a pause.
    pub fn begin_piece(&self, second: f64, seconds: f64) {
        self.change(|count| count.begin_piece(second, seconds, Instant::now()));
    }

    pub fn end_piece(&self) {
        self.change(|count| count.end_piece(Instant::now()));
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        if self.change(|count| count.shown.is_some()) {
            (self.tell)(None);
        }
    }
}

struct Count {
    /// Seconds of sound, as in the next three
    total: f64,
    part_start: f64,
    done: f64,
    /// What the model writes now, and since when
    piece: Option<(f64, Instant)>,
    begun: Instant,
    cost: Option<f64>,
    shown: Option<u8>,
}

impl Count {
    fn new(total: f64, begun: Instant) -> Self {
        Self { total, part_start: 0.0, done: 0.0, piece: None, begun, cost: None, shown: None }
    }

    fn begin_part(&mut self, second: f64) {
        (self.part_start, self.done, self.piece) = (second, second, None);
    }

    fn start_over(&mut self) {
        (self.done, self.piece, self.cost) = (self.part_start, None, None);
    }

    fn begin_piece(&mut self, second: f64, seconds: f64, now: Instant) {
        self.end_piece(now);
        self.done = self.done.max(self.part_start + second);
        self.piece = Some((seconds, now));
    }

    fn end_piece(&mut self, now: Instant) {
        let Some((seconds, since)) = self.piece.take().filter(|(seconds, _)| *seconds > 0.0) else { return };
        self.done += seconds;
        let cost = (now - since).as_secs_f64() / seconds;
        self.cost = Some(self.cost.map_or(cost, |last| (last + cost) / 2.0));
    }

    /// Within a piece only the time tells how far it is.
    fn part_done(&self, now: Instant) -> f64 {
        let running = self.piece.zip(self.cost).map_or(0.0, |((seconds, since), cost)| {
            seconds * share((now - since).as_secs_f64() / (seconds * cost).max(0.001))
        });
        (self.done + running) / self.total
    }

    /// The number if it has changed. It never goes back, even if another model starts over.
    fn look(&mut self, now: Instant) -> Option<u8> {
        let done = self.part_done(now);
        if self.shown.is_none() && (now - self.begun < APPEARS_AFTER || done <= 0.0 || done > LATEST_START) {
            return None;
        }
        // The text is not there before it is there
        let percent = ((done * 100.0).round() as u8).min(99);
        if self.shown.is_some_and(|shown| percent <= shown) {
            return None;
        }
        self.shown = Some(percent);
        self.shown
    }
}

/// How much of a piece is written after this part of the expected time. If it takes longer than expected, the number
/// gets slower instead of waiting at the end.
fn share(time: f64) -> f64 {
    const STEADY: f64 = 0.8;
    const REST: f64 = 1.0 - STEADY;
    if time < STEADY { time } else { 1.0 - REST * (-(time - STEADY) / REST).exp() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(seconds: f64) -> Duration {
        Duration::from_secs_f64(seconds)
    }

    #[test]
    fn a_short_sound_has_no_number() {
        assert!(Progress::start(59.0, |_| panic!()).is_none());
    }

    #[test]
    fn pieces_of_a_model_on_this_mac_are_counted() {
        let start = Instant::now();
        let mut count = Count::new(100.0, start);
        // 5 seconds for each piece of 25
        count.begin_piece(0.0, 25.0, start);
        assert_eq!(count.look(start + seconds(3.0)), None, "nothing is known about the model");
        count.begin_piece(25.0, 25.0, start + seconds(5.0));
        assert_eq!(count.look(start + seconds(5.0)), Some(25));
        assert_eq!(count.look(start + seconds(7.0)), Some(35));
        assert_eq!(count.look(start + seconds(7.0)), None, "only what is new is told");
        count.begin_piece(50.0, 25.0, start + seconds(10.0));
        assert_eq!(count.look(start + seconds(10.0)), Some(50));
        // Nobody spoke for a while
        count.begin_piece(90.0, 10.0, start + seconds(15.0));
        assert_eq!(count.look(start + seconds(15.0)), Some(90));
    }

    #[test]
    fn a_piece_that_takes_longer_gets_slower_and_does_not_end() {
        let start = Instant::now();
        let mut count = Count::new(100.0, start);
        count.cost = Some(0.1);
        count.begin_piece(0.0, 100.0, start);
        let shown: Vec<u8> = (2..60).filter_map(|second| count.look(start + seconds(second as f64))).collect();
        assert_eq!(shown[..6], [20, 30, 40, 50, 60, 70]);
        assert!(shown.windows(2).all(|pair| pair[0] < pair[1]) && shown.last() == Some(&99), "{shown:?}");
    }

    #[test]
    fn the_number_never_goes_back() {
        let start = Instant::now();
        let mut count = Count::new(100.0, start);
        count.cost = Some(0.1);
        count.begin_part(20.0);
        count.begin_piece(0.0, 80.0, start);
        assert_eq!(count.look(start + seconds(4.0)), Some(60));
        // The company does not answer, and a slower model on this Mac begins
        count.start_over();
        count.begin_piece(0.0, 25.0, start + seconds(5.0));
        assert_eq!(count.look(start + seconds(9.0)), None);
        count.begin_piece(25.0, 25.0, start + seconds(15.0));
        assert_eq!(count.look(start + seconds(15.0)), None);
        assert_eq!(count.look(start + seconds(22.0)), Some(63));
    }

    #[test]
    fn no_number_appears_at_the_start_or_near_the_end() {
        let start = Instant::now();
        let mut count = Count::new(100.0, start);
        count.cost = Some(0.025);
        count.begin_piece(0.0, 100.0, start);
        assert_eq!(count.look(start + seconds(1.0)), None);
        assert_eq!(count.look(start + seconds(2.1)), None);
        assert_eq!(count.look(start + seconds(5.0)), None);
    }

    #[tokio::test]
    async fn the_end_is_told_only_after_a_number() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let teller = || {
            let told = told.clone();
            move |percent| told.lock().unwrap().push(percent)
        };
        drop(Progress::start(100.0, teller()));
        assert!(told.lock().unwrap().is_empty());
        let progress = Progress::start(100.0, teller()).unwrap();
        progress.begin_part(40.0);
        progress.change(|count| count.look(Instant::now() + APPEARS_AFTER));
        drop(progress);
        assert_eq!(*told.lock().unwrap(), [None]);
    }
}
