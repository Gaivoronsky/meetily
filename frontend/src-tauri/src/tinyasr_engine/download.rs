//! Downloading, verifying and unpacking TinyASR model files.
//!
//! A file appears under its final name only after its checksum matched and it was fully
//! unpacked, so an existing file is a complete one.

use super::catalog::Artifact;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

const STALL_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "Download cancelled"),
            Self::Failed(reason) => write!(f, "{}", reason),
        }
    }
}

impl std::error::Error for DownloadError {}

fn failed(context: &str, error: impl std::fmt::Display) -> DownloadError {
    DownloadError::Failed(format!("{}: {}", context, error))
}

/// A file to download and what identifies it.
pub(crate) struct RemoteFile<'a> {
    pub url: &'a str,
    pub bytes: u64,
    pub sha256: &'a str,
}

pub(crate) fn http_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("Meetily/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(30))
        .build()
}

pub struct Installer {
    client: reqwest::Client,
    base_url: String,
}

impl Installer {
    pub fn new(base_url: &str) -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: http_client()?,
            base_url: base_url.trim_end_matches('/').to_string(),
        })
    }

    /// Install one file into `dir`. `on_bytes` receives the size of every downloaded chunk.
    pub async fn install(
        &self,
        artifact: &Artifact,
        dir: &Path,
        cancellation: &CancellationToken,
        on_bytes: &mut (dyn FnMut(u64) + Send),
    ) -> Result<(), DownloadError> {
        let packed = dir.join(format!("{}.gz.part", artifact.file));
        let unpacked = dir.join(format!("{}.part", artifact.file));

        let result = async {
            tokio::fs::create_dir_all(dir)
                .await
                .map_err(|e| failed("Failed to create the models folder", e))?;
            let url = format!("{}/{}.gz", self.base_url, artifact.file);
            let source = RemoteFile { url: &url, bytes: artifact.gz_bytes, sha256: artifact.sha256 };
            fetch_verified(&self.client, &source, &packed, cancellation, on_bytes).await?;
            unpack(packed.clone(), unpacked.clone()).await?;
            if cancellation.is_cancelled() {
                return Err(DownloadError::Cancelled);
            }
            tokio::fs::rename(&unpacked, dir.join(artifact.file))
                .await
                .map_err(|e| failed("Failed to save the model", e))
        }
        .await;

        let _ = tokio::fs::remove_file(&packed).await;
        let _ = tokio::fs::remove_file(&unpacked).await;
        result
    }
}

/// Download `source` to `target` and check its size and SHA-256. On failure `target` may be left
/// behind incomplete, so it must not be the final name.
pub(crate) async fn fetch_verified(
    client: &reqwest::Client,
    source: &RemoteFile<'_>,
    target: &Path,
    cancellation: &CancellationToken,
    on_bytes: &mut (dyn FnMut(u64) + Send),
) -> Result<(), DownloadError> {
    let request = client.get(source.url).send();
    let response = tokio::select! {
        biased;
        _ = cancellation.cancelled() => return Err(DownloadError::Cancelled),
        response = tokio::time::timeout(STALL_TIMEOUT, request) => response
            .map_err(|_| DownloadError::Failed("The download server did not respond".into()))?
            .and_then(|response| response.error_for_status())
            .map_err(|e| failed("Download failed", e))?,
    };

    let file = tokio::fs::File::create(target)
        .await
        .map_err(|e| failed("Failed to write the model", e))?;
    let mut writer = tokio::io::BufWriter::new(file);
    let mut stream = response.bytes_stream();
    let mut hasher = Sha256::new();
    let mut received = 0u64;

    loop {
        let chunk = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(DownloadError::Cancelled),
            chunk = tokio::time::timeout(STALL_TIMEOUT, stream.next()) => chunk
                .map_err(|_| DownloadError::Failed("The download stalled".into()))?,
        };
        let Some(chunk) = chunk else { break };
        let chunk = chunk.map_err(|e| failed("Download interrupted", e))?;

        received += chunk.len() as u64;
        if received > source.bytes {
            break;
        }
        hasher.update(&chunk);
        writer
            .write_all(&chunk)
            .await
            .map_err(|e| failed("Failed to write the model", e))?;
        on_bytes(chunk.len() as u64);
    }
    writer
        .flush()
        .await
        .map_err(|e| failed("Failed to write the model", e))?;

    if received != source.bytes || format!("{:x}", hasher.finalize()) != source.sha256 {
        return Err(DownloadError::Failed(
            "The downloaded file did not match its published checksum. Please try again.".into(),
        ));
    }
    Ok(())
}

