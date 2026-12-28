//! Small JSON files in the data folder of the app.

use serde::{de::DeserializeOwned, Serialize};
use std::io::{ErrorKind, Write};
use std::path::Path;

/// `None` if there is no file yet. A damaged file is an error, so that it is not overwritten with defaults.
pub fn load<T: DeserializeOwned>(path: &Path) -> anyhow::Result<Option<T>> {
    match std::fs::read(path) {
        Ok(content) => Ok(Some(serde_json::from_slice(&content)?)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The old file stays whole until the new one is written.
pub fn save<T: Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    let folder = path.parent().ok_or_else(|| anyhow::anyhow!("The path has no folder"))?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.persist(path)?;
    Ok(())
}
