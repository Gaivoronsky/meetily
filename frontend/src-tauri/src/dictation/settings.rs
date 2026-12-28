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
    /// One more key for the same: "MetaRight", "AltRight", "ControlRight", "Fn", "Mouse3", "Mouse4" or "Mouse5"
    pub push_to_talk: Option<String>,
    pub change_mode: Option<String>,
    /// Answers Claude Code by voice, while its card is on the screen
    pub answer: Option<String>,
    /// Ends a dictation, inserts the text and presses Return. Belongs to the other programs at all other times.
    pub send: Option<String>,
    /// The same if Shift is held when the text is inserted
    pub shift_sends: bool,
    pub effects: Effects,
    /// 0 to 1
    pub volume: f32,
    pub other_sound: OtherSound,
    pub auto_paste: bool,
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
            change_mode: Some("alt+shift+KeyK".to_string()),
            answer: Some("alt+shift+Space".to_string()),
            send: None,
            shift_sends: false,
            effects: Effects::Soft,
            volume: 0.7,
            other_sound: OtherSound::Pause,
            auto_paste: true,
            types_text: false,
            keep_clipboard: true,
            clipboard_history: false,
            draws: false,
            allow_links: false,
            keep_days: None,
        }
    }
}

impl Settings {
    pub fn load(data_dir: &Path) -> anyhow::Result<Self> {
        Ok(store::load(&data_dir.join(FILE))?.unwrap_or_default())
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
}
