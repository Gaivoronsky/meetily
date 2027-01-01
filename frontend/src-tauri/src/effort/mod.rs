//! How hard the Mac works for a model. Work for which nobody waits is calm: it runs on the efficiency cores, where it takes
//! six to eight times as long and an eighth of the energy. While somebody waits for anything, all of it is fast.
//!
//! - `threads`: the calm threads, and what lifts them to the fast cores
//! - `onnx`: ONNX Runtime with threads that are known here and do not spin
//!
//! Only on macOS. Elsewhere all work is done as it comes. Whisper works on the graphics card and is not part of this.

#[cfg(target_os = "macos")]
pub mod onnx;
#[cfg(target_os = "macos")]
mod threads;

use ort::session::builder::SessionBuilder;
use std::future::Future;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
pub use threads::in_parallel;
#[cfg(all(test, target_os = "macos"))]
pub use threads::tests::{alone, is_lifted};

/// Who waits for a piece of work
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effort {
    /// Nobody, or `in_time` looks after it
    Calm,
    /// Somebody, as after a dictation
    Fast,
    /// Work of minutes after a meeting. It is fast, but calm in Low Power Mode, which can begin or end at any time: so this
    /// is asked again for each piece.
    Long,
}

impl Effort {
    /// Does a piece of work on this thread. It is as it was afterwards, also if the work panics.
    pub fn run<T>(self, work: impl FnOnce() -> T) -> T {
        let _need = self.need();
        #[cfg(target_os = "macos")]
        let _calm = _need.is_none().then(threads::Calm::new);
        work()
    }

    /// For fast work that has to wait for calm work first, because both need the same model. Nothing if this is calm.
    pub fn need(self) -> Option<Need> {
        let is_calm = match self {
            Self::Calm => true,
            Self::Fast => false,
            Self::Long => is_saving_power(),
        };
        (!is_calm).then(Need::new)
    }
}

/// Everything calm is fast while one of these lives. Any thread may drop it, also because its task was cancelled.
pub struct Need {
    #[cfg(target_os = "macos")]
    _lifted: threads::Lifted,
}

impl Need {
    fn new() -> Self {
        Self {
            #[cfg(target_os = "macos")]
            _lifted: threads::Lifted::new(),
        }
    }
}

/// Threads of a large model, with the one that asks. Half of the cores, so that something is left for the rest of the system.
pub fn thread_count() -> usize {
    std::thread::available_parallelism().map_or(1, |cores| (cores.get() / 2).max(1))
}

/// For the session of a large model. Elsewhere it keeps the threads that it has.
pub fn with_workers(session: SessionBuilder) -> ort::Result<SessionBuilder> {
    #[cfg(target_os = "macos")]
    return onnx::with_workers(session, thread_count());
    #[cfg(not(target_os = "macos"))]
    Ok(session)
}

/// Whether the user, or macOS because of an empty battery, has switched on the Low Power Mode
fn is_saving_power() -> bool {
    #[cfg(target_os = "macos")]
    return objc2_foundation::NSProcessInfo::processInfo().isLowPowerModeEnabled();
    #[cfg(not(target_os = "macos"))]
    false
}

/// What there is to do for a running recording besides the piece in work
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Backlog {
    /// Pieces that wait
    pub waiting: usize,
    /// The recording is over: its end waits for the rest
    pub is_over: bool,
}

/// So much later than with fast work the text of a recording may come
pub const PATIENCE: Duration = Duration::from_millis(500);

impl Backlog {
    /// Whether Tandem is behind with a piece that `took` so long. It stays so until this piece is done, and the next one
    /// begins calm if nothing else waits then. So a model that is too slow on the efficiency cores is calm for a moment and
    /// then fast, once for each piece, and never goes back and forth.
    pub fn is_behind(self, took: Duration, patience: Duration) -> bool {
        self.waiting > 0 || self.is_over || took >= patience
    }
}

