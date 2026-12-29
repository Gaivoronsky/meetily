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

/// Whether links may control dictation
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Links {
    Allowed,
    /// The first one asks the user
    NotAsked,
    Refused,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// A tap starts and stops, holding it talks until it is released
    pub shortcut: Option<String>,
    /// One more key for the same: "Fn", or "MetaRight" and the other modifiers with their side. With "*2" it is pressed
    /// twice. If there is a `toggle_key`, it only talks while it is held.
    pub push_to_talk: Option<String>,
    /// A key that only starts and stops. It can be that of `push_to_talk`, pressed twice.
    pub toggle_key: Option<String>,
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
    /// The user has answered whether they may, so no link asks again. See links.rs
    pub links_asked: bool,
    /// Days until a dictation is deleted
    pub keep_days: Option<u32>,
    /// How long a model on this computer stays in the memory after its last use
    pub keep_model_seconds: u64,
    /// The input volume goes up during a dictation, if the microphone is the one of the system
    pub raises_microphone: bool,
    /// A voice model does not get pauses of more than 2 seconds, and no silence at both ends.
    pub shortens_pauses: bool,
    /// Quiet speech gets louder before a voice model hears it.
    pub evens_loudness: bool,
    /// Names of microphones. Those that are there are used before the one of the system, for meetings too.
    pub starred_microphones: Vec<String>,
    /// IDs as in a mode, such as "localWhisper/small". They come first where a mode chooses its models.
    pub starred_models: Vec<String>,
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
            toggle_key: None,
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
            links_asked: false,
            keep_days: None,
            keep_model_seconds: 60,
            raises_microphone: false,
            shortens_pauses: true,
            evens_loudness: true,
            starred_microphones: Vec::new(),
            starred_models: Vec::new(),
            hidden_microphones: Vec::new(),
            menu_bar_dictates: false,
            shows_in_dock: false,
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

    /// Whether this extra key is a modifier that is pressed once. A shortcut of another program can begin with it too.
    pub fn is_lone_key(key: &Option<String>) -> bool {
        key.as_ref().is_some_and(|key| !key.ends_with("*2"))
    }

    /// Whether the second press of the extra key that starts and stops with a tap also sends
    pub fn sends_with_extra_key(&self) -> bool {
        is_second_press(self.toggle_key.as_ref().or(self.push_to_talk.as_ref()), self.send_key.as_ref())
    }

    /// Whether the key that is held to talk starts and stops when it is pressed twice
    pub fn toggles_with_held_key(&self) -> bool {
        is_second_press(self.push_to_talk.as_ref(), self.toggle_key.as_ref())
    }

    pub fn links(&self) -> Links {
        match (self.allow_links, self.links_asked) {
            (true, _) => Links::Allowed,
            (false, false) => Links::NotAsked,
            (false, true) => Links::Refused,
        }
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

/// "MetaRight" and "MetaRight*2"
fn is_second_press(key: Option<&String>, twice: Option<&String>) -> bool {
    key.zip(twice).is_some_and(|(key, twice)| twice.strip_suffix("*2") == Some(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_values_get_defaults_and_a_shortcut_can_be_off() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), Settings::default());
        assert!(!Settings::default().allow_links);
        assert_eq!((Settings::default().shows_in_dock, Settings::default().keep_model_seconds), (false, 60));
        std::fs::write(dir.path().join(FILE), r#"{ "shows_in_dock": true, "keep_model_seconds": 300 }"#).unwrap();
        let chosen = Settings::load(dir.path()).unwrap();
        assert_eq!((chosen.shows_in_dock, chosen.keep_model_seconds), (true, 300));
        std::fs::write(dir.path().join(FILE), r#"{ "shortcut": null, "volume": 0.2 }"#).unwrap();
        let expected = Settings { shortcut: None, volume: 0.2, ..Default::default() };
        assert_eq!(Settings::load(dir.path()).unwrap(), expected);
        // What earlier versions have always done, and an extra key that does both
        assert!(expected.shortens_pauses && expected.evens_loudness);
        std::fs::write(dir.path().join(FILE), r#"{ "push_to_talk": "MetaRight" }"#).unwrap();
        let settings = Settings::load(dir.path()).unwrap();
        assert_eq!((settings.push_to_talk.as_deref(), settings.toggle_key), (Some("MetaRight"), None));
    }

    #[test]
    fn links_ask_once_and_a_file_from_before_that_allows_no_more_than_it_did() {
        let dir = tempfile::tempdir().unwrap();
        let load = |json: &str| {
            std::fs::write(dir.path().join(FILE), json).unwrap();
            Settings::load(dir.path()).unwrap().links()
        };
        assert_eq!(Settings::default().links(), Links::NotAsked);
        assert_eq!(load(r#"{ "allow_links": false }"#), Links::NotAsked);
        assert_eq!(load(r#"{ "allow_links": true }"#), Links::Allowed);
        assert_eq!(load(r#"{ "allow_links": false, "links_asked": true }"#), Links::Refused);
        assert_eq!(load(r#"{ "allow_links": true, "links_asked": true }"#), Links::Allowed);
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
        // A key that is only held ends nothing with a tap
        let two = |toggle: &str, send: &str| Settings { toggle_key: Some(toggle.into()), ..of("MetaRight", send) };
        assert!(!two("Fn", "MetaRight*2").sends_with_extra_key() && two("Fn", "Fn*2").sends_with_extra_key());
        assert!(two("MetaRight*2", "Fn*2").toggles_with_held_key() && !two("Fn", "Fn*2").toggles_with_held_key());
        assert!(!of("MetaRight", "MetaRight*2").toggles_with_held_key());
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
