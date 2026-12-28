//! What the user chose for offers to record calls.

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
    /// Off if nothing is saved.
    pub fn load(data_dir: &Path) -> Self {
        std::fs::read(data_dir.join(FILE))
            .ok()
            .and_then(|content| serde_json::from_slice(&content).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        std::fs::write(data_dir.join(FILE), serde_json::to_vec_pretty(self)?)?;
        Ok(())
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
        assert_eq!(Settings::load(dir.path()), Settings::default());
        let mut settings = Settings { enabled: true, automatic: true, ..Default::default() };
        settings.mute("us.zoom.xos", "Zoom");
        settings.mute("us.zoom.xos", "Zoom");
        settings.save(dir.path()).unwrap();
        let loaded = Settings::load(dir.path());
        assert_eq!(loaded, settings);
        assert!(loaded.is_muted("us.zoom.xos") && loaded.muted.len() == 1);
        // Written before there was a choice
        std::fs::write(dir.path().join(FILE), r#"{"enabled": true, "muted": []}"#).unwrap();
        assert_eq!(Settings::load(dir.path()), Settings { enabled: true, ..Default::default() });
    }
}
