//! Settings that begin again with their defaults if their file is damaged. The damaged file is kept beside the new one,
//! and the interface tells it once. The defaults allow nothing: no Claude, no calendar and no recording by itself.
//!
//! The files of dictation are not among them. They take work to write, so nothing replaces them, see dictation/store.rs.

use crate::dictation::store;
use anyhow::Result;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use tauri::{command, AppHandle, Emitter, Manager};

const DAMAGED: &str = "damaged-settings";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Damaged {
    /// Its usual name, which the interface knows
    file: String,
    /// Where it is now
    kept_as: String,
}

static APP: OnceLock<AppHandle> = OnceLock::new();
/// What the interface has not told yet
static NOT_TOLD: Mutex<Vec<Damaged>> = Mutex::new(Vec::new());

/// Nobody writes a new file while a damaged one gets another name
fn lock() -> MutexGuard<'static, ()> {
    static CHANGING: Mutex<()> = Mutex::new(());
    CHANGING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Call it before anything else reads settings. The stores of the Tauri plugin begin empty if they cannot read their file,
/// and write over it later. The others are looked at here so that the user learns it now, and not when he needs them.
pub fn start(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let Ok(dir) = app.path().app_data_dir() else { return };
    check::<crate::audio::recording_preferences::Stored>(&dir.join("recording_preferences.json"));
    check::<crate::onboarding::Stored>(&dir.join("onboarding-status.json"));
    check::<Map<String, Value>>(&dir.join("preferences.json"));
    check::<Map<String, Value>>(&dir.join("analytics.json"));
    report(crate::claude::access::Access::open(&dir));
    report(crate::agents::silence::projects(&dir));
}

fn check<T: DeserializeOwned + Default>(path: &Path) {
    report(load::<T>(path));
}

fn report<T>(result: Result<T>) {
    if let Err(e) = result {
        log::error!("A settings file is not readable: {e:#}");
    }
}

/// The defaults if there is no file, or if it is damaged. An error means that the disk does not give it now: then nothing
/// may be saved, or the settings are lost.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    let _changing = lock();
    match store::load(path) {
        Ok(settings) => Ok(settings.unwrap_or_default()),
        Err(e) if e.is::<serde_json::Error>() => {
            put_aside(path)?;
            Ok(T::default())
        }
        Err(e) => Err(e),
    }
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let _changing = lock();
    store::save(path, value)
}

fn put_aside(path: &Path) -> Result<()> {
    let kept = free_name(path);
    std::fs::rename(path, &kept)?;
    let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    log::warn!("{file} is damaged. It has another name now, and the defaults are used");
    let damaged = Damaged { file, kept_as: crate::agents::short_path(&kept.to_string_lossy()) };
    NOT_TOLD.lock().unwrap_or_else(|e| e.into_inner()).push(damaged);
    if let Some(app) = APP.get() {
        let _ = app.emit(DAMAGED, ());
    }
    Ok(())
}

/// An older damaged file can be the one that is worth something
fn free_name(path: &Path) -> PathBuf {
    let name = |number: u32| {
        let mut name = path.as_os_str().to_owned();
        name.push(if number == 1 { ".damaged".into() } else { format!(".damaged-{number}") });
        PathBuf::from(name)
    };
    (1..).map(name).find(|name| !name.exists()).unwrap_or_else(|| name(1))
}

/// Each file only once
#[command]
pub async fn take_damaged_settings() -> Vec<Damaged> {
    std::mem::take(&mut *NOT_TOLD.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Settings {
        is_on: bool,
        names: Vec<String>,
    }

    #[tokio::test]
    async fn a_damaged_file_is_kept_and_told_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test-of-damage.json");
        assert_eq!(load::<Settings>(&path).unwrap(), Settings::default());
        let settings = Settings { is_on: true, names: vec!["a".into()] };
        save(&path, &settings).unwrap();
        assert_eq!(load::<Settings>(&path).unwrap(), settings);

        // Cut, empty, and with a value of another kind
        let damages = [r#"{ "is_on": true, "na"#, "", r#"{ "is_on": "yes" }"#];
        for damage in damages {
            std::fs::write(&path, damage).unwrap();
            assert_eq!(load::<Settings>(&path).unwrap(), Settings::default());
            assert!(!path.exists());
            save(&path, &settings).unwrap();
            assert_eq!(load::<Settings>(&path).unwrap(), settings);
        }
        let names = ["test-of-damage.json.damaged", "test-of-damage.json.damaged-2", "test-of-damage.json.damaged-3"];
        for (name, damage) in names.iter().zip(damages) {
            assert_eq!(std::fs::read_to_string(dir.path().join(name)).unwrap(), damage);
        }

        // Other tests have damaged files too
        let own = |told: Vec<Damaged>| told.into_iter().filter(|damaged| damaged.file == "test-of-damage.json").collect::<Vec<_>>();
        let told = own(take_damaged_settings().await);
        assert!(told.len() == 3 && told[2].kept_as.ends_with("test-of-damage.json.damaged-3"), "{told:?}");
        assert!(own(take_damaged_settings().await).is_empty());
    }

    #[test]
    fn the_stores_of_the_plugin_are_looked_at_as_a_whole() {
        use crate::{audio::recording_preferences, onboarding};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.json");
        let is_kept = |load: fn(&Path) -> Result<()>, content: &str| {
            std::fs::write(&path, content).unwrap();
            load(&path).unwrap();
            path.exists()
        };
        let recording = |path: &Path| load::<recording_preferences::Stored>(path).map(|_| ());
        let setup = |path: &Path| load::<onboarding::Stored>(path).map(|_| ());
        // From before most of the settings
        assert!(is_kept(recording, r#"{ "preferences": { "save_folder": "/a", "auto_save": false, "file_format": "mp4" } }"#));
        assert!(is_kept(recording, "{}") && is_kept(setup, "{}"));
        // The plugin would read this one, and the defaults would be saved over it
        assert!(!is_kept(recording, r#"{ "preferences": { "save_folder": 5 } }"#));
        assert!(!is_kept(recording, r#"{ "preferences": { "save_folder": "/a", "#));
        assert!(!is_kept(setup, r#"{ "status": { "completed": "#));
    }

    #[test]
    fn what_the_disk_does_not_give_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        // A folder cannot be read as a file
        let path = dir.path().join("settings.json");
        std::fs::create_dir(&path).unwrap();
        assert!(load::<Settings>(&path).is_err());
        assert!(path.exists() && std::fs::read_dir(dir.path()).unwrap().count() == 1);
    }
}