async fn unpack(source: PathBuf, target: PathBuf) -> Result<(), DownloadError> {
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        let source = std::io::BufReader::new(std::fs::File::open(source)?);
        let mut target = std::fs::File::create(target)?;
        std::io::copy(&mut flate2::bufread::GzDecoder::new(source), &mut target)?;
        target.sync_all()
    })
    .await
    .map_err(|e| failed("Failed to unpack the model", e))?
    .map_err(|e| failed("Failed to unpack the model", e))
}

#[cfg(test)]
pub(super) mod test_support {
    use super::*;
    use std::io::Write;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    pub fn gzip(content: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(content).unwrap();
        encoder.finish().unwrap()
    }

    pub fn artifact_for(file: &'static str, packed: &[u8]) -> Artifact {
        let sha256 = format!("{:x}", Sha256::digest(packed));
        Artifact {
            file,
            gz_bytes: packed.len() as u64,
            sha256: Box::leak(sha256.into_boxed_str()),
        }
    }

    /// Serves `body` for every request. With `stall`, sends half of it and then nothing.
    pub async fn serve(status: &'static str, body: Vec<u8>, stall: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let body = body.clone();
                tokio::spawn(async move {
                    let mut request = [0u8; 2048];
                    let _ = socket.read(&mut request).await;
                    let head = format!(
                        "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        status,
                        body.len()
                    );
                    let _ = socket.write_all(head.as_bytes()).await;
                    let sent = if stall { body.len() / 2 } else { body.len() };
                    let _ = socket.write_all(&body[..sent]).await;
                    let _ = socket.flush().await;
                    if stall {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                    }
                });
            }
        });
        format!("http://{}", address)
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;

    fn files_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn installs_a_verified_unpacked_file() {
        let content = b"model weights".repeat(1000);
        let packed = gzip(&content);
        let artifact = artifact_for("demo.tzf", &packed);
        let url = serve("200 OK", packed.clone(), false).await;
        let dir = tempfile::tempdir().unwrap();
        let mut received = 0;

        Installer::new(&url)
            .unwrap()
            .install(&artifact, dir.path(), &CancellationToken::new(), &mut |n| received += n)
            .await
            .unwrap();

        assert_eq!(received, packed.len() as u64);
        assert_eq!(files_in(dir.path()), ["demo.tzf"]);
        assert_eq!(std::fs::read(dir.path().join("demo.tzf")).unwrap(), content);
    }

    #[tokio::test]
    async fn rejects_a_file_with_a_wrong_checksum() {
        let artifact = artifact_for("demo.tzf", &gzip(b"expected"));
        let url = serve("200 OK", gzip(b"tampered"), false).await;
        let dir = tempfile::tempdir().unwrap();

        let error = Installer::new(&url)
            .unwrap()
            .install(&artifact, dir.path(), &CancellationToken::new(), &mut |_| {})
            .await
            .unwrap_err();

        assert!(error.to_string().contains("checksum"), "{}", error);
        assert!(files_in(dir.path()).is_empty());
    }

    #[tokio::test]
    async fn reports_http_errors_without_leaving_files() {
        let artifact = artifact_for("demo.tzf", &gzip(b"expected"));
        let url = serve("404 Not Found", Vec::new(), false).await;
        let dir = tempfile::tempdir().unwrap();

        let error = Installer::new(&url)
            .unwrap()
            .install(&artifact, dir.path(), &CancellationToken::new(), &mut |_| {})
            .await
            .unwrap_err();

        assert!(error.to_string().contains("404"), "{}", error);
        assert!(files_in(dir.path()).is_empty());
    }

    #[tokio::test]
    async fn cancelling_a_running_download_removes_partial_files() {
        let packed = gzip(&(0..200_000u32).flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>());
        let artifact = artifact_for("demo.tzf", &packed);
        let url = serve("200 OK", packed, true).await;
        let dir = tempfile::tempdir().unwrap();
        let cancellation = CancellationToken::new();
        let on_first_chunk = cancellation.clone();

        let result = Installer::new(&url)
            .unwrap()
            .install(&artifact, dir.path(), &cancellation, &mut |_| on_first_chunk.cancel())
            .await;

        assert_eq!(result, Err(DownloadError::Cancelled));
        assert!(files_in(dir.path()).is_empty());
    }
}
