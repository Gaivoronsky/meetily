//! What the user allows Claude, shared by the app and the server.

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
}

impl Access {
    pub fn load(data_dir: &Path) -> Self {
        std::fs::read(data_dir.join(FILE)).ok().and_then(|content| serde_json::from_slice(&content).ok()).unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        std::fs::write(data_dir.join(FILE), serde_json::to_vec(self)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_is_off_until_it_is_allowed() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Access::load(dir.path()), Access::default());
        assert_eq!(Access::default(), Access { enabled: false, dictations: false, vocabulary: false });
        let allowed = Access { dictations: true, ..Default::default() };
        allowed.save(dir.path()).unwrap();
        assert_eq!(Access::load(dir.path()), allowed);
        std::fs::write(dir.path().join(FILE), "damaged").unwrap();
        assert_eq!(Access::load(dir.path()), Access::default());
    }

    #[test]
    fn who_has_allowed_the_meetings_has_allowed_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        // Written before there were dictations here
        std::fs::write(dir.path().join(FILE), r#"{"enabled":true}"#).unwrap();
        assert_eq!(Access::load(dir.path()), Access { enabled: true, dictations: false, vocabulary: false });
    }
}
