//! What the user chose for the recording window.

use crate::settings_files;
use crate::summary::templates::id_now;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, Runtime};

const FILE: &str = "recording-window.json";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    #[default]
    Classic,
    Mini,
    None,
}

/// What the settings of the app show
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    pub style: Style,
    /// The pill also stays without a recording
    pub keep_on_screen: bool,
    /// The last phrases instead of the wave
    pub live_text: bool,
    /// `None` if it is turned off
    pub shortcut: Option<String>,
    /// For the next summaries
    pub template: String,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            style: Style::default(),
            keep_on_screen: false,
            live_text: false,
            shortcut: Some("alt+shift+KeyR".to_string()),
            template: "standard_meeting".to_string(),
        }
    }
}

/// The center of the window as a part of the visible area of its screen, from the lower left corner
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(flatten)]
    pub choices: Choices,
    pub classic_position: Option<Position>,
    pub mini_position: Option<Position>,
}

impl Settings {
    pub fn load(data_dir: &Path) -> anyhow::Result<Self> {
        let mut settings: Self = settings_files::load_or_last(&data_dir.join(FILE))?;
        settings.choices.template = id_now(&settings.choices.template).to_string();
        Ok(settings)
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        settings_files::save(&data_dir.join(FILE), self)
    }

    pub fn moved(&mut self, style: Style, position: Position) {
        match style {
            Style::Classic => self.classic_position = Some(position),
            Style::Mini => self.mini_position = Some(position),
            Style::None => {}
        }
    }
}

pub(super) fn load<R: Runtime>(app: &AppHandle<R>) -> Result<Settings, String> {
    let data_dir = app.path().app_data_dir().map_err(|e| format!("Application data is unavailable: {}", e))?;
    Settings::load(&data_dir).map_err(|e| format!("Failed to read the settings: {}", e))
}

/// Change the saved settings and tell the window.
pub(super) fn change<R: Runtime>(app: &AppHandle<R>, change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
    // The window and the settings of the app change the same file
    static CHANGING: Mutex<()> = Mutex::new(());
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = app.path().app_data_dir().map_err(|e| format!("Application data is unavailable: {}", e))?;
    let mut settings = Settings::load(&data_dir).map_err(|e| format!("Failed to read the settings: {}", e))?;
    change(&mut settings);
    settings.save(&data_dir).map_err(|e| format!("Failed to save the setting: {}", e))?;
    super::send(super::Message::Settings(settings.clone()));
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings::load(dir.path()).unwrap();
        assert_eq!(settings, Settings::default());
        settings.choices.style = Style::Mini;
        settings.choices.shortcut = None;
        settings.moved(Style::Mini, Position { x: 0.5, y: 0.95 });
        settings.moved(Style::None, Position { x: 0.1, y: 0.1 });
        settings.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), settings);
        assert_eq!(settings.classic_position, None);
    }

    #[test]
    fn missing_values_get_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let load = |content: &str| {
            std::fs::write(dir.path().join(FILE), content).unwrap();
            Settings::load(dir.path()).unwrap()
        };
        let older = load(r#"{ "style": "none", "classic_position": { "x": 0.5, "y": 0.1 }, "gone": 1 }"#);
        assert_eq!(older.choices, Choices { style: Style::None, ..Default::default() });
        assert_eq!(older.classic_position, Some(Position { x: 0.5, y: 0.1 }));
        // There is no such template any more
        assert_eq!(load(r#"{ "template": "action_items" }"#).choices.template, "standard_meeting");
    }

    #[test]
    fn a_move_of_the_window_does_not_end_a_damaged_file() {
        let dir = tempfile::tempdir().unwrap();
        let cut = r#"{ "style": "none", "shortcut": "alt+KeyW", "temp"#;
        std::fs::write(dir.path().join(FILE), cut).unwrap();
        let mut settings = Settings::load(dir.path()).unwrap();
        assert_eq!(settings, Settings::default());
        settings.moved(Style::Classic, Position { x: 0.5, y: 0.1 });
        settings.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), settings);
        assert_eq!(std::fs::read_to_string(dir.path().join(format!("{FILE}.damaged"))).unwrap(), cut);
        // From now on there is a state to go back to
        std::fs::write(dir.path().join(FILE), cut).unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), settings);
    }
}
