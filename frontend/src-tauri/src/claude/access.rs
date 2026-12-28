//! The user's permission for Claude to read meetings, shared by the app and the server.

use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "claude-access.json";

#[derive(Serialize, Deserialize)]
struct Access {
    enabled: bool,
}

/// Off unless the user turned it on. The server asks before every answer.
pub fn is_enabled(data_dir: &Path) -> bool {
    std::fs::read(data_dir.join(FILE))
        .ok()
        .and_then(|content| serde_json::from_slice::<Access>(&content).ok())
        .is_some_and(|access| access.enabled)
}

pub fn set_enabled(data_dir: &Path, enabled: bool) -> anyhow::Result<()> {
    std::fs::write(data_dir.join(FILE), serde_json::to_vec(&Access { enabled })?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_is_off_until_it_is_allowed() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_enabled(dir.path()));
        set_enabled(dir.path(), true).unwrap();
        assert!(is_enabled(dir.path()));
        set_enabled(dir.path(), false).unwrap();
        assert!(!is_enabled(dir.path()));
        std::fs::write(dir.path().join(FILE), "damaged").unwrap();
        assert!(!is_enabled(dir.path()));
    }
}
