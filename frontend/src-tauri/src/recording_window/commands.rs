//! Tauri commands of the recording window.

use super::levels;
use super::settings::{self, Choices};
use super::state::{Event, Saving};
use serde::Serialize;
use tauri::{command, AppHandle, Runtime};

#[derive(Serialize)]
pub struct WindowSettings {
    supported: bool,
    #[serde(flatten)]
    choices: Choices,
}

#[command]
pub async fn get_recording_window_settings<R: Runtime>(app: AppHandle<R>) -> Result<WindowSettings, String> {
    Ok(WindowSettings { supported: cfg!(target_os = "macos"), choices: settings::load(&app)?.choices })
}

#[command]
pub async fn set_recording_window_settings<R: Runtime>(app: AppHandle<R>, settings: Choices) -> Result<(), String> {
    settings::change(&app, |saved| saved.choices = settings).map(|_| ())
}

/// The settings wait for new keys. The current shortcut must not take them.
#[command]
pub async fn pause_recording_shortcut(paused: bool) {
    super::send(super::Message::PauseShortcut(paused));
}

/// While it is on, the page gets `recording-levels` ten times a second as long as something is recorded.
#[command]
pub async fn watch_recording_levels<R: Runtime>(app: AppHandle<R>, on: bool) {
    levels::watch(&app, on);
}

/// The page tells that its window is in front and shows a recording, if there is one, and also when that is over.
#[command]
pub async fn set_recording_in_front(on: bool) {
    super::set_in_front(on);
}

/// For a page that has just opened. The event `recording-microphone-silent` tells every change.
#[command]
pub async fn is_recording_microphone_silent() -> bool {
    super::is_microphone_silent()
}

/// The interface tells how the saving of a meeting goes.
#[command]
pub async fn set_recording_window_phase<R: Runtime>(app: AppHandle<R>, phase: Saving, message: Option<String>) {
    if matches!(phase, Saving::Idle | Saving::Failed) {
        crate::quit::saving_ended(&app, phase == Saving::Idle);
    }
    super::send(super::Message::Recording(Event::Saving(phase, message)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_have_the_agreed_shape() {
        let settings = WindowSettings { supported: true, choices: Choices::default() };
        let agreed = json!({
            "supported": true, "style": "classic", "keep_on_screen": false, "live_text": false,
            "shortcut": "alt+shift+KeyR", "template": "standard_meeting"
        });
        assert_eq!(serde_json::to_value(settings).unwrap(), agreed);
        let changed = json!({
            "style": "none", "keep_on_screen": true, "live_text": true, "shortcut": null, "template": "retrospective"
        });
        let choices: Choices = serde_json::from_value(changed.clone()).unwrap();
        assert_eq!(choices.shortcut, None);
        assert_eq!(serde_json::to_value(choices).unwrap(), changed);
        for phase in ["processing", "idle", "failed", "refused"] {
            serde_json::from_value::<Saving>(json!(phase)).unwrap();
        }
    }
}
