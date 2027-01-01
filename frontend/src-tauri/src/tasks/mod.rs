//! Tasks from meetings: who does what until when.
//!
//! - `database::repositories::task`: what is saved, and who somebody is now
//! - `same`: whether two tasks are the same one
//! - `find`: a model looks for the tasks of a meeting. `request` is what it is told, `answer` reads what it writes
//! - `reminders`: a task goes into Reminders
//! - `commands`: what the pages can do

mod answer;
pub mod commands;
pub mod find;
pub mod reminders;
mod request;
pub mod same;

use crate::settings_files;
use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::{AppHandle, Emitter, Runtime};

const FILE: &str = "tasks.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// After a summary its model reads the transcript once more
    pub finds_tasks: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { finds_tasks: true }
    }
}

impl Settings {
    /// On if nothing is saved. So a damaged file must not bring the defaults: whoever has switched this off would pay a
    /// company for requests again.
    pub fn load(data_dir: &Path) -> anyhow::Result<Self> {
        settings_files::load_or_last(&data_dir.join(FILE))
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        settings_files::save(&data_dir.join(FILE), self)
    }
}

/// The pages read the tasks again. `None` if it is about no meeting, or about several.
pub fn changed<R: Runtime>(app: &AppHandle<R>, meeting_id: Option<&str>) {
    let _ = app.emit("tasks-changed", serde_json::json!({ "meeting_id": meeting_id }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_does_not_switch_the_search_on_again() {
        let dir = tempfile::tempdir().unwrap();
        let load = || Settings::load(dir.path()).unwrap().finds_tasks;
        assert!(load());
        Settings { finds_tasks: false }.save(dir.path()).unwrap();
        assert!(!load());
        std::fs::write(dir.path().join(FILE), "{").unwrap();
        assert!(!load());
        // From a version that knows other settings
        std::fs::write(dir.path().join(FILE), "{}").unwrap();
        assert!(load());
    }
}
