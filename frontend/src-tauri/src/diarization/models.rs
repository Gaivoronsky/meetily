//! The two diarization models: location and verified download.

use crate::tinyasr_engine::download::{fetch_verified, http_client, DownloadError, RemoteFile};
use anyhow::{anyhow, Context, Result};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

pub struct ModelFile {
    pub file_name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size_bytes: u64,
}

/// pyannote segmentation-3.0 (MIT), ONNX export.
pub const SEGMENTATION: ModelFile = ModelFile {
    file_name: "segmentation-3.0.onnx",
    url: "https://huggingface.co/csukuangfj/sherpa-onnx-pyannote-segmentation-3-0/resolve/9403a6902bb58e3d5ae8c7e77c3422de279db2e0/model.onnx",
    sha256: "220ad67ca923bef2fa91f2390c786097bf305bceb5e261d4af67b38e938e1079",
    size_bytes: 5_992_913,
};

/// 3D-Speaker CAM++ trained on VoxCeleb (Apache-2.0), ONNX export.
/// Update `embedding::PATCHED_SHA256` together with this file.
pub const EMBEDDING: ModelFile = ModelFile {
    file_name: "campplus-voxceleb.onnx",
    url: "https://huggingface.co/csukuangfj/speaker-embedding-models/resolve/0743f301363dec56491a490f6d6cbc9d67f9a3bf/3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx",
    sha256: "357a834f702b80161e5b981182c038e18553c1f2ca752ed6cec2052365d4129b",
    size_bytes: 29_596_978,
};

/// If one of them cannot be read or is damaged. For the user, and without the path. Only missing files are downloaded, so the
/// folder has to go first.
pub const UNUSABLE: &str = "The speaker models cannot be used. Open the folder of the models in Settings > Application > Files, delete the folder \"diarization\" in it and try again: then Tandem downloads them anew.";

const FILES: [&ModelFile; 2] = [&SEGMENTATION, &EMBEDDING];

static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
static DOWNLOAD: Mutex<()> = Mutex::const_new(());

/// Called during app setup. Models live next to the transcription ones.
pub fn set_directory<R: Runtime>(app: &AppHandle<R>) -> Result<()> {
    let _ = DIRECTORY.set(app.path().app_data_dir()?.join("models").join("diarization"));
    Ok(())
}

pub fn directory() -> Result<PathBuf> {
    DIRECTORY.get().cloned().ok_or_else(|| anyhow!("Speaker models directory is not set"))
}

fn missing(dir: &Path) -> Vec<&'static ModelFile> {
    FILES.into_iter().filter(|file| !dir.join(file.file_name).is_file()).collect()
}

pub fn are_installed(dir: &Path) -> bool {
    missing(dir).is_empty()
}

/// Download the missing files. A file gets its final name only after its checksum matched, so
/// an existing one is complete.
pub async fn ensure_installed(
    dir: &Path,
    cancellation: &CancellationToken,
    on_progress: impl Fn(u8) + Send + Sync,
) -> Result<()> {
    let _download = DOWNLOAD.lock().await;
    let missing = missing(dir);
    if missing.is_empty() {
        return Ok(());
    }

    tokio::fs::create_dir_all(dir).await.context("Failed to create the speaker models folder")?;
    let client = http_client()?;
    let total: u64 = missing.iter().map(|file| file.size_bytes).sum();
    let mut received = 0u64;
    let mut last_percent = None;
    let mut on_bytes = |bytes: u64| {
        received += bytes;
        let percent = (received * 100 / total).min(100) as u8;
        if last_percent.replace(percent) != Some(percent) {
            on_progress(percent);
        }
    };
    for file in missing {
        let part = dir.join(format!("{}.part", file.file_name));
        let source = RemoteFile { url: file.url, bytes: file.size_bytes, sha256: file.sha256 };
        let result = fetch_verified(&client, &source, &part, cancellation, &mut on_bytes).await;
        if let Err(error) = result {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(match error {
                DownloadError::Cancelled => super::Cancelled.into(),
                DownloadError::Failed(reason) => anyhow!("Failed to download the speaker models: {}", reason),
            });
        }
        tokio::fs::rename(&part, dir.join(file.file_name)).await.context("Failed to save the speaker models")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn installed_models_are_not_downloaded_again() {
        let dir = tempfile::tempdir().unwrap();
        for file in FILES {
            assert!(!are_installed(dir.path()));
            std::fs::write(dir.path().join(file.file_name), b"model").unwrap();
        }
        assert!(are_installed(dir.path()));
        ensure_installed(dir.path(), &CancellationToken::new(), |_| panic!("no download expected"))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_cancelled_download_leaves_no_files() {
        let dir = tempfile::tempdir().unwrap();
        let cancellation = CancellationToken::new();
        cancellation.cancel();
        let error = ensure_installed(dir.path(), &cancellation, |_| {}).await.unwrap_err();
        assert!(error.is::<super::super::Cancelled>(), "{}", error);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    /// Pinned sources can disappear, which breaks the first use.
    #[tokio::test]
    #[ignore = "needs network"]
    async fn published_files_are_available() {
        let client = http_client().unwrap();
        for file in FILES {
            let response = client.get(file.url).send().await.unwrap();
            assert!(response.status().is_success(), "{} {}", response.status(), file.url);
            assert_eq!(response.content_length(), Some(file.size_bytes), "{}", file.url);
        }
    }
}
