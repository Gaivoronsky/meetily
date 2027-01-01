//! Settings that begin again with their defaults if their file is damaged. The damaged file is kept beside the new one,
//! and the interface tells it once. The defaults allow nothing: no Claude, no calendar and no recording by itself. Only the
//! recording window and the search for tasks go back to their last readable settings.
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
    /// The settings from before its last change are used, and not the defaults
    is_restored: bool,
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
    let data_dir = dir.clone();
    // On its own, so that nothing waits for it
    std::thread::spawn(move || remove_analytics(&data_dir));
    check::<crate::audio::recording_preferences::Stored>(&dir.join("recording_preferences.json"));
    check::<crate::onboarding::Stored>(&dir.join("onboarding-status.json"));
    check::<Map<String, Value>>(&dir.join("preferences.json"));
    report(crate::claude::access::Access::open(&dir));
    report(crate::agents::silence::projects(&dir));
}

/// Earlier versions had usage analytics, and kept an identifier, dates and counts for them. Nothing reads this file any more.
fn remove_analytics(data_dir: &Path) {
    match std::fs::remove_file(data_dir.join("analytics.json")) {
        Ok(()) => log::info!("The file of the former usage analytics is deleted"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::info!("The file of the former usage analytics stays: {e}"),
    }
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
            put_aside(path, false)?;
            Ok(T::default())
        }
        Err(e) => Err(e),
    }
}

/// For who reads the same settings again and again
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Default)]
pub struct LastRead<T> {
    pub settings: T,
    /// The file could not be read since then
    pub is_old: bool,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl<T> LastRead<T> {
    /// What the disk does not give now stays as it was. It can be back in a moment, and the user has switched nothing off.
    pub fn update(&mut self, read: Result<T>) {
        match read {
            Ok(settings) => *self = Self { settings, is_old: false },
            Err(e) => {
                if !std::mem::replace(&mut self.is_old, true) {
                    log::warn!("A settings file is not readable now, so what was read before counts: {e:#}");
                }
            }
        }
    }
}

/// For settings that allow nothing: how something looks, and where it is. And for what is on without a file: nobody wants it
/// back who has switched it off. Their last readable state is kept beside the file, and used instead of the defaults if that
/// is damaged.
pub fn load_or_last<T: DeserializeOwned + Serialize + Default>(path: &Path) -> Result<T> {
    let changing = lock();
    let last = with_ending(path, ".last");
    match store::load::<T>(path) {
        Ok(Some(settings)) => {
            if std::fs::read(&last).ok() != std::fs::read(path).ok() {
                store::save(&last, &settings).unwrap_or_else(|e| log::warn!("There is no copy of a settings file: {}", e));
            }
            Ok(settings)
        }
        Err(e) if e.is::<serde_json::Error>() => match store::load::<T>(&last) {
            Ok(Some(settings)) => {
                put_aside(path, true)?;
                store::save(path, &settings)?;
                Ok(settings)
            }
            _ => {
                drop(changing);
                load(path)
            }
        },
        Ok(None) => Ok(T::default()),
        Err(e) => Err(e),
    }
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let _changing = lock();
    store::save(path, value)
}

fn put_aside(path: &Path, is_restored: bool) -> Result<()> {
    let kept = free_name(path);
    std::fs::rename(path, &kept)?;
    let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    log::warn!("{file} is damaged. It has another name now, and {} are used", if is_restored { "the settings from before" } else { "the defaults" });
    let damaged = Damaged { file, kept_as: crate::agents::short_path(&kept.to_string_lossy()), is_restored };
    NOT_TOLD.lock().unwrap_or_else(|e| e.into_inner()).push(damaged);
    if let Some(app) = APP.get() {
        let _ = app.emit(DAMAGED, ());
    }
    Ok(())
}

/// An older damaged file can be the one that is worth something
fn free_name(path: &Path) -> PathBuf {
    let name = |number: u32| with_ending(path, &if number == 1 { ".damaged".into() } else { format!(".damaged-{number}") });
    (1..).map(name).find(|name| !name.exists()).unwrap_or_else(|| name(1))
}

fn with_ending(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    name.into()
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

    /// Who takes the messages takes those of the other tests too
    static TELLING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[tokio::test]
    async fn a_damaged_file_is_kept_and_told_once() {
        let _alone = TELLING.lock().await;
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
    fn the_last_readable_state_comes_back() {
        let _alone = TELLING.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test-of-the-last.json");
        let told = || NOT_TOLD.lock().unwrap().iter().filter(|damaged| damaged.file == "test-of-the-last.json").map(|damaged| damaged.is_restored).collect::<Vec<_>>();
        // Without a copy there are only the defaults
        std::fs::write(&path, "{").unwrap();
        assert_eq!(load_or_last::<Settings>(&path).unwrap(), Settings::default());
        assert_eq!(told(), [false]);

        let settings = Settings { is_on: true, names: vec!["a".into()] };
        save(&path, &settings).unwrap();
        assert_eq!(load_or_last::<Settings>(&path).unwrap(), settings);
        for damage in ["", r#"{ "is_on": 5 }"#] {
            std::fs::write(&path, damage).unwrap();
            assert_eq!(load_or_last::<Settings>(&path).unwrap(), settings);
            assert_eq!(load::<Settings>(&path).unwrap(), settings, "the file is whole again");
        }
        assert_eq!(told(), [false, true, true]);
        assert_eq!(std::fs::read_to_string(dir.path().join("test-of-the-last.json.damaged-3")).unwrap(), r#"{ "is_on": 5 }"#);

        // Who deletes the file wants the defaults
        std::fs::remove_file(&path).unwrap();
        assert_eq!(load_or_last::<Settings>(&path).unwrap(), Settings::default());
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
    fn the_file_of_the_analytics_goes_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let names = || {
            let mut names = std::fs::read_dir(dir.path()).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
            names.sort();
            names
        };
        let kept = ["analytics.json.damaged", "meeting_minutes.sqlite", "preferences.json"];
        for name in kept {
            std::fs::write(dir.path().join(name), "{}").unwrap();
        }
        // As it was written, cut, and empty
        for content in [r#"{ "analyticsOptedIn": true, "user_id": "user_1_a" }"#, r#"{ "user_"#, ""] {
            std::fs::write(dir.path().join("analytics.json"), content).unwrap();
            remove_analytics(dir.path());
            assert_eq!(names(), kept);
        }
        // The usual state from now on
        remove_analytics(dir.path());
        assert_eq!(names(), kept);
        // What was not written by the app is none of its business
        std::fs::create_dir(dir.path().join("analytics.json")).unwrap();
        remove_analytics(dir.path());
        assert!(dir.path().join("analytics.json").is_dir());
    }

    /// The usual folder is a link then, see data_place
    #[cfg(unix)]
    #[test]
    fn the_file_of_the_analytics_goes_from_another_place_too() {
        let dir = tempfile::tempdir().unwrap();
        let (usual, place) = (dir.path().join("usual"), dir.path().join("place"));
        std::os::unix::fs::symlink(&place, &usual).unwrap();
        // Its disk is not connected
        remove_analytics(&usual);
        assert!(usual.is_symlink() && !place.exists());

        std::fs::create_dir(&place).unwrap();
        std::fs::write(place.join("analytics.json"), "{}").unwrap();
        remove_analytics(&usual);
        assert!(usual.is_symlink() && place.is_dir() && !place.join("analytics.json").exists());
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
