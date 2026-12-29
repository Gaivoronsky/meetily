//! What the user chose for offers to record calls.

use crate::settings_files;
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "call-detection.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MutedApp {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// Record at once instead of offering, and stop after the call unless the user wants to go on
    pub automatic: bool,
    /// Apps whose calls are not offered
    pub muted: Vec<MutedApp>,
}

impl Settings {
    /// Off if nothing is saved. Only the first setup proposes to offer, see `is_chosen`.
    pub fn load(data_dir: &Path) -> anyhow::Result<Self> {
        settings_files::load(&data_dir.join(FILE))
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        settings_files::save(&data_dir.join(FILE), self)
    }

    /// Whether the user has decided about calls before. A damaged file counts too: nobody knows what was in it.
    /// If that of the setup is damaged, the setup is seen again, but the installation is not new: it stays as it is.
    pub fn is_chosen(data_dir: &Path) -> bool {
        [FILE, &format!("{FILE}.damaged"), "onboarding-status.json.damaged"].iter().any(|name| data_dir.join(name).exists())
    }

    pub fn is_muted(&self, id: &str) -> bool {
        self.muted.iter().any(|app| app.id == id)
    }

    pub fn mute(&mut self, id: &str, name: &str) {
        if !self.is_muted(id) {
            self.muted.push(MutedApp { id: id.into(), name: name.into() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        // An installation from before the setup has asked: nothing changes
        assert_eq!(Settings::load(dir.path()).unwrap(), Settings { enabled: false, automatic: false, muted: Vec::new() });
        assert!(!Settings::is_chosen(dir.path()));
        let mut settings = Settings { enabled: true, automatic: true, ..Default::default() };
        settings.mute("us.zoom.xos", "Zoom");
        settings.mute("us.zoom.xos", "Zoom");
        settings.save(dir.path()).unwrap();
        let loaded = Settings::load(dir.path()).unwrap();
        assert_eq!(loaded, settings);
        assert!(loaded.is_muted("us.zoom.xos") && loaded.muted.len() == 1 && Settings::is_chosen(dir.path()));
        // Written before there was a choice
        std::fs::write(dir.path().join(FILE), r#"{"enabled": true, "muted": []}"#).unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), Settings { enabled: true, ..Default::default() });
        // Nothing is recorded by itself then, and the muted apps can be found again
        std::fs::write(dir.path().join(FILE), r#"{"enabled": true, "automatic": true, "mut"#).unwrap();
        assert_eq!(Settings::load(dir.path()).unwrap(), Settings::default());
        assert!(dir.path().join(format!("{FILE}.damaged")).exists());
        // The setup, if it is seen again, does not switch it on
        assert!(!dir.path().join(FILE).exists() && Settings::is_chosen(dir.path()));
    }

    #[test]
    fn a_setup_that_is_seen_again_proposes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let status = dir.path().join("onboarding-status.json");
        std::fs::write(&status, r#"{"status": {"completed": tr"#).unwrap();
        assert!(!Settings::is_chosen(dir.path()));
        settings_files::load::<crate::onboarding::Stored>(&status).unwrap();
        assert!(Settings::is_chosen(dir.path()));
    }
}
