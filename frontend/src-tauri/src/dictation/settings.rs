//! What the user chose for all dictations.

use super::modes::OtherSound;
use super::store;
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "dictation.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effects {
    Off,
    Soft,
    Classic,
    Mechanical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// A tap starts and stops, holding it talks until it is released
    pub shortcut: Option<String>,
    /// One more key for the same: "Fn", or "MetaRight" and the other modifiers with their side. With "*2" it is pressed
    /// twice.
    pub push_to_talk: Option<String>,
    /// And a button of the mouse: "Mouse3", "Mouse4" or "Mouse5"
    pub mouse_button: Option<String>,
    pub change_mode: Option<String>,
    /// Answers Claude Code by voice, while its card is on the screen
    pub answer: Option<String>,
    /// Ends a dictation without a text
    pub cancel: Option<String>,
    /// Ends a dictation, inserts the text and presses Return. Belongs to the other programs at all other times.
    pub send: Option<String>,
    /// One more key for the same, as `push_to_talk`. It can be the same key: one press ends the dictation then, and two
    /// also send it.
    pub send_key: Option<String>,
    /// The same if Shift is held when the text is inserted
    pub shift_sends: bool,
    pub effects: Effects,
    /// 0 to 1
    pub volume: f32,
    pub other_sound: OtherSound,
    pub auto_paste: bool,
    /// The window keeps the text until it is closed
    pub window_stays: bool,
    /// Key by key, for programs that take no paste. The clipboard is not used then.
    pub types_text: bool,
    /// What was copied before comes back after a paste
    pub keep_clipboard: bool,
    /// Clipboard managers may keep dictations
    pub clipboard_history: bool,
    /// Left Shift twice starts a dictation, and holding it draws on the screen
    pub draws: bool,
    /// Links may start and stop dictations. Any web page can open a link, so only if the user wants it.
    pub allow_links: bool,
    /// Days until a dictation is deleted
    pub keep_days: Option<u32>,
    /// How long a model on this computer stays in the memory after its last use
    pub keep_model_seconds: u64,
    /// The input volume goes up during a dictation, if the microphone is the one of the system
    pub raises_microphone: bool,
    /// Names of microphones. Those that are there are used before the one of the system, for meetings too.
    pub starred_microphones: Vec<String>,
    /// These are never used by themselves, and not offered.
    pub hidden_microphones: Vec<String>,
    /// A click on the icon in the menu bar dictates, and the other mouse button opens the menu
    pub menu_bar_dictates: bool,
    pub shows_in_dock: bool,
}

impl Effects {
    pub fn name(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Soft => Some("soft"),
            Self::Classic => Some("classic"),
            Self::Mechanical => Some("mechanical"),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcut: Some("alt+Space".to_string()),
            push_to_talk: None,
            mouse_button: None,
            change_mode: Some("alt+shift+KeyK".to_string()),
            answer: Some("alt+shift+Space".to_string()),
            cancel: Some("Escape".to_string()),
            send: None,
            send_key: None,
            shift_sends: false,
            effects: Effects::Soft,
            volume: 0.7,
            other_sound: OtherSound::Pause,
            auto_paste: true,
            window_stays: false,
            types_text: false,
            keep_clipboard: true,
            clipboard_history: false,
            draws: false,
            allow_links: false,
            keep_days: None,
            keep_model_seconds: 5 * 60,
            raises_microphone: false,
            starred_microphones: Vec::new(),
            hidden_microphones: Vec::new(),
            menu_bar_dictates: false,
            shows_in_dock: true,
        }
    }
}

impl Settings {
    pub fn load(data_dir: &Path) -> anyhow::Result<Self> {
        let mut settings: Self = store::load(&data_dir.join(FILE))?.unwrap_or_default();
        // The button was one of the extra keys before it had a setting of its own
        if settings.mouse_button.is_none() && settings.push_to_talk.as_ref().is_some_and(|key| key.starts_with("Mouse")) {
            settings.mouse_button = settings.push_to_talk.take();
        }
        Ok(settings)
    }

