//! What the user sees before there is a window. An alert of the app itself would create its `NSApplication`, and tao has to
//! do that first, or it does not get its events. These ones are shown by macOS for programs without a window:
//! <https://developer.apple.com/documentation/corefoundation/cfusernotification>

use super::begin::{wait, Answer, Screen};
use super::files::in_words;
use super::moving::Step;
use super::Missing;
use core_foundation::base::{CFAllocatorRef, CFOptionFlags, CFRelease, TCFType};
use core_foundation::date::CFTimeInterval;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};
use std::ffi::c_void;
use std::time::{Duration, Instant};

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFUserNotificationAlertHeaderKey: CFStringRef;
    static kCFUserNotificationAlertMessageKey: CFStringRef;
    static kCFUserNotificationDefaultButtonTitleKey: CFStringRef;
    static kCFUserNotificationAlternateButtonTitleKey: CFStringRef;
    static kCFUserNotificationOtherButtonTitleKey: CFStringRef;
    fn CFUserNotificationCreate(allocator: CFAllocatorRef, timeout: CFTimeInterval, flags: CFOptionFlags, error: *mut i32, texts: CFDictionaryRef) -> *const c_void;
    fn CFUserNotificationUpdate(alert: *const c_void, timeout: CFTimeInterval, flags: CFOptionFlags, texts: CFDictionaryRef) -> i32;
    fn CFUserNotificationReceiveResponse(alert: *const c_void, timeout: CFTimeInterval, answer: *mut CFOptionFlags) -> i32;
    fn CFUserNotificationCancel(alert: *const c_void) -> i32;
}

const CAUTION: CFOptionFlags = 2;
const NOTE: CFOptionFlags = 1;
const NO_BUTTON: CFOptionFlags = 1 << 5;

/// Goes away with this
struct Alert(*const c_void);

impl Alert {
    /// Nothing if macOS does not show it, for example because nobody is at the screen
    fn show(kind: CFOptionFlags, title: &str, text: &str, buttons: &[&str]) -> Option<Self> {
        let mut error = 0;
        let alert = unsafe { CFUserNotificationCreate(std::ptr::null(), 0.0, kind, &mut error, texts(title, text, buttons).as_concrete_TypeRef()) };
        if alert.is_null() {
            return None;
        }
        // Released also if there was an error
        Some(Self(alert)).filter(|_| error == 0)
    }

    fn change(&self, kind: CFOptionFlags, title: &str, text: &str) {
        unsafe { CFUserNotificationUpdate(self.0, 0.0, kind, texts(title, text, &[]).as_concrete_TypeRef()) };
    }

    /// The number of the button, from 0. Nothing if there is no answer in this time.
    fn answer(&self, time: Duration) -> Option<CFOptionFlags> {
        let mut answer = 0;
        let is_answered = unsafe { CFUserNotificationReceiveResponse(self.0, time.as_secs_f64(), &mut answer) } == 0;
        is_answered.then_some(answer & 0b11)
    }
}

impl Drop for Alert {
    fn drop(&mut self) {
        unsafe {
            CFUserNotificationCancel(self.0);
            CFRelease(self.0);
        }
    }
}

fn texts(title: &str, text: &str, buttons: &[&str]) -> CFDictionary<CFString, CFString> {
    let keys = unsafe {
        [
            kCFUserNotificationAlertHeaderKey,
            kCFUserNotificationAlertMessageKey,
            kCFUserNotificationDefaultButtonTitleKey,
            kCFUserNotificationAlternateButtonTitleKey,
            kCFUserNotificationOtherButtonTitleKey,
        ]
    };
    let words = [title, text].into_iter().chain(buttons.iter().copied());
    let pairs: Vec<_> = keys.into_iter().zip(words).map(|(key, word)| (unsafe { CFString::wrap_under_get_rule(key) }, CFString::new(word))).collect();
    CFDictionary::from_CFType_pairs(&pairs)
}

/// For the rest of the start, which has no window either. The number of the button, or nothing if macOS does not show it.
pub fn ask(title: &str, text: &str, buttons: &[&str]) -> Option<usize> {
    let answer = Alert::show(CAUTION, title, text, buttons)?.answer(Duration::ZERO)?;
    Some(answer as usize)
}

#[derive(Default)]
pub struct Alerts {
    progress: Option<(Alert, Instant)>,
}

const MOVING: &str = "Tandem is changing the folder of its data";

