//! Small JSON files in the data folder of the app.

use serde::{de::DeserializeOwned, Serialize};
use std::io::{ErrorKind, Write};
use std::path::Path;

/// `None` if there is no file yet. A damaged file is an error, so that it is not overwritten with defaults, and so is a
/// file on a disk that has gone.
pub fn load<T: DeserializeOwned>(path: &Path) -> anyhow::Result<Option<T>> {
    match std::fs::read(path) {
        Ok(content) => Ok(Some(serde_json::from_slice(&content)?)),
        Err(e) if e.kind() == ErrorKind::NotFound && !is_disk_away(path) => Ok(None),
        Err(e) if e.kind() == ErrorKind::NotFound => anyhow::bail!("The folder with the data of Meetily is not there. Is its disk connected?"),
        Err(e) => Err(e.into()),
    }
}

/// The folder of the data can be a link to another disk, see data_place/mod.rs.
fn is_disk_away(path: &Path) -> bool {
    path.ancestors().skip(1).any(|folder| folder.is_symlink() && !folder.exists())
}

/// The old file stays whole until the new one is written.
pub fn save<T: Serialize>(path: &Path, value: &T) -> anyhow::Result<()> {
    let folder = path.parent().ok_or_else(|| anyhow::anyhow!("The path has no folder"))?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.persist(path)?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_disk_that_has_gone_is_not_an_empty_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (disk, data) = (dir.path().join("disk"), dir.path().join("data"));
        // The first start: there is no folder yet
        assert_eq!(load::<Vec<String>>(&data.join("words.json")).unwrap(), None);
        std::fs::create_dir(&disk).unwrap();
        std::os::unix::fs::symlink(&disk, &data).unwrap();
        assert_eq!(load::<Vec<String>>(&data.join("words.json")).unwrap(), None);
        save(&data.join("words.json"), &["Meetily"]).unwrap();
        std::fs::rename(&disk, dir.path().join("away")).unwrap();
        for file in ["words.json", "dictations/words.json"] {
            let error = load::<Vec<String>>(&data.join(file)).unwrap_err();
            assert!(error.to_string().contains("Is its disk connected?"), "{error}");
        }
        std::fs::rename(dir.path().join("away"), &disk).unwrap();
        assert_eq!(load::<Vec<String>>(&data.join("words.json")).unwrap().unwrap(), ["Meetily"]);
    }
}