    /// Whether the extra key is a modifier that is pressed once. A shortcut of another program can begin with it too.
    pub fn has_lone_key(&self) -> bool {
        self.push_to_talk.as_ref().is_some_and(|key| !key.ends_with("*2"))
    }

    /// Whether the second press of the extra key sends
    pub fn sends_with_extra_key(&self) -> bool {
        self.push_to_talk.as_deref().zip(self.send_key.as_deref()).is_some_and(|(key, send)| send.strip_suffix("*2") == Some(key))
    }

    /// Whether the start and the end can be heard
    pub fn has_effects(&self) -> bool {
        self.effects != Effects::Off && self.volume > 0.0
    }

    /// Which of the microphones that are there is used if the user has chosen none. `None`: the one of the system.
    pub fn microphone<'a>(&self, there: &'a [String], of_system: Option<&str>) -> Option<&'a String> {
        let starred = self.starred_microphones.iter().find_map(|starred| there.iter().find(|name| *name == starred && !self.hides(name)));
        starred.or_else(|| of_system.filter(|name| self.hides(name)).and_then(|_| there.iter().find(|name| !self.hides(name))))
    }

    /// Never used by itself, if there is another one
    pub fn hides(&self, microphone: &str) -> bool {
        self.hidden_microphones.iter().any(|hidden| hidden == microphone)
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        store::save(&data_dir.join(FILE), self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_values_get_defaults_and_a_shortcut_can_be_off() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), Settings::default());
        assert!(!Settings::default().allow_links);
        std::fs::write(dir.path().join(FILE), r#"{ "shortcut": null, "volume": 0.2 }"#).unwrap();
        let expected = Settings { shortcut: None, volume: 0.2, ..Default::default() };
        assert_eq!(Settings::load(dir.path()).unwrap(), expected);
    }

    #[test]
    fn a_button_of_the_mouse_moves_to_its_own_setting() {
        let dir = tempfile::tempdir().unwrap();
        let load = |json: &str| {
            std::fs::write(dir.path().join(FILE), json).unwrap();
            let settings = Settings::load(dir.path()).unwrap();
            (settings.push_to_talk, settings.mouse_button)
        };
        let some = |key: &str| Some(key.to_string());
        assert_eq!(load(r#"{ "push_to_talk": "Mouse4" }"#), (None, some("Mouse4")));
        assert_eq!(load(r#"{ "push_to_talk": "MetaRight" }"#), (some("MetaRight"), None));
        assert_eq!(load(r#"{ "push_to_talk": "Fn", "mouse_button": "Mouse3" }"#), (some("Fn"), some("Mouse3")));
    }

    #[test]
    fn one_key_can_end_and_send() {
        let of = |key: &str, send: &str| Settings { push_to_talk: Some(key.into()), send_key: Some(send.into()), ..Default::default() };
        assert!(of("MetaRight", "MetaRight*2").sends_with_extra_key());
        assert!(!of("MetaRight", "AltRight*2").sends_with_extra_key());
        assert!(!of("MetaRight*2", "MetaRight*2").sends_with_extra_key());
        assert!(!Settings { send_key: None, ..of("MetaRight", "") }.sends_with_extra_key());
    }

    #[test]
    fn starred_microphones_go_first() {
        let there: Vec<String> = ["Mac", "Headset", "Camera"].map(String::from).to_vec();
        let of = |starred: &[&str], hidden: &[&str]| {
            let list = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
            let settings = Settings { starred_microphones: list(starred), hidden_microphones: list(hidden), ..Default::default() };
            settings.microphone(&there, Some("Mac")).cloned()
        };
        assert_eq!(of(&[], &[]), None);
        assert_eq!(of(&["Studio", "Headset"], &[]).as_deref(), Some("Headset"));
        assert_eq!(of(&["Headset"], &["Headset", "Mac"]).as_deref(), Some("Camera"));
        assert_eq!(of(&[], &["Camera"]), None);
    }
}
