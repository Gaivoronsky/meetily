//! Files of the Whisper models and of the built-in language models. A download gets the name of its model only after it
//! was checked, so a file with that name is whole, even if the app was closed in the middle.

use anyhow::{anyhow, bail, Context, Result};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// What the source of a model tells about a file
#[derive(Debug, Clone, Copy)]
pub struct Published {
    pub bytes: u64,
    pub sha256: &'static str,
}

/// Where a download lies until it is checked
pub fn unfinished(model: &Path) -> PathBuf {
    let mut path = model.as_os_str().to_owned();
    path.push(".part");
    path.into()
}

/// Compares the download of `model` with what is published. A wrong one is deleted: the next try must not go on with it.
pub async fn check_download(model: &Path, published: Published) -> Result<()> {
    let path = unfinished(model);
    let name = model.file_name().unwrap_or_default().to_string_lossy().into_owned();
    tokio::task::spawn_blocking(move || {
        if is_published(&path, published).with_context(|| format!("Failed to read {name}"))? {
            return Ok(());
        }
        std::fs::remove_file(&path).with_context(|| format!("{name} did not match its published checksum and could not be deleted"))?;
        bail!("{name} did not match its published checksum and was deleted. Please try again.")
    })
    .await
    .map_err(|e| anyhow!("Failed to check the model: {e}"))?
}

fn is_published(path: &Path, published: Published) -> std::io::Result<bool> {
    let mut file = std::fs::File::open(path)?;
    if file.metadata()?.len() != published.bytes {
        return Ok(false);
    }
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()) == published.sha256)
}

/// Why a model that was there before does not load, if that can be seen. Earlier versions took a download without its end
/// for a whole one. Nothing is said about a file that works: it can be another version, or one of the user.
pub fn missing_end(model: &Path, published: Published) -> Option<String> {
    let bytes = std::fs::metadata(model).ok()?.len();
    let mb = |bytes: u64| bytes / (1024 * 1024);
    (bytes < published.bytes).then(|| {
        format!("The file is shorter than the published one ({} of {} MB). Delete the model and download it again.", mb(bytes), mb(published.bytes))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// What a source would publish about this content
    pub(crate) fn published(content: &[u8]) -> Published {
        let sha256 = format!("{:x}", Sha256::digest(content));
        Published { bytes: content.len() as u64, sha256: Box::leak(sha256.into_boxed_str()) }
    }

    #[tokio::test]
    async fn only_the_published_file_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("ggml-x.bin");
        let expected = published(b"ggml and the rest");
        assert_eq!(unfinished(&model), dir.path().join("ggml-x.bin.part"));
        std::fs::write(unfinished(&model), b"ggml and the rest").unwrap();
        check_download(&model, expected).await.unwrap();
        assert!(unfinished(&model).exists());
        // Without its end, and with a wrong byte
        for wrong in [&b"ggml and the res"[..], b"ggml and the resT"] {
            std::fs::write(unfinished(&model), wrong).unwrap();
            let error = check_download(&model, expected).await.unwrap_err().to_string();
            assert!(error.contains("ggml-x.bin did not match its published checksum and was deleted"), "{error}");
            assert!(!unfinished(&model).exists());
        }
        assert!(check_download(&model, expected).await.unwrap_err().to_string().contains("Failed to read ggml-x.bin"));
    }

    #[test]
    fn a_short_file_is_explained() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("ggml-x.bin");
        let expected = published(&vec![0; 2 * 1024 * 1024]);
        assert_eq!(missing_end(&model, expected), None);
        std::fs::write(&model, vec![0; 1024 * 1024]).unwrap();
        assert!(missing_end(&model, expected).unwrap().contains("1 of 2 MB"));
        std::fs::write(&model, vec![1; 2 * 1024 * 1024]).unwrap();
        assert_eq!(missing_end(&model, expected), None);
    }
}
