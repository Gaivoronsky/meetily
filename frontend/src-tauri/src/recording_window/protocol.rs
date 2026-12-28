//! What Rust and the window tell each other, as JSON.

use super::settings::{Position, Style};
use super::state::Phase;
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct Template {
    pub id: String,
    pub name: String,
}

/// Everything the window shows, except the wave and the text
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View<'a> {
    pub style: Style,
    pub keep_on_screen: bool,
    pub live_text: bool,
    pub phase: Phase,
    pub message: Option<&'a str>,
    /// The failure is not about the start
    pub saving_failed: bool,
    /// Seconds without pauses. The window counts on.
    pub elapsed: f64,
    pub mic_silent: bool,
    pub shortcut: Option<&'a str>,
    pub templates: &'a [Template],
    pub template: &'a str,
    pub classic_position: Option<Position>,
    pub mini_position: Option<Position>,
}

/// What the user does in the window or with the shortcut
#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Request {
    Start,
    Stop,
    Pause,
    Resume,
    Cancel,
    OpenSettings,
    OpenMeetings,
    Dismiss,
    Style { value: Style },
    LiveText { value: bool },
    Template { value: String },
    Position { style: Style, x: f64, y: f64 },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_state_has_the_agreed_shape() {
        let view = View {
            style: Style::Classic,
            keep_on_screen: false,
            live_text: false,
            phase: Phase::Recording,
            message: None,
            saving_failed: false,
            elapsed: 12.5,
            mic_silent: false,
            shortcut: Some("alt+shift+KeyR"),
            templates: &[Template { id: "standard_meeting".into(), name: "Standard Meeting".into() }],
            template: "standard_meeting",
            classic_position: Some(Position { x: 0.5, y: 0.1 }),
            mini_position: None,
        };
        let agreed = json!({
            "style": "classic", "keepOnScreen": false, "liveText": false,
            "phase": "recording", "message": null, "savingFailed": false, "elapsed": 12.5,
            "micSilent": false, "shortcut": "alt+shift+KeyR",
            "templates": [{ "id": "standard_meeting", "name": "Standard Meeting" }], "template": "standard_meeting",
            "classicPosition": { "x": 0.5, "y": 0.1 }, "miniPosition": null
        });
        assert_eq!(serde_json::to_value(view).unwrap(), agreed);
    }

    #[test]
    fn all_requests_are_understood() {
        let read = |json: &str| serde_json::from_str::<Request>(json).unwrap();
        for (name, request) in [
            ("start", Request::Start),
            ("stop", Request::Stop),
            ("pause", Request::Pause),
            ("resume", Request::Resume),
            ("cancel", Request::Cancel),
            ("openSettings", Request::OpenSettings),
            ("openMeetings", Request::OpenMeetings),
            ("dismiss", Request::Dismiss),
        ] {
            assert_eq!(read(&format!(r#"{{"type":"{name}"}}"#)), request);
        }
        assert_eq!(read(r#"{"type":"style","value":"mini"}"#), Request::Style { value: Style::Mini });
        assert_eq!(read(r#"{"type":"liveText","value":true}"#), Request::LiveText { value: true });
        assert_eq!(read(r#"{"type":"template","value":"id"}"#), Request::Template { value: "id".into() });
        assert_eq!(
            read(r#"{"type":"position","style":"mini","x":0.5,"y":0.95}"#),
            Request::Position { style: Style::Mini, x: 0.5, y: 0.95 }
        );
        // The pill sticks to the edges, and Swift writes 1.0 as 1
        assert_eq!(
            read(r#"{"type":"position","style":"mini","x":0,"y":1}"#),
            Request::Position { style: Style::Mini, x: 0.0, y: 1.0 }
        );
    }
}
