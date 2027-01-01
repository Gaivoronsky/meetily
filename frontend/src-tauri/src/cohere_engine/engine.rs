//! Management of the Cohere models and transcription with them.

use super::catalog::{find_model, ModelFile, ModelSpec, MODELS};
use super::language::{prompt_language, LANGUAGES};
use super::model::{CohereModel, Transcript};
use crate::audio::transcription::TranscriptionError;
use crate::effort::Effort;
use crate::tinyasr_engine::download::{fetch_verified, http_client, DownloadError, RemoteFile};
use crate::tinyasr_engine::ModelStatus;
use anyhow::{anyhow, Result};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard};
use tokio::sync::{Mutex, RwLock};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize)]
pub struct ModelInfo {
    pub name: String,
    pub title: String,
    pub size_mb: u32,
    pub status: ModelStatus,
    pub languages: [&'static str; 14],
}

struct LoadedModel {
    spec: &'static ModelSpec,
    model: StdMutex<CohereModel>,
}

/// One recording, import, retranscription or dictation.
///
/// It keeps its model, so another job that loads a different one or unloads the engine does not disturb it.
pub struct CohereSession {
    loaded: Arc<LoadedModel>,
    transcript: Transcript,
}

impl CohereSession {
    pub fn model_name(&self) -> &'static str {
        self.loaded.spec.name
    }

    /// Transcribe 16 kHz mono audio. `language` is Tandem's language preference.
    pub async fn transcribe(&self, audio: Vec<f32>, language: Option<&str>, effort: Effort) -> Result<String, TranscriptionError> {
        let language = prompt_language(language).map_err(|unsupported| TranscriptionError::UnsupportedLanguage(unsupported.0))?;
        let (loaded, transcript) = (self.loaded.clone(), self.transcript);
        tokio::task::spawn_blocking(move || effort.run(|| lock(&loaded.model).transcribe(audio, language, transcript)))
            .await
            .map_err(|_| TranscriptionError::EngineFailed("Cohere Transcribe stopped unexpectedly".into()))?
            .map_err(|e| TranscriptionError::EngineFailed(e.to_string()))
    }
}

struct ActiveDownload {
    cancellation: CancellationToken,
    percent: u8,
}

/// Removes the download from the active list however it ends.
struct DownloadGuard<'a> {
    downloads: &'a StdMutex<HashMap<&'static str, ActiveDownload>>,
    name: &'static str,
}

impl Drop for DownloadGuard<'_> {
    fn drop(&mut self) {
        lock(self.downloads).remove(self.name);
    }
}

pub struct CohereEngine {
    models_dir: PathBuf,
    client: reqwest::Client,
    loaded: RwLock<Option<Arc<LoadedModel>>>,
    lifecycle: Mutex<()>,
    downloads: StdMutex<HashMap<&'static str, ActiveDownload>>,
}

impl CohereEngine {
    pub fn new(models_dir: PathBuf) -> Result<Self> {
        Ok(Self {
            models_dir,
            client: http_client().map_err(|e| anyhow!("Failed to create HTTP client: {}", e))?,
            loaded: RwLock::new(None),
            lifecycle: Mutex::new(()),
            downloads: StdMutex::default(),
        })
    }

    fn folder(&self, model: &ModelSpec) -> PathBuf {
        self.models_dir.join(model.name)
    }

    fn is_installed(&self, model: &ModelSpec) -> bool {
        model.files.iter().all(|file| is_complete(&self.folder(model), file))
    }

    pub fn models(&self) -> Vec<ModelInfo> {
        let downloads = lock(&self.downloads);
        MODELS
            .iter()
            .map(|model| ModelInfo {
                name: model.name.to_string(),
                title: model.title.to_string(),
                size_mb: model.size_mb(),
                languages: LANGUAGES,
                status: match downloads.get(model.name) {
                    Some(active) => ModelStatus::Downloading { progress: active.percent },
                    None if self.is_installed(model) => ModelStatus::Available,
                    None => ModelStatus::Missing,
                },
            })
            .collect()
    }

