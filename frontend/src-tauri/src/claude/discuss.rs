//! A meeting for a chat in the Claude app. It opens with the text in the message box of a new chat. Nothing is sent: the
//! user reads the text there and sends it.

use serde::Serialize;
use tauri::{command, Url};

const APP: &str = "com.anthropic.claudefordesktop";

/// Older versions of the app sent the text of a link at once:
/// https://oasis.security/resources/reports/claude-url-scheme-prompt-injection
const FIRST_THAT_WAITS: &str = "1.1.2321";

/// Characters, as JavaScript counts them. The app cuts off what is more than "roughly 14,000", in version 20.3155.2 more
/// than 14,336: https://support.claude.com/en/articles/14729294-open-claude-desktop-with-a-link
const LONGEST: usize = 14_000;

/// Without the text of the meeting: it would be sent to the page and stay in the history of the browser.
const PAGE: &str = "https://claude.ai/new";

/// What the user finds in Claude
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// Everything is in the message box.
    Filled,
    /// The request is there, and the meeting is on the clipboard.
    Paste,
    /// An empty chat in the browser, with everything on the clipboard
    Browser,
}

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    way: Way,
    copied: Option<String>,
    link: String,
}

/// A new chat with this text, or `None` if it is too long.
///
/// A link to a chat takes only text, see the article at `LONGEST`: files are for Cowork and Claude Code. A file that is
/// opened with the app does not help either: whoever has Cowork gets a task there, and nobody gets the request with it. So
/// a long meeting is pasted.
///
/// Not documented, but so in version 20.3155.2: `surface=chat` keeps the text out of Cowork, a text that begins with "/"
/// is a command, and a long text that is pasted becomes an attachment.
fn link(text: &str) -> Option<String> {
    let link = Url::parse_with_params("claude://claude.ai/new", [("q", text), ("surface", "chat")]);
    link.ok().filter(|_| text.encode_utf16().count() <= LONGEST).map(String::from)
}

fn plan(has_app: bool, whole: String, request: &str, meeting: String) -> Plan {
    let link = |text: &str| if has_app { link(text) } else { None };
    if let Some(link) = link(&whole) {
        Plan { way: Way::Filled, copied: None, link }
    } else if let Some(link) = link(request) {
        Plan { way: Way::Paste, copied: Some(meeting), link }
    } else {
        Plan { way: Way::Browser, copied: Some(whole), link: PAGE.to_string() }
    }
}

/// What the user had copied is gone if the meeting is on the clipboard, also when nothing opened.
fn failure(way: &Way, error: String) -> String {
    if *way == Way::Filled { error } else { format!("The meeting is on the clipboard. {error}") }
}

/// `whole` is the request with the meeting. If that is too long, `request` says that `meeting` is pasted. The texts are
/// written in lib/discussInClaude.ts.
#[command]
pub async fn discuss_in_claude(whole: String, request: String, meeting: String) -> Result<Way, String> {
    #[cfg(target_os = "macos")]
    {
        let Plan { way, copied, link } = plan(app::is_there(APP, FIRST_THAT_WAITS), whole, &request, meeting);
        if let Some(text) = copied {
            // Programs that keep a history of the clipboard skip it
            crate::dictation::macos::copy(&text, true);
        }
        let opened = if way == Way::Browser {
            crate::api::api::open_external_url(link).await
        } else {
            let is_open = tokio::task::spawn_blocking(move || app::open(APP, &link)).await.unwrap_or(false);
            is_open.then_some(()).ok_or_else(|| "The Claude app did not open.".to_string())
        };
        opened.map_err(|error| failure(&way, error))?;
        Ok(way)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (plan(false, whole, &request, meeting), failure, APP, FIRST_THAT_WAITS);
        Err("This works only on macOS.".to_string())
    }
}

/// recording-window/Programs.swift
#[cfg(target_os = "macos")]
mod app {
    use std::ffi::{c_char, CString};

    extern "C" {
        fn has_program(id: *const c_char, version: *const c_char) -> bool;
        fn open_link_in(id: *const c_char, link: *const c_char) -> bool;
    }

    /// In this version or a later one
    pub fn is_there(id: &str, version: &str) -> bool {
        let (Ok(id), Ok(version)) = (CString::new(id), CString::new(version)) else { return false };
        unsafe { has_program(id.as_ptr(), version.as_ptr()) }
    }

    /// Waits until the program is open, so not on a thread that must not wait.
    pub fn open(id: &str, link: &str) -> bool {
        let (Ok(id), Ok(link)) = (CString::new(id), CString::new(link)) else { return false };
        unsafe { open_link_in(id.as_ptr(), link.as_ptr()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned(has_app: bool, whole: &str) -> Plan {
        plan(has_app, whole.to_string(), "Request", "Meeting".to_string())
    }

    /// What Claude reads in the link
    fn asked(link: &str) -> Vec<(String, String)> {
        let link = Url::parse(link).unwrap();
        assert_eq!((link.scheme(), link.host_str(), link.path()), ("claude", Some("claude.ai"), "/new"));
        link.query_pairs().into_owned().collect()
    }

    fn chat_with(text: &str) -> Vec<(String, String)> {
        vec![("q".into(), text.into()), ("surface".into(), "chat".into())]
    }

    #[test]
    fn a_short_meeting_is_in_the_link_as_it_was_written() {
        let whole = "О встрече: «a&b=c» #1, 100% + 5?\n\n[00:01] Анна: да 👍";
        let plan = planned(true, whole);
        assert_eq!((&plan.way, &plan.copied), (&Way::Filled, &None));
        assert_eq!(asked(&plan.link), chat_with(whole));
    }

    #[test]
    fn a_long_meeting_is_pasted_and_its_link_has_only_the_request() {
        // Two characters for JavaScript
        assert_eq!(planned(true, &"👍".repeat(LONGEST / 2)).way, Way::Filled);
        let plan = planned(true, &"👍".repeat(LONGEST / 2 + 1));
        assert_eq!((&plan.way, plan.copied.as_deref()), (&Way::Paste, Some("Meeting")));
        assert_eq!(asked(&plan.link), chat_with("Request"));
    }

    #[test]
    fn no_text_goes_into_the_link_of_the_page() {
        let expected = |whole: &str| Plan { way: Way::Browser, copied: Some(whole.to_string()), link: "https://claude.ai/new".to_string() };
        assert_eq!(planned(false, "Short"), expected("Short"));
        let long = "a".repeat(LONGEST + 1);
        assert_eq!(planned(false, &long), expected(&long));
        // A title can be endless
        assert_eq!(plan(true, long.clone(), &long, "Meeting".to_string()), expected(&long));
    }

    #[test]
    fn the_user_is_told_that_the_clipboard_has_changed_also_if_nothing_opened() {
        let told = |way| failure(&way, "No.".to_string());
        assert_eq!(told(Way::Filled), "No.");
        assert_eq!([Way::Paste, Way::Browser].map(told), ["The meeting is on the clipboard. No."; 2]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_an_app_that_is_new_enough_counts() {
        assert!(app::is_there("com.apple.finder", "1.1.2321"));
        assert!(!app::is_there("com.apple.finder", "9999.1"));
        assert!(!app::is_there("org.example.none", "0"));
    }
}
