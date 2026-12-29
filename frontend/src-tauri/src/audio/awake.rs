//! Keeps the computer awake while somebody speaks to it. macOS only: elsewhere it does nothing.

#[cfg(target_os = "macos")]
use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};

/// While it lives, the computer does not go to sleep by itself.
#[cfg(target_os = "macos")]
pub struct Awake(objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn NSObjectProtocol>>);
#[cfg(not(target_os = "macos"))]
pub struct Awake;

// Any thread may end an activity, and nothing else is done with it
#[cfg(target_os = "macos")]
unsafe impl Send for Awake {}
#[cfg(target_os = "macos")]
unsafe impl Sync for Awake {}

impl Awake {
    /// With `keeps_screen_on` the screen does not turn off or lock itself either.
    #[cfg(target_os = "macos")]
    pub fn new(reason: &str, keeps_screen_on: bool) -> Self {
        let mut options = NSActivityOptions::UserInitiated;
        if keeps_screen_on {
            options |= NSActivityOptions::IdleDisplaySleepDisabled;
        }
        Self(NSProcessInfo::processInfo().beginActivityWithOptions_reason(options, &NSString::from_str(reason)))
    }

    #[cfg(not(target_os = "macos"))]
    pub fn new(_reason: &str, _keeps_screen_on: bool) -> Self {
        Self
    }
}

#[cfg(target_os = "macos")]
impl Drop for Awake {
    fn drop(&mut self) {
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}