    /// `on_progress` receives the total percentage each time it grows.
    pub async fn download_model(&self, name: &str, on_progress: impl Fn(u8) + Send + Sync) -> Result<(), DownloadError> {
        self.download(find_model(name).ok_or_else(|| DownloadError::Failed(format!("Unknown Cohere model '{}'", name)))?, on_progress).await
    }

    /// Files that are complete stay after an error, so the next try goes on with the others. After a cancel nothing stays.
    async fn download(&self, model: &'static ModelSpec, on_progress: impl Fn(u8) + Send + Sync) -> Result<(), DownloadError> {
        let cancellation = CancellationToken::new();
        {
            let mut downloads = lock(&self.downloads);
            if downloads.contains_key(model.name) {
                return Err(DownloadError::Failed("This model is already downloading".into()));
            }
            downloads.insert(model.name, ActiveDownload { cancellation: cancellation.clone(), percent: 0 });
        }
        let _guard = DownloadGuard { downloads: &self.downloads, name: model.name };

        let folder = self.folder(model);
        let (complete, missing): (Vec<_>, Vec<_>) = model.files.iter().partition(|file| is_complete(&folder, file));
        let mut received: u64 = complete.iter().map(|file| file.bytes).sum();
        let mut last_percent = 0u8;
        let mut on_bytes = |bytes: u64| {
            received += bytes;
            // 100% is reported by the completion event, after the last file is verified.
            let percent = (received * 100 / model.bytes()).min(99) as u8;
            if percent > last_percent {
                last_percent = percent;
                if let Some(active) = lock(&self.downloads).get_mut(model.name) {
                    active.percent = percent;
                }
                on_progress(percent);
            }
        };
        for file in missing {
            let result = install(&self.client, model, file, &folder, &cancellation, &mut on_bytes).await;
            if result == Err(DownloadError::Cancelled) {
                let _ = tokio::fs::remove_dir_all(&folder).await;
            }
            result?;
        }
        Ok(())
    }

    /// Returns whether there was a download to cancel.
    pub fn cancel_download(&self, name: &str) -> bool {
        let downloads = lock(&self.downloads);
        let active = downloads.get(name);
        active.inspect(|active| active.cancellation.cancel()).is_some()
    }

    pub async fn delete_model(&self, name: &str) -> Result<()> {
        let model = find_model(name).ok_or_else(|| anyhow!("Unknown Cohere model '{}'", name))?;
        let _lifecycle = self.lifecycle.lock().await;
        self.loaded.write().await.take_if(|loaded| loaded.spec.name == model.name);
        match tokio::fs::remove_dir_all(self.folder(model)).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(anyhow!("Failed to delete {}: {}", model.title, e)),
            _ => Ok(()),
        }
    }

    pub async fn loaded_model(&self) -> Option<&'static str> {
        self.loaded.read().await.as_ref().map(|loaded| loaded.spec.name)
    }

    /// Start transcribing with a model, loading it unless it is the loaded one already.
    pub async fn start_session(&self, name: &str, transcript: Transcript) -> Result<CohereSession> {
        Ok(CohereSession { loaded: self.load_model(name).await?, transcript })
    }

    async fn load_model(&self, name: &str) -> Result<Arc<LoadedModel>> {
        let spec = find_model(name).ok_or_else(|| anyhow!("Unknown Cohere model '{}'", name))?;
        let _lifecycle = self.lifecycle.lock().await;
        if let Some(loaded) = self.loaded.read().await.as_ref().filter(|loaded| loaded.spec.name == spec.name) {
            return Ok(loaded.clone());
        }
        if !self.is_installed(spec) {
            return Err(anyhow!("{} is not downloaded. Please download it in the settings.", spec.title));
        }

        // Both at once would need a lot of memory
        self.loaded.write().await.take();
        let folder = self.folder(spec);
        let model = tokio::task::spawn_blocking(move || CohereModel::load(&folder))
            .await
            .map_err(|_| anyhow!("Loading {} failed unexpectedly", spec.title))?
            .map_err(|e| anyhow!("{} could not be loaded ({}). If this happens again, delete the model and download it again.", spec.title, e))?;
        let loaded = Arc::new(LoadedModel { spec, model: StdMutex::new(model) });
        *self.loaded.write().await = Some(loaded.clone());
        log::info!("Cohere model '{}' loaded", spec.name);
        Ok(loaded)
    }

    /// Forget the loaded model. Running sessions keep theirs until they end.
    pub async fn unload_model(&self) -> bool {
        let _lifecycle = self.lifecycle.lock().await;
        self.loaded.write().await.take().is_some()
    }
}

