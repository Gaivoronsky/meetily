//! What Rust and the window tell each other, as JSON.

use super::settings::{Position, Style};
use super::state::Phase;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Template {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Meeting,
    Dictation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Captured {
    /// The text that was selected when the dictation began
    Selected,
    /// The text on the clipboard
    Copied,
}

/// Everything the window shows, except the wave and the text
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View<'a> {
    /// A dictation has modes where a meeting has templates
    pub kind: Kind,
    pub style: Style,
    pub keep_on_screen: bool,
    /// The main window is in front and shows the same
    pub makes_room: bool,
    pub live_text: bool,
    pub phase: Phase,
    /// Instead of the usual title of a failure
    pub title: Option<&'a str>,
    pub message: Option<&'a str>,
    /// `message` is the text of a dictation, and nothing has failed
    pub is_text: bool,
    /// There is no model to transcribe with, and a button opens the choice
    pub offers_models: bool,
    /// The button downloads the usual one instead, with so many MB
    pub download_mb: Option<u32>,
    /// The failure is not about the start
    pub saving_failed: bool,
    /// Seconds without pauses. The window counts on.
    pub elapsed: f64,
    /// The devices still open after a pause, and the window does not count yet
    pub time_stands: bool,
    pub mic_silent: bool,
    /// Shown at the button
    pub shortcut: Option<&'a str>,
    /// Ends a dictation without a text, in every program
    pub cancel_shortcut: Option<&'a str>,
    /// Works whatever the window shows
    pub meeting_shortcut: Option<&'a str>,
    /// Counts the meetings
    pub meeting: u32,
    pub templates: &'a [Template],
    pub template: &'a str,
    /// Of dictation, for the window without a recording. It offers both.
    pub modes: &'a [Template],
    pub mode: &'a str,
    /// Starts a dictation
    pub dictation_shortcut: Option<&'a str>,
    /// The list is open, and this one is marked, because the keys for the next one are held
    pub choosing: Option<&'a str>,
    /// The list is open, because the user has asked for it at the pill
    pub is_list_open: bool,
    /// The program or the site where a dictation began, if its mode looks at it
    pub place: Option<&'a str>,
    /// What the language model gets besides the words. Only that it is there: the texts stay in Rust.
    pub captured: &'a [Captured],
    /// How much of a long dictation is written down, in percent
    pub progress: Option<u8>,
    pub classic_position: Option<Position>,
    pub mini_position: Option<Position>,
}

/// What the user does in the window or with the shortcut
#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Request {
    /// A recording
    Start,
    /// A dictation
    Dictate,
    /// The list of the modes of dictation
    ShowModes,
    Stop,
    /// The shortcut of meetings while a dictation is shown
    ToggleMeeting,
    Pause,
    Resume,
    Cancel,
    OpenSettings,
    /// The settings of the transcription models
    OpenModels,
    /// The usual one, whose size was at the button
    DownloadModel,
    OpenMeetings,
    OpenDictations,
    Dismiss,
    /// The text that the window shows
    Copy,
    /// Esc in the list that the keys have opened
    StopChoosing,
    /// The main window goes into the Dock
    Minimized,
    Style { value: Style },
    /// Only for the next recording or the one that runs, without a change of the settings
    Size { value: Style },
    LiveText { value: bool },
    Template { value: String },
    /// The mode of the next dictations, chosen without one
    Mode { value: String },
    Position { style: Style, x: f64, y: f64 },
}

