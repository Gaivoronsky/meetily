//! Keeps the computer awake while somebody speaks to it, and Tandem while it works. macOS only: elsewhere it does nothing.

#[cfg(target_os = "macos")]
use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};
#[cfg(target_os = "macos")]
use std::sync::{Mutex, MutexGuard};

/// While it lives, macOS does not slow Tandem down, and the computer goes to sleep by itself only if that is allowed.
#[cfg(target_os = "macos")]
pub struct Awake {
    activity: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn NSObjectProtocol>>,
    /// Nothing if it only waits
    work: Option<&'static str>,
}
#[cfg(not(target_os = "macos"))]
pub struct Awake;

/// What Tandem does at the moment, by the reasons of all who keep it awake for that
#[cfg(target_os = "macos")]
static WORK: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

#[cfg(target_os = "macos")]
fn running() -> MutexGuard<'static, Vec<&'static str>> {
    WORK.lock().unwrap_or_else(|e| e.into_inner())
}

/// What began first of all that is going on, such as "Downloading a model". An update waits for its end and shows it, so
/// whatever takes long and must not be interrupted needs an `Awake` with a reason that people understand.
#[cfg(target_os = "macos")]
pub fn work() -> Option<&'static str> {
    running().first().copied()
}

#[cfg(all(test, target_os = "macos"))]
pub fn is_running(reason: &str) -> bool {
    running().contains(&reason)
}

// Any thread may end an activity, and nothing else is done with it
#[cfg(target_os = "macos")]
unsafe impl Send for Awake {}
#[cfg(target_os = "macos")]
unsafe impl Sync for Awake {}

impl Awake {
    /// The computer does not go to sleep. With `keeps_screen_on` the screen does not turn off or lock itself either.
    #[cfg(target_os = "macos")]
    pub fn new(reason: &'static str, keeps_screen_on: bool) -> Self {
        let mut options = NSActivityOptions::UserInitiated;
        if keeps_screen_on {
            options |= NSActivityOptions::IdleDisplaySleepDisabled;
        }
        Self::with(options, reason, true)
    }

    /// The computer may still go to sleep. For work that goes on without a visible window: macOS lets such an app nap, and
    /// then its timers come late, for minutes, and it gets less of the processor and the disk.
    #[cfg(target_os = "macos")]
    pub fn without_nap(reason: &'static str) -> Self {
        Self::with(NSActivityOptions::UserInitiatedAllowingIdleSystemSleep, reason, true)
    }

    /// The same for a wait. It is no `work`, so Tandem may end at any time.
    #[cfg(target_os = "macos")]
    pub fn while_waiting(reason: &'static str) -> Self {
        Self::with(NSActivityOptions::UserInitiatedAllowingIdleSystemSleep, reason, false)
    }

    #[cfg(target_os = "macos")]
    fn with(options: NSActivityOptions, reason: &'static str, is_work: bool) -> Self {
        let work = is_work.then_some(reason);
        running().extend(work);
        Self { activity: NSProcessInfo::processInfo().beginActivityWithOptions_reason(options, &NSString::from_str(reason)), work }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn new(_reason: &'static str, _keeps_screen_on: bool) -> Self {
        Self
    }

    #[cfg(not(target_os = "macos"))]
    pub fn without_nap(_reason: &'static str) -> Self {
        Self
    }

    #[cfg(not(target_os = "macos"))]
    pub fn while_waiting(_reason: &'static str) -> Self {
        Self
    }
}

#[cfg(target_os = "macos")]
impl Drop for Awake {
    fn drop(&mut self) {
        unsafe { NSProcessInfo::processInfo().endActivity(&self.activity) };
        let mut running = running();
        if let Some(own) = running.iter().position(|reason| Some(*reason) == self.work) {
            running.remove(own);
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// The tests run at the same time, and others work too
    fn count(reason: &str) -> usize {
        running().iter().filter(|each| **each == reason).count()
    }

    #[test]
    fn what_goes_on_is_known_until_its_end() {
        let first = Awake::without_nap("Testing");
        let second = Awake::new("Testing", false);
        let wait = Awake::while_waiting("Testing");
        assert!(count("Testing") == 2 && work().is_some());
        drop(wait);
        assert_eq!(count("Testing"), 2);
        drop(first);
        assert_eq!(count("Testing"), 1);
        drop(second);
        assert_eq!(count("Testing"), 0);
    }
}
