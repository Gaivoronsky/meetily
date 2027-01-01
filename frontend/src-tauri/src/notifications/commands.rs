//! Tauri commands of the switch for the notifications.

use super::settings::{self, Settings};
use serde::Serialize;
use tauri::command;

#[derive(Serialize)]
pub struct NotificationSettings {
    enabled: bool,
    /// The user has refused them in macOS, or has turned their banners off
    denied: bool,
}

#[command]
pub async fn get_notification_settings() -> Result<NotificationSettings, String> {
    let enabled = Settings::load().map_err(|e| e.to_string())?.is_on();
    #[cfg(target_os = "macos")]
    let denied = super::macos::access(false).await == super::macos::Access::Denied;
    #[cfg(not(target_os = "macos"))]
    let denied = false;
    Ok(NotificationSettings { enabled, denied })
}

/// The first time macOS asks the user. The choice is saved before, and this returns only after the answer, which can take long.
#[command]
pub async fn set_notification_settings(enabled: bool) -> Result<(), String> {
    settings::switch(enabled).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    if enabled {
        super::macos::access(true).await;
    }
    Ok(())
}