/// A request and what the window showed then. It may have changed on the way.
#[derive(Debug, PartialEq, Deserialize)]
pub struct Asked {
    pub kind: Kind,
    #[serde(flatten)]
    pub request: Request,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_state_has_the_agreed_shape() {
        let view = View {
            kind: Kind::Meeting,
            title: None,
            style: Style::Classic,
            keep_on_screen: false,
            makes_room: true,
            live_text: false,
            phase: Phase::Recording,
            message: None,
            is_text: false,
            offers_models: true,
            download_mb: Some(670),
            saving_failed: false,
            elapsed: 12.5,
            time_stands: true,
            mic_silent: false,
            shortcut: Some("alt+shift+KeyR"),
            cancel_shortcut: None,
            meeting_shortcut: Some("alt+shift+KeyR"),
            meeting: 2,
            templates: &[Template { id: "standard_meeting".into(), name: "Standard Meeting".into() }],
            template: "standard_meeting",
            modes: &[Template { id: "default".into(), name: "Voice to text".into() }],
            mode: "default",
            dictation_shortcut: Some("alt+Space"),
            choosing: None,
            is_list_open: false,
            place: Some("mail.example.com"),
            captured: &[Captured::Selected, Captured::Copied],
            progress: Some(45),
            classic_position: Some(Position { x: 0.5, y: 0.1 }),
            mini_position: None,
        };
        let agreed = json!({
            "kind": "meeting", "title": null, "style": "classic", "keepOnScreen": false, "makesRoom": true, "liveText": false,
            "phase": "recording", "message": null, "isText": false, "offersModels": true, "downloadMb": 670, "savingFailed": false, "elapsed": 12.5,
            "timeStands": true, "micSilent": false, "shortcut": "alt+shift+KeyR", "cancelShortcut": null,
            "meetingShortcut": "alt+shift+KeyR", "meeting": 2,
            "templates": [{ "id": "standard_meeting", "name": "Standard Meeting" }], "template": "standard_meeting", "choosing": null,
            "modes": [{ "id": "default", "name": "Voice to text" }], "mode": "default", "dictationShortcut": "alt+Space",
            "isListOpen": false, "place": "mail.example.com", "captured": ["selected", "copied"], "progress": 45,
            "classicPosition": { "x": 0.5, "y": 0.1 }, "miniPosition": null
        });
        assert_eq!(serde_json::to_value(view).unwrap(), agreed);
    }

    #[test]
    fn all_requests_are_understood() {
        let read = |json: &str| serde_json::from_str::<Request>(json).unwrap();
        for (name, request) in [
            ("start", Request::Start),
            ("dictate", Request::Dictate),
            ("showModes", Request::ShowModes),
            ("stop", Request::Stop),
            ("toggleMeeting", Request::ToggleMeeting),
            ("pause", Request::Pause),
            ("resume", Request::Resume),
            ("cancel", Request::Cancel),
            ("openSettings", Request::OpenSettings),
            ("openModels", Request::OpenModels),
            ("downloadModel", Request::DownloadModel),
            ("minimized", Request::Minimized),
            ("openMeetings", Request::OpenMeetings),
            ("openDictations", Request::OpenDictations),
            ("dismiss", Request::Dismiss),
            ("copy", Request::Copy),
            ("stopChoosing", Request::StopChoosing),
        ] {
            assert_eq!(read(&format!(r#"{{"type":"{name}"}}"#)), request);
        }
        assert_eq!(read(r#"{"type":"style","value":"mini"}"#), Request::Style { value: Style::Mini });
        assert_eq!(read(r#"{"type":"liveText","value":true}"#), Request::LiveText { value: true });
        assert_eq!(read(r#"{"type":"template","value":"id"}"#), Request::Template { value: "id".into() });
        assert_eq!(read(r#"{"type":"mode","value":"id"}"#), Request::Mode { value: "id".into() });
        assert_eq!(read(r#"{"type":"size","value":"classic"}"#), Request::Size { value: Style::Classic });
        assert_eq!(
            read(r#"{"type":"position","style":"mini","x":0.5,"y":0.95}"#),
            Request::Position { style: Style::Mini, x: 0.5, y: 0.95 }
        );
        assert_eq!(
            serde_json::from_str::<Asked>(r#"{"type":"position","style":"mini","x":0,"y":1,"kind":"dictation"}"#).unwrap(),
            Asked { kind: Kind::Dictation, request: Request::Position { style: Style::Mini, x: 0.0, y: 1.0 } }
        );
        // The pill sticks to the edges, and Swift writes 1.0 as 1
        assert_eq!(
            read(r#"{"type":"position","style":"mini","x":0,"y":1}"#),
            Request::Position { style: Style::Mini, x: 0.0, y: 1.0 }
        );
    }
}
