//! What the pages show of dictations before they are in the history: one that is being spoken, and a company that does not
//! answer. Nothing of it is stored.

use super::SLOW;
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::command;

/// Its payload is `Live`
pub const CHANGED: &str = "live-dictation";

/// The devices of a dictation are about to open. That can take a second, and what Tandem plays until then would be in the first
/// moments of it. After that comes `CHANGED` with this dictation, or `NOT_STARTED`.
pub const STARTING: &str = "dictation-starting";
pub const NOT_STARTED: &str = "dictation-cancelled";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Listening {
    #[serde(skip)]
    id: u64,
    pub mode_name: String,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Live {
    /// Never what is said
    listening: Option<Listening>,
    /// The company that has not answered for a while
    slow: Option<&'static str>,
}

static LISTENING: Mutex<Option<Listening>> = Mutex::new(None);

pub fn now() -> Live {
    let listening = LISTENING.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Live { listening, slow: *SLOW.lock().unwrap_or_else(|e| e.into_inner()) }
}

/// For a page that opens in the middle of it
#[command]
pub async fn get_live_dictation() -> Live {
    now()
}

/// As long as it lives, the pages show a dictation that is being spoken.
pub struct Shown {
    id: u64,
    tell: Box<dyn Fn(Live) + Send + Sync>,
}

impl Shown {
    pub fn new(mode_name: String, app_id: Option<String>, app_name: Option<String>, tell: impl Fn(Live) + Send + Sync + 'static) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        *LISTENING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Listening { id, mode_name, app_id, app_name });
        tell(now());
        Self { id, tell: Box::new(tell) }
    }

    /// The user has chosen another mode.
    pub fn rename(&self, mode_name: &str) {
        self.change(|own| own.as_mut().unwrap().mode_name = mode_name.to_string());
    }

    /// Nothing if the next dictation has begun: it stands there now.
    fn change(&self, change: impl FnOnce(&mut Option<Listening>)) {
        let mut listening = LISTENING.lock().unwrap_or_else(|e| e.into_inner());
        if listening.as_ref().is_none_or(|listening| listening.id != self.id) {
            return;
        }
        change(&mut listening);
        drop(listening);
        (self.tell)(now());
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.change(|own| *own = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn the_pages_hear_of_a_dictation_until_it_is_in_the_history() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let show = |mode: &str| {
            let told = told.clone();
            Shown::new(mode.into(), Some("com.apple.mail".into()), Some("Mail".into()), move |live| told.lock().unwrap().push(live.listening.map(|own| own.mode_name)))
        };
        let last = || told.lock().unwrap().last().cloned().unwrap();
        let first = show("Message");
        assert_eq!(serde_json::to_value(now()).unwrap()["listening"], serde_json::json!({ "mode_name": "Message", "app_id": "com.apple.mail", "app_name": "Mail" }));
        first.rename("Note");
        assert_eq!(last().as_deref(), Some("Note"));
        // The sound of the first one is still being saved when the next one begins
        let next = show("Mail");
        first.rename("Super");
        drop(first);
        assert_eq!(last().as_deref(), Some("Mail"));
        drop(next);
        assert_eq!((last(), now().listening), (None, None));
        assert_eq!(told.lock().unwrap().len(), 4);
    }
}