/// Live work with `Effort::Calm`, which becomes fast as soon as Tandem is behind.
pub async fn in_time<T>(work: impl Future<Output = T>, patience: Duration, backlog: impl Fn() -> Backlog) -> T {
    const LOOK: Duration = Duration::from_millis(50);
    let begun = Instant::now();
    tokio::pin!(work);
    while !backlog().is_behind(begun.elapsed(), patience) {
        if let Ok(done) = tokio::time::timeout(LOOK, &mut work).await {
            return done;
        }
    }
    let _need = Need::new();
    work.await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_work_is_behind_if_anything_waits_or_it_takes_too_long() {
        let nothing = Backlog::default();
        assert!(!nothing.is_behind(Duration::ZERO, PATIENCE) && !nothing.is_behind(PATIENCE - Duration::from_millis(1), PATIENCE));
        assert!(nothing.is_behind(PATIENCE, PATIENCE));
        assert!(Backlog { waiting: 1, is_over: false }.is_behind(Duration::ZERO, PATIENCE));
        assert!(Backlog { waiting: 0, is_over: true }.is_behind(Duration::ZERO, PATIENCE));
    }

    /// Phrases of a conversation, each as the second of its end and the seconds that it takes on the efficiency cores and on
    /// the fast ones. Returns for each the seconds until its text, and how often a piece became fast.
    fn written(phrases: &[(f64, f64, f64)]) -> (Vec<f64>, usize) {
        const TICK: f64 = 0.001;
        let (mut now, mut lifts, mut waits) = (0.0f64, 0, Vec::new());
        for (i, &(said, calm, fast)) in phrases.iter().enumerate() {
            now = now.max(said);
            let (begun, mut left, mut is_fast) = (now, 1.0, false);
            while left > 0.0 {
                let waiting = phrases[i + 1..].iter().filter(|(said, ..)| *said <= now).count();
                let is_behind = Backlog { waiting, is_over: false }.is_behind(Duration::from_secs_f64(now - begun), PATIENCE);
                assert!(is_behind || !is_fast, "it goes back in the middle of a phrase");
                lifts += usize::from(is_behind && !is_fast);
                is_fast = is_behind;
                left -= TICK / if is_fast { fast } else { calm };
                now += TICK;
            }
            waits.push(now - said);
        }
        (waits, lifts)
    }

    #[test]
    fn a_text_comes_at_most_half_a_second_later() {
        // TinyASR on an M4 Max: 0.1 s for a second of speech on the efficiency cores, and 0.02 s on the fast ones
        let conversation = |calm: f64, fast: f64| -> Vec<_> { (0..40).map(|i| (4.0 * i as f64, 3.0 * calm, 3.0 * fast)).collect() };
        let (waits, lifts) = written(&conversation(0.1, 0.02));
        assert!(waits.iter().all(|wait| *wait < 0.31) && lifts == 0, "{waits:?} {lifts}");
        // Another model needs longer than the phrase was. It is fast once for each phrase, and nothing piles up.
        let (waits, lifts) = written(&conversation(1.5, 0.3));
        assert!(waits.iter().all(|wait| *wait < 0.9 + 0.5) && lifts == 40, "{waits:?} {lifts}");
        // Ten phrases at once: only the last one can be calm
        let (waits, _) = written(&vec![(0.0, 0.4, 0.08); 10]);
        assert!(waits[8] < 0.75 && waits[9] < 1.15, "{waits:?}");
    }

    #[tokio::test]
    async fn what_live_work_gives_is_passed_on() {
        assert_eq!(in_time(async { 1 }, PATIENCE, Backlog::default).await, 1);
        let slow = async {
            tokio::time::sleep(PATIENCE + Duration::from_millis(100)).await;
            2
        };
        assert_eq!(in_time(slow, PATIENCE, Backlog::default).await, 2);
        assert_eq!(in_time(async { 3 }, PATIENCE, || Backlog { waiting: 2, is_over: true }).await, 3);
    }
}
