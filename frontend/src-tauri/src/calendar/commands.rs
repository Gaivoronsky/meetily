//! Tauri commands of the calendar settings.

use super::Settings;
use serde::Serialize;
use tauri::{command, AppHandle, Manager, Runtime};

#[derive(Serialize)]
pub struct CalendarSettings {
    supported: bool,
    /// The user has refused the calendars
    denied: bool,
    #[serde(flatten)]
    settings: Settings,
}

#[command]
pub async fn get_calendar_settings<R: Runtime>(app: AppHandle<R>) -> Result<CalendarSettings, String> {
    let settings = Settings::load(&app.path().app_data_dir().map_err(|e| e.to_string())?);
    #[cfg(target_os = "macos")]
    let denied = super::macos::access(false).await == super::macos::Access::Denied;
    #[cfg(not(target_os = "macos"))]
    let denied = false;
    Ok(CalendarSettings { supported: cfg!(target_os = "macos"), denied, settings })
}

/// The first time macOS asks the user.
#[command]
pub async fn set_calendar_settings<R: Runtime>(app: AppHandle<R>, settings: Settings) -> Result<(), String> {
    settings.save(&app.path().app_data_dir().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    if (settings.reminds || settings.shows_next) && super::macos::access(true).await == super::macos::Access::Denied {
        let page = "x-apple.systempreferences:com.apple.preference.security?Privacy_Calendars";
        std::process::Command::new("open").arg(page).spawn().map_err(|e| e.to_string())?;
    }
    Ok(())
}