fn is_complete(folder: &Path, file: &ModelFile) -> bool {
    std::fs::metadata(folder.join(file.path)).is_ok_and(|found| found.is_file() && found.len() == file.bytes)
}

/// A file gets its name only after its checksum matched.
async fn install(
    client: &reqwest::Client,
    model: &ModelSpec,
    file: &ModelFile,
    folder: &Path,
    cancellation: &CancellationToken,
    on_bytes: &mut (dyn FnMut(u64) + Send),
) -> Result<(), DownloadError> {
    let failed = |e: std::io::Error| DownloadError::Failed(format!("Failed to save the model: {}", e));
    let target = folder.join(file.path);
    let part = folder.join(format!("{}.part", file.path));
    tokio::fs::create_dir_all(target.parent().unwrap_or(folder)).await.map_err(failed)?;
    let url = format!("{}/{}", model.source, file.path);
    let result = fetch_verified(client, &RemoteFile { url: &url, bytes: file.bytes, sha256: file.sha256 }, &part, cancellation, on_bytes).await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
        return result;
    }
    tokio::fs::rename(&part, &target).await.map_err(failed)
}

/// Fails with a user-facing message when a model cannot serve the language preference.
pub fn ensure_language_supported(name: &str, language: Option<&str>) -> Result<(), String> {
    let model = find_model(name).ok_or_else(|| format!("Unknown Cohere model '{}'", name))?;
    prompt_language(language).map(|_| ()).map_err(|unsupported| {
        format!("{} does not know the selected language ({}). Choose another transcription language or another model.", model.title, unsupported.0)
    })
}