impl Screen for Alerts {
    fn ask(&mut self, missing: &Missing, failure: Option<&str>, is_back: &dyn Fn() -> bool) -> Answer {
        self.progress = None;
        // At login a disk comes a moment after the first programs
        let is_login = std::env::args().any(|arg| arg == crate::call_detection::BACKGROUND_FLAG);
        if failure.is_none() && wait(Duration::from_secs(if is_login { 20 } else { 2 }), is_back) {
            return Answer::TryAgain;
        }
        let (title, text) = question(missing, failure);
        // Without a question there is no answer that could begin with an empty folder
        let Some(alert) = Alert::show(CAUTION, title, &text, &["Try Again", "Quit", "Use the Usual Folder"]) else { return Answer::Quit };
        loop {
            match alert.answer(Duration::from_secs(1)) {
                Some(0) => return Answer::TryAgain,
                Some(2) => return Answer::UseUsual,
                Some(_) => return Answer::Quit,
                None if is_back() => return Answer::TryAgain,
                None => {}
            }
        }
    }

    fn tell_busy(&mut self) {
        if let Some(alert) = Alert::show(NOTE, "Tandem is opening already", "It moves its data, or it asks for the folder with your meetings. Its window comes when that is done.", &["OK"]) {
            alert.answer(Duration::ZERO);
        }
    }

    fn show(&mut self, step: Step) {
        let text = progress(step);
        match &mut self.progress {
            None => self.progress = Alert::show(NOTE | NO_BUTTON, MOVING, &text, &[]).map(|alert| (alert, Instant::now())),
            // Small files go by faster than anybody can read
            Some((alert, last)) if last.elapsed() > Duration::from_secs(1) || !matches!(step, Step::Copied { done, all } if done < all) => {
                alert.change(NOTE | NO_BUTTON, MOVING, &text);
                *last = Instant::now();
            }
            _ => {}
        }
    }
}

fn question(missing: &Missing, failure: Option<&str>) -> (&'static str, String) {
    let title = match missing {
        Missing::Gone(_) => "The folder with your meetings is not there",
        Missing::Empty(_) => "There are no meetings in the folder of Tandem",
        Missing::Closed(..) => "The folder with your meetings does not open",
        Missing::Newer(_) => "Your meetings need a newer Tandem",
    };
    let failure = failure.map(|failure| format!("\n\nThe usual folder cannot be used: {failure}")).unwrap_or_default();
    (title, format!("{missing}\n\n“Use the Usual Folder” begins with a new, empty one on this Mac, and with the first setup. Your meetings stay where they are. After the setup you can go back to them in the settings.{failure}"))
}

fn progress(step: Step) -> String {
    let what = match step {
        // Also if there is nothing to copy
        Step::Begun => "Checking the data.".to_string(),
        Step::Made => "Preparing the copy.".to_string(),
        Step::Copied { done, all } if done < all => format!("{} of {} are copied.", in_words(done), in_words(all)),
        // What comes next. With much data it takes as long as the copy.
        Step::Copied { .. } | Step::Checked | Step::Whole | Step::Changed => "Checking the copy.".to_string(),
    };
    format!("{what} The old folder stays. Tandem opens when this is done.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_says_what_an_empty_folder_means() {
        let place = std::path::PathBuf::from("/Volumes/Disk/Tandem");
        let (title, text) = question(&Missing::Gone(place.clone()), None);
        assert_eq!(title, "The folder with your meetings is not there");
        assert!(text.contains("/Volumes/Disk/Tandem") && text.contains("new, empty one") && text.contains("stay where they are"), "{text}");
        assert!(text.contains("After the setup you can go back"), "the settings do not open before: {text}");
        assert!(question(&Missing::Newer(place.clone()), None).1.contains("Update Tandem on this Mac"));
        let (_, text) = question(&Missing::Closed(place, "Operation not permitted".into()), Some("The disk is full"));
        assert!(text.contains("Operation not permitted") && text.contains("Files and Folders") && text.ends_with("The disk is full"), "{text}");
        assert!(progress(Step::Copied { done: 1_200_000_000, all: 3_000_000_000 }).starts_with("1.2 GB of 3.0 GB are copied."));
        assert!(progress(Step::Copied { done: 3, all: 3 }).starts_with("Checking the copy."));
    }

    #[test]
    fn each_text_has_its_key() {
        let texts = texts("Title", "Text", &["One", "Two"]);
        assert_eq!(texts.len(), 4);
        let of = |key: CFStringRef| texts.find(unsafe { CFString::wrap_under_get_rule(key) }).map(|text| text.to_string());
        unsafe {
            assert_eq!([of(kCFUserNotificationAlertHeaderKey), of(kCFUserNotificationAlertMessageKey)], [Some("Title".into()), Some("Text".into())]);
            assert_eq!([of(kCFUserNotificationAlternateButtonTitleKey), of(kCFUserNotificationOtherButtonTitleKey)], [Some("Two".into()), None]);
        }
    }
}
