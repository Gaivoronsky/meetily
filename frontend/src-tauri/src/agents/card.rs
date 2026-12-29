//! The card in Swift: recording-window/AgentCard.swift

use super::request::Choice;
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, CStr, CString};
use std::sync::{mpsc, OnceLock};

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: u64,
    /// Its name
    pub agent: &'static str,
    /// Which of several questions
    pub step: usize,
    /// "finished", "permission", "question", "failed" or "waits"
    pub kind: &'static str,
    /// Otherwise the card only tells something
    pub takes_answer: bool,
    pub title: String,
    pub folder: String,
    /// The bundle identifier of the program with the session
    pub program: String,
    /// The agent tells which session it is, so that this one can be silent
    pub has_session: bool,
    /// The folder where the session was started, or empty
    pub project: String,
    pub text: String,
    pub options: Vec<Choice>,
    /// More than one option can be chosen
    pub many: bool,
    /// What "Allow this session" allows besides. Without them there is no such button.
    pub grants: Vec<String>,
    /// The rules that "Always in this project" makes. Without them there is no such button.
    pub rules: Vec<String>,
    /// Where they are kept
    pub about_rules: &'static str,
    /// How many others wait behind it
    pub more: usize,
    pub is_answering: bool,
    /// Starts an answer by voice
    pub shortcut: Option<String>,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CardEvent {
    /// Another program has come to the front
    Front { pid: i32 },
    Close { id: u64 },
    Allow { id: u64 },
    AllowForSession { id: u64 },
    AllowInProject { id: u64 },
    Deny { id: u64 },
    Text { id: u64, text: String },
    Speak { id: u64 },
    /// No more cards from this session, until Meetily ends
    SilenceSession { id: u64 },
    /// No more cards from this project
    SilenceProject { id: u64 },
}

extern "C" {
    fn agent_card_start(on_event: extern "C" fn(*const c_char));
    fn agent_card_show(json: *const c_char);
    fn agent_program(pids: *const i32, count: i32) -> *mut c_char;
    fn agent_browser(pid: *mut i32) -> *mut c_char;
    fn dictation_free(text: *mut c_char);
}

static EVENTS: OnceLock<mpsc::Sender<CardEvent>> = OnceLock::new();

/// Swift calls this on the main thread, which the desk must not hold up.
extern "C" fn on_event(json: *const c_char) {
    if json.is_null() {
        return;
    }
    match serde_json::from_str(&unsafe { CStr::from_ptr(json) }.to_string_lossy()) {
        Ok(event) => {
            if let Some(events) = EVENTS.get() {
                let _ = events.send(event);
            }
        }
        Err(e) => log::error!("The card of Claude Code sent an unknown event: {}", e),
    }
}

/// `handle` gets the events one after another, in their order.
pub fn start(handle: fn(CardEvent)) {
    let (events, waiting) = mpsc::channel();
    if EVENTS.set(events).is_err() {
        return;
    }
    std::thread::spawn(move || waiting.into_iter().for_each(handle));
    unsafe { agent_card_start(on_event) };
}

pub fn show(view: Option<&View>) {
    let json = view.and_then(|view| serde_json::to_string(view).ok()).unwrap_or_else(|| "null".into());
    // JSON has no zero in it
    if let Ok(json) = CString::new(json) {
        unsafe { agent_card_show(json.as_ptr()) };
    }
}

/// The bundle identifier of the first program with windows among these processes
pub fn program_of(pids: &[i32]) -> Option<String> {
    take(unsafe { agent_program(pids.as_ptr(), pids.len() as i32) })
}

/// The bundle identifier of the browser that opens pages, and its process if it runs
pub fn browser() -> Option<(String, Option<i32>)> {
    let mut pid = 0;
    let id = take(unsafe { agent_browser(&mut pid) })?;
    Some((id, (pid > 0).then_some(pid)))
}

/// A text that Swift has made
fn take(id: *mut c_char) -> Option<String> {
    if id.is_null() {
        return None;
    }
    let owned = unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned();
    unsafe { dictation_free(id) };
    Some(owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_of_the_card_are_understood() {
        let read = |json: &str| serde_json::from_str::<CardEvent>(json).unwrap();
        assert_eq!(read(r#"{"type":"front","pid":5}"#), CardEvent::Front { pid: 5 });
        assert_eq!(read(r#"{"type":"allowForSession","id":2}"#), CardEvent::AllowForSession { id: 2 });
        assert_eq!(read(r#"{"type":"allowInProject","id":2}"#), CardEvent::AllowInProject { id: 2 });
        assert_eq!(read(r#"{"type":"text","id":2,"text":"yes"}"#), CardEvent::Text { id: 2, text: "yes".into() });
        assert_eq!(read(r#"{"type":"speak","id":3}"#), CardEvent::Speak { id: 3 });
        assert_eq!(read(r#"{"type":"silenceSession","id":4}"#), CardEvent::SilenceSession { id: 4 });
        assert_eq!(read(r#"{"type":"silenceProject","id":4}"#), CardEvent::SilenceProject { id: 4 });
    }
}
