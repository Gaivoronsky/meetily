//! What the user allows Claude, shared by the app and the server.

use crate::dictation::store;
use crate::settings_files;
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "claude-access.json";

/// All off unless the user turned it on. The server asks before every answer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Access {
    /// To read the meetings
    pub enabled: bool,
    /// To read the dictations
    pub dictations: bool,
    /// To read and change the words of dictation
    pub vocabulary: bool,
    /// With `vocabulary` also what is written instead of a word, which goes into other programs
    pub replacements: bool,
}

impl Access {
    /// For the server and the command line, which only read. Nothing is allowed if the file cannot be read.
    pub fn load(data_dir: &Path) -> Self {
        store::load(&data_dir.join(FILE)).ok().flatten().unwrap_or_default()
    }

    /// For the app, which also puts a damaged file aside and tells it
    pub fn open(data_dir: &Path) -> anyhow::Result<Self> {
        settings_files::load(&data_dir.join(FILE))
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        settings_files::save(&data_dir.join(FILE), self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_is_off_until_it_is_allowed() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Access::load(dir.path()), Access::default());
        assert_eq!(Access::default(), Access { enabled: false, dictations: false, vocabulary: false, replacements: false });
        let allowed = Access { dictations: true, ..Default::default() };
        allowed.save(dir.path()).unwrap();
        assert_eq!(Access::load(dir.path()), allowed);
        // Who has allowed the vocabulary before there were replacements has not allowed them
        std::fs::write(dir.path().join(FILE), r#"{"enabled":true,"dictations":true,"vocabulary":true}"#).unwrap();
        assert_eq!(Access::load(dir.path()), Access { enabled: true, dictations: true, vocabulary: true, replacements: false });
        std::fs::write(dir.path().join(FILE), r#"{"enabled":true,"dictat"#).unwrap();
        assert_eq!(Access::load(dir.path()), Access::default());
        assert!(dir.path().join(FILE).exists(), "the server leaves it to the app");
        assert_eq!(Access::open(dir.path()).unwrap(), Access::default());
        assert!(dir.path().join(format!("{FILE}.damaged")).exists());
    }

    #[test]
    fn who_has_allowed_the_meetings_has_allowed_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        // Written before there were dictations here
        std::fs::write(dir.path().join(FILE), r#"{"enabled":true}"#).unwrap();
        assert_eq!(Access::load(dir.path()), Access { enabled: true, ..Default::default() });
    }
}
