//! Tauri commands of the call settings.

use super::settings::{MutedApp, Settings};
use crate::moved::other_at_login;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{command, AppHandle, Manager, Runtime};
use tauri_plugin_autostart::ManagerExt;

#[derive(Serialize)]
pub struct CallSettings {
    supported: bool,
    /// The user has decided before, or the installation is not new. If not, the first setup asks.
    chosen: bool,
    enabled: bool,
    automatic: bool,
    muted: Vec<MutedApp>,
    open_at_login: bool,
}

pub(super) fn data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| format!("Application data is unavailable: {}", e))
}

fn load(data_dir: &Path) -> Result<Settings, String> {
    Settings::load(data_dir).map_err(|e| format!("Failed to read the settings: {}", e))
}

fn change<R: Runtime>(app: &AppHandle<R>, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let data_dir = data_dir(app)?;
    let mut settings = load(&data_dir)?;
    change(&mut settings);
    settings.save(&data_dir).map_err(|e| format!("Failed to save the setting: {}", e))?;
    super::look_now();
    Ok(())
}

#[command]
pub async fn get_call_settings<R: Runtime>(app: AppHandle<R>) -> Result<CallSettings, String> {
    let data_dir = data_dir(&app)?;
    let settings = load(&data_dir)?;
    Ok(CallSettings {
        supported: super::is_supported(),
        chosen: Settings::is_chosen(&data_dir),
        enabled: settings.enabled,
        automatic: settings.automatic,
        muted: settings.muted,
        open_at_login: app.autolaunch().is_enabled().unwrap_or(false) && other_at_login(&app).is_none(),
    })
}

#[command]
pub async fn set_call_offers<R: Runtime>(app: AppHandle<R>, enabled: bool, automatic: bool) -> Result<(), String> {
    change(&app, |settings| (settings.enabled, settings.automatic) = (enabled, automatic))
}

/// Offer the calls of an app again.
#[command]
pub async fn unmute_call_app<R: Runtime>(app: AppHandle<R>, id: String) -> Result<(), String> {
    change(&app, |settings| settings.muted.retain(|muted| muted.id != id))
}

pub(super) fn mute<R: Runtime>(app: &AppHandle<R>, id: &str, name: &str) -> Result<(), String> {
    change(app, |settings| settings.mute(id, name))
}

#[command]
pub async fn set_open_at_login<R: Runtime>(app: AppHandle<R>, enabled: bool) -> Result<(), String> {
    if let Some(other) = other_at_login(&app) {
        return if enabled { Err(format!("Another app does that already: {}. Switch it off there first.", other.display())) } else { Ok(()) };
    }
    let autolaunch = app.autolaunch();
    if enabled { autolaunch.enable() } else { autolaunch.disable() }
        .map_err(|e| format!("Failed to change the login item: {}", e))
}