fn lock<T>(mutex: &StdMutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tinyasr_engine::download::test_support::{artifact_for, serve};

    fn status(engine: &CohereEngine, name: &str) -> ModelStatus {
        engine.models().into_iter().find(|model| model.name == name).unwrap().status
    }

    /// The first model of the catalog with files that a test can serve: all of them have the same content.
    fn served(url: String, content: &[u8]) -> &'static ModelSpec {
        let sha256 = artifact_for("", content).sha256;
        let file = |path| ModelFile { path, bytes: content.len() as u64, sha256 };
        let files = Box::leak(Box::new([file("tokenizer.json"), file("onnx/encoder.onnx")]));
        Box::leak(Box::new(ModelSpec { name: MODELS[0].name, title: "Demo", source: Box::leak(url.into_boxed_str()), files }))
    }

    /// Files of the right size, without their weights on the disk
    fn pretend_installed(engine: &CohereEngine, model: &ModelSpec) {
        for file in model.files {
            let path = engine.folder(model).join(file.path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::File::create(path).unwrap().set_len(file.bytes).unwrap();
        }
    }

    #[tokio::test]
    async fn a_model_is_available_with_all_of_its_files_in_full_size() {
        let dir = tempfile::tempdir().unwrap();
        let engine = CohereEngine::new(dir.path().to_path_buf()).unwrap();
        assert_eq!(status(&engine, "transcribe-2-nano"), ModelStatus::Missing);
        let error = engine.start_session("transcribe-2-nano", Transcript::Clean).await.err().unwrap().to_string();
        assert!(error.contains("Cohere Transcribe 2 Nano is not downloaded"), "{error}");

        pretend_installed(&engine, &MODELS[0]);
        assert_eq!(status(&engine, "transcribe-2-nano"), ModelStatus::Available);
        assert_eq!(status(&engine, "transcribe-2"), ModelStatus::Missing);
        let error = engine.start_session("transcribe-2-nano", Transcript::Clean).await.err().unwrap().to_string();
        assert!(error.contains("could not be loaded"), "{error}");
        assert_eq!(engine.loaded_model().await, None);

        std::fs::write(engine.folder(&MODELS[0]).join("tokenizer.json"), b"{").unwrap();
        assert_eq!(status(&engine, "transcribe-2-nano"), ModelStatus::Missing);
        engine.delete_model("transcribe-2-nano").await.unwrap();
        assert!(!engine.folder(&MODELS[0]).exists());
        engine.delete_model("transcribe-2-nano").await.unwrap();
    }

    #[test]
    fn a_language_that_the_model_does_not_know_is_told() {
        assert_eq!(ensure_language_supported("transcribe-2", Some("ja")), Ok(()));
        assert_eq!(ensure_language_supported("transcribe-2", Some("auto")), Ok(()));
        let error = ensure_language_supported("transcribe-2-nano", Some("ru")).unwrap_err();
        assert!(error.contains("Cohere Transcribe 2 Nano does not know the selected language (ru)"), "{error}");
        assert!(ensure_language_supported("en-ru-uk", None).is_err());
    }

    #[tokio::test]
    async fn a_download_is_checked_and_reports_growing_progress() {
        // So much that the first pieces of it are less than one percent
        let content = b"weights".repeat(400_000);
        let model = served(serve("200 OK", content.clone(), false).await, &content);
        let dir = tempfile::tempdir().unwrap();
        let engine = CohereEngine::new(dir.path().to_path_buf()).unwrap();
        let seen = StdMutex::new(Vec::new());
        engine.download(model, |percent| lock(&seen).push(percent)).await.unwrap();

        assert!(engine.is_installed(model) && lock(&engine.downloads).is_empty());
        assert_eq!(std::fs::read(engine.folder(model).join("onnx/encoder.onnx")).unwrap(), content);
        assert!(!engine.folder(model).join("onnx/encoder.onnx.part").exists());
        let seen = lock(&seen);
        assert!(seen.last() == Some(&99) && seen.windows(2).all(|pair| pair[0] < pair[1]), "{:?}", seen);
    }

    #[tokio::test]
    async fn after_an_error_only_the_missing_files_are_downloaded() {
        let content = b"weights".repeat(20_000);
        let wrong = served(serve("200 OK", b"weightz".repeat(20_000), false).await, &content);
        let dir = tempfile::tempdir().unwrap();
        let engine = CohereEngine::new(dir.path().to_path_buf()).unwrap();
        std::fs::create_dir_all(engine.folder(wrong)).unwrap();
        std::fs::write(engine.folder(wrong).join("tokenizer.json"), &content).unwrap();
        let error = engine.download(wrong, |_| {}).await.unwrap_err();
        assert!(error.to_string().contains("checksum"), "{error}");
        assert!(engine.folder(wrong).join("tokenizer.json").exists() && !engine.folder(wrong).join("onnx/encoder.onnx.part").exists());

        // The rest is only a half
        let seen = StdMutex::new(Vec::new());
        let right = served(serve("200 OK", content.clone(), false).await, &content);
        engine.download(right, |percent| lock(&seen).push(percent)).await.unwrap();
        assert!(engine.is_installed(right) && lock(&seen).iter().all(|percent| *percent >= 50));
    }

    #[tokio::test]
    async fn a_running_download_can_be_cancelled_but_not_started_twice() {
        let content = b"weights".repeat(100_000);
        let model = served(serve("200 OK", content.clone(), true).await, &content);
        let dir = tempfile::tempdir().unwrap();
        let engine = Arc::new(CohereEngine::new(dir.path().to_path_buf()).unwrap());
        std::fs::create_dir_all(engine.folder(model)).unwrap();
        std::fs::write(engine.folder(model).join("tokenizer.json"), &content).unwrap();

        let running = tokio::spawn({
            let engine = engine.clone();
            async move { engine.download(model, |_| {}).await }
        });
        while !matches!(status(&engine, model.name), ModelStatus::Downloading { progress } if progress > 0) {
            tokio::task::yield_now().await;
        }
        assert!(matches!(engine.download(model, |_| {}).await, Err(DownloadError::Failed(_))));
        assert!(engine.cancel_download(model.name));
        assert_eq!(running.await.unwrap(), Err(DownloadError::Cancelled));
        assert_eq!(status(&engine, model.name), ModelStatus::Missing);
        assert!(!engine.folder(model).exists() && !engine.cancel_download(model.name));
    }

    /// 16-bit mono sound with 16 kHz
    fn sound(path: &Path) -> Vec<f32> {
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(bytes[22..28], [1, 0, 0x80, 0x3e, 0, 0], "{} is not mono with 16 kHz", path.display());
        let start = bytes.windows(4).position(|part| part == b"data").unwrap() + 8;
        bytes[start..].chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0).collect()
    }

    /// Prints what every file says and how long that took, with all models that are there. Needs real files, see docs/COHERE.md
    #[tokio::test]
    #[ignore = "needs downloaded models and speech samples"]
    async fn transcribes_real_speech() {
        let dir = |name: &str| PathBuf::from(std::env::var(name).expect(name));
        let memory = || memory_stats::memory_stats().unwrap().physical_mem / 1_000_000;
        let mut files: Vec<_> = std::fs::read_dir(dir("COHERE_TEST_SPEECH")).unwrap().map(|entry| entry.unwrap().path()).collect();
        files.retain(|path| path.extension().is_some_and(|extension| extension == "wav"));
        files.sort();

        let engine = CohereEngine::new(dir("COHERE_TEST_DIR")).unwrap();
        let installed: Vec<_> = MODELS.iter().filter(|model| engine.is_installed(model)).collect();
        assert!(!installed.is_empty(), "no model in {}", engine.models_dir.display());
        for model in installed {
            let (before, begun) = (memory(), std::time::Instant::now());
            let verbatim = engine.start_session(model.name, Transcript::Verbatim).await.unwrap();
            println!("{} loaded in {:.2} s", model.title, begun.elapsed().as_secs_f32());
            let clean = engine.start_session(model.name, Transcript::Clean).await.unwrap();
            for path in &files {
                let name = path.file_stem().unwrap().to_string_lossy().to_string();
                let samples = sound(path);
                // "en_fillers" is English
                let language = LANGUAGES.into_iter().find(|language| name.split('_').next() == Some(language));
                for language in language.into_iter().chain(["auto"]) {
                    for session in [&verbatim, &clean] {
                        let begun = std::time::Instant::now();
                        let text = session.transcribe(samples.clone(), Some(language), Effort::Fast).await.unwrap();
                        let (length, took) = (samples.len() as f32 / 16_000.0, begun.elapsed().as_secs_f32());
                        println!("{name}, {length:.1} s, {language}, {:?}: {took:.2} s: {text}", session.transcript);
                        assert!(name != "en" || text.contains("send the report to the client before Friday"), "{text}");
                    }
                }
                if name == "silence" {
                    // Sound without a voice never reaches a model, whatever it would write
                    assert!(crate::audio::vad::get_speech_chunks(&samples, 400).unwrap().is_empty());
                }
            }
            println!("{} MB more memory", memory() - before);

            for length in [0, 100, 1_600, 8_000] {
                clean.transcribe(vec![0.01; length], Some("en"), Effort::Fast).await.unwrap();
            }
            let unknown = verbatim.transcribe(vec![0.01; 8_000], Some("ru"), Effort::Fast).await;
            assert!(matches!(unknown, Err(TranscriptionError::UnsupportedLanguage(language)) if language == "ru"));
            // Unloading the engine (as a finished import does) must not stop a running recording.
            assert!(engine.unload_model().await && engine.loaded_model().await.is_none());
            verbatim.transcribe(vec![0.01; 8_000], None, Effort::Fast).await.unwrap();
        }
    }
}
