//! TinyASR model management and transcription.

use super::catalog::{find_pack, Artifact, PackSpec, BASE_URL, LID, PACKS, VAD};
use super::download::{DownloadError, Installer};
use super::language::{
    detection_code, pack_language, resolve_language, LanguageChoice, LanguageTracker,
};
use crate::audio::transcription::TranscriptionError;
use crate::effort::Effort;
use anyhow::{anyhow, Result};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard};
use tokio::sync::{Mutex, RwLock};
use tokio_util::sync::CancellationToken;

const SAMPLE_RATE: f32 = tinyasr::SAMPLE_RATE as f32;
/// Seconds of silence before and after the sound. The VAD inside of TinyASR needs a moment, and misses words at the edges
/// of a short piece without it.
const SILENCE: f32 = 0.3;

/// Serialized like the Whisper and Parakeet statuses, which the frontend already understands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum ModelStatus {
    Available,
    Missing,
    Downloading { progress: u8 },
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelInfo {
    pub name: String,
    pub title: String,
    pub size_mb: u32,
    pub status: ModelStatus,
    /// Languages that can be selected for this pack.
    pub languages: Vec<String>,
}

struct LoadedPack {
    spec: &'static PackSpec,
    recognizer: tinyasr::Models,
    /// Present only when the pack has more than one spoken language.
    detector: Option<tinyasr::lid::Model>,
}

impl LoadedPack {
    fn load(spec: &'static PackSpec, dir: &Path) -> Result<Self> {
        let read = |artifact: &Artifact| {
            std::fs::read(dir.join(artifact.file))
                .map_err(|e| anyhow!("Failed to read {}: {}", artifact.file, e))
        };
        let damaged = |file: &str, reason: &str| {
            anyhow!("{} is damaged ({}). Delete the model and download it again.", file, reason)
        };

        let vad = read(&VAD)?;
        let mut recognizer = tinyasr::Models::load(tinyasr::Files {
            asr: &read(&spec.artifact)?,
            vad: &vad,
        })
        .map_err(|reason| damaged(spec.artifact.file, reason))?;
        #[cfg(target_os = "macos")]
        recognizer.set_parallel_for(thread_count(), |count, step| crate::effort::in_parallel(thread_count(), count, step));
        #[cfg(not(target_os = "macos"))]
        recognizer.set_threads(thread_count());

        let detector = match resolve_language(spec.languages, None) {
            Ok(LanguageChoice::Detect(_)) => {
                let mut detector = tinyasr::lid::Model::from_bytes(&read(&LID)?)
                    .map_err(|reason| damaged(LID.file, reason))?;
                detector
                    .set_vad(&vad)
                    .map_err(|reason| damaged(VAD.file, reason))?;
                Some(detector)
            }
            _ => None,
        };

        Ok(Self {
            spec,
            recognizer,
            detector,
        })
    }

    fn transcribe(
        &self,
        audio: &[f32],
        choice: &LanguageChoice,
        tracker: &StdMutex<LanguageTracker>,
    ) -> Vec<tinyasr::Word> {
        let language = match choice {
            LanguageChoice::Fixed(language) => language.clone(),
            LanguageChoice::Detect(candidates) => match self.detect(audio, candidates, tracker) {
                Some(language) => language,
                None => return Vec::new(),
            },
        };
        let pieces = tinyasr::Transcription::new(
            &self.recognizer,
            audio,
            &[language.as_str()],
            tinyasr::DEFAULT_BEAM,
        );
        pieces.flatten().collect()
    }

    /// Which of the `candidates` is spoken in `audio`; `None` when there is no speech.
    fn detect(
        &self,
        audio: &[f32],
        candidates: &[String],
        tracker: &StdMutex<LanguageTracker>,
    ) -> Option<String> {
        let first = candidates.first()?.clone();
        let Some(detector) = &self.detector else {
            return Some(first);
        };
        let speech = detector.speech(audio)?;
        if speech.is_empty() {
            return None;
        }

        let allowed: Vec<&str> = candidates.iter().map(|code| detection_code(code)).collect();
        let probabilities = detector.predict(&speech, tinyasr::lid::Mode::Fast);
        let restricted = detector.restrict(&probabilities, &allowed);
        // `restrict` also reports "other": noise and languages outside the pack.
        let scores: Vec<(String, f32)> = detector
            .top(&restricted, restricted.len())
            .into_iter()
            .filter(|(code, _)| allowed.contains(code))
            .map(|(code, score)| (code.to_string(), score))
            .collect();

        let detected = lock(tracker).choose(&scores, speech.len() as f32 / SAMPLE_RATE);
        let language = detected.and_then(|code| {
            pack_language(candidates, &code).map(str::to_string)
        });
        Some(language.unwrap_or(first))
    }
}

/// One recording, import or retranscription.
///
/// It keeps its own model and detected language, so another job that loads a different
/// pack or unloads the engine cannot change the language of a running recording.
pub struct TinyAsrSession {
    pack: Arc<LoadedPack>,
    tracker: Arc<StdMutex<LanguageTracker>>,
}

impl TinyAsrSession {
    pub fn model_name(&self) -> &'static str {
        self.pack.spec.name
    }

    /// Transcribe 16 kHz mono audio. `language` is Tandem's language preference.
    pub async fn transcribe(
        &self,
        audio: Vec<f32>,
        language: Option<&str>,
        effort: Effort,
    ) -> Result<String, TranscriptionError> {
        Ok(join_words(self.transcribe_words(audio, language, effort).await?.iter()))
    }

    /// Like `transcribe`, with the time of every word in seconds from the start of `audio`.
    pub async fn transcribe_words(
        &self,
        audio: Vec<f32>,
        language: Option<&str>,
        effort: Effort,
    ) -> Result<Vec<tinyasr::Word>, TranscriptionError> {
        let choice = resolve_language(self.pack.spec.languages, language)
            .map_err(|unsupported| TranscriptionError::UnsupportedLanguage(unsupported.0))?;
        let (pack, tracker) = (self.pack.clone(), self.tracker.clone());

        tokio::task::spawn_blocking(move || {
            let silence = vec![0.0; (SILENCE * SAMPLE_RATE) as usize];
            let end = audio.len() as f32 / SAMPLE_RATE;
            let sound = [&silence[..], &audio, &silence].concat();
            let mut words = effort.run(|| pack.transcribe(&sound, &choice, &tracker));
            for word in &mut words {
                word.start = (word.start - SILENCE).clamp(0.0, end);
                word.end = (word.end - SILENCE).clamp(0.0, end);
            }
            words
        })
        .await
        .map_err(|_| TranscriptionError::EngineFailed("TinyASR stopped unexpectedly".into()))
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

pub struct TinyAsrEngine {
    models_dir: PathBuf,
    installer: Installer,
    loaded: RwLock<Option<Arc<LoadedPack>>>,
    lifecycle: Mutex<()>,
    /// Two packs downloading at once must not both install the shared files.
    shared_files: Mutex<()>,
    downloads: StdMutex<HashMap<&'static str, ActiveDownload>>,
}

impl TinyAsrEngine {
    pub fn new(models_dir: PathBuf) -> Result<Self> {
        Self::with_source(models_dir, BASE_URL)
    }

    fn with_source(models_dir: PathBuf, base_url: &str) -> Result<Self> {
        Ok(Self {
            models_dir,
            installer: Installer::new(base_url)
                .map_err(|e| anyhow!("Failed to create HTTP client: {}", e))?,
            loaded: RwLock::new(None),
            lifecycle: Mutex::new(()),
            shared_files: Mutex::new(()),
            downloads: StdMutex::default(),
        })
    }

    fn has_file(&self, artifact: &Artifact) -> bool {
        self.models_dir.join(artifact.file).is_file()
    }

    fn is_installed(&self, pack: &PackSpec) -> bool {
        [&pack.artifact, &VAD, &LID].into_iter().all(|artifact| self.has_file(artifact))
    }

    pub fn models(&self) -> Vec<ModelInfo> {
        let downloads = lock(&self.downloads);
        PACKS
            .iter()
            .map(|pack| ModelInfo {
                name: pack.name.to_string(),
                title: pack.title.to_string(),
                size_mb: pack.size_mb(),
                languages: pack.ui_languages(),
                status: match downloads.get(pack.name) {
                    Some(active) => ModelStatus::Downloading { progress: active.percent },
                    None if self.is_installed(pack) => ModelStatus::Available,
                    None => ModelStatus::Missing,
                },
            })
            .collect()
    }

    /// Download a pack and any shared files that are still missing.
    /// `on_progress` receives the total percentage each time it grows.
    pub async fn download_model(
        &self,
        name: &str,
        on_progress: impl Fn(u8) + Send + Sync,
    ) -> Result<(), DownloadError> {
        let pack = find_pack(name)
            .ok_or_else(|| DownloadError::Failed(format!("Unknown TinyASR model '{}'", name)))?;
        self.download_files(pack.name, [VAD, LID], pack.artifact, on_progress).await
    }

    async fn download_files(
        &self,
        name: &'static str,
        shared: [Artifact; 2],
        own: Artifact,
        on_progress: impl Fn(u8) + Send + Sync,
    ) -> Result<(), DownloadError> {
        let cancellation = CancellationToken::new();
        {
            let mut downloads = lock(&self.downloads);
            if downloads.contains_key(name) {
                return Err(DownloadError::Failed("This model is already downloading".into()));
            }
            let active = ActiveDownload { cancellation: cancellation.clone(), percent: 0 };
            downloads.insert(name, active);
        }
        let _guard = DownloadGuard { downloads: &self.downloads, name };

        let total: u64 = shared.iter().chain([&own])
            .filter(|artifact| !self.has_file(artifact))
            .map(|artifact| artifact.gz_bytes)
            .sum();
        let mut received = 0u64;
        let mut last_percent = 0u8;
        let mut on_bytes = |bytes: u64| {
            received += bytes;
            // 100% is reported by the completion event, after the file is verified.
            let percent = (received * 100 / total.max(1)).min(99) as u8;
            if percent > last_percent {
                last_percent = percent;
                if let Some(active) = lock(&self.downloads).get_mut(name) {
                    active.percent = percent;
                }
                on_progress(percent);
            }
        };

        {
            let _shared_files = self.shared_files.lock().await;
            for artifact in shared.iter().filter(|artifact| !self.has_file(artifact)) {
                self.installer
                    .install(artifact, &self.models_dir, &cancellation, &mut on_bytes)
                    .await?;
            }
        }
        if !self.has_file(&own) {
            self.installer
                .install(&own, &self.models_dir, &cancellation, &mut on_bytes)
                .await?;
        }
        Ok(())
    }

    /// Returns whether there was a download to cancel.
    pub fn cancel_download(&self, name: &str) -> bool {
        match lock(&self.downloads).get(name) {
            Some(active) => {
                active.cancellation.cancel();
                true
            }
            None => false,
        }
    }

    /// Delete a pack. The small shared files stay for the other packs.
    pub async fn delete_model(&self, name: &str) -> Result<()> {
        let pack = find_pack(name).ok_or_else(|| anyhow!("Unknown TinyASR model '{}'", name))?;
        let _lifecycle = self.lifecycle.lock().await;
        self.loaded.write().await.take_if(|loaded| loaded.spec.name == pack.name);
        match tokio::fs::remove_file(self.models_dir.join(pack.artifact.file)).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(anyhow!("Failed to delete {}: {}", pack.title, e))
            }
            _ => Ok(()),
        }
    }

    /// Start transcribing with a pack, loading it unless it is the loaded one already.
    pub async fn start_session(&self, name: &str) -> Result<TinyAsrSession> {
        Ok(TinyAsrSession {
            pack: self.load_model(name).await?,
            tracker: Arc::default(),
        })
    }

    async fn load_model(&self, name: &str) -> Result<Arc<LoadedPack>> {
        let pack = find_pack(name).ok_or_else(|| anyhow!("Unknown TinyASR model '{}'", name))?;
        let _lifecycle = self.lifecycle.lock().await;
        if let Some(loaded) = self.loaded.read().await.as_ref() {
            if loaded.spec.name == pack.name {
                return Ok(loaded.clone());
            }
        }
        if !self.is_installed(pack) {
            return Err(anyhow!(
                "TinyASR model '{}' is not downloaded. Please download it in the settings.",
                pack.title
            ));
        }

        let dir = self.models_dir.clone();
        let loaded = tokio::task::spawn_blocking(move || LoadedPack::load(pack, &dir))
            .await
            .map_err(|_| anyhow!("Loading TinyASR model '{}' failed unexpectedly", pack.title))??;
        let loaded = Arc::new(loaded);
        *self.loaded.write().await = Some(loaded.clone());
        log::info!("TinyASR model '{}' loaded", pack.name);
        Ok(loaded)
    }

    /// Forget the loaded pack. Running sessions keep theirs until they end.
    pub async fn unload_model(&self) -> bool {
        let _lifecycle = self.lifecycle.lock().await;
        self.loaded.write().await.take().is_some()
    }
}

/// Fails with a user-facing message when a pack cannot serve the language preference.
pub fn ensure_language_supported(name: &str, language: Option<&str>) -> Result<(), String> {
    let pack = find_pack(name).ok_or_else(|| format!("Unknown TinyASR model '{}'", name))?;
    resolve_language(pack.languages, language).map(|_| ()).map_err(|unsupported| {
        format!(
            "The TinyASR model '{}' does not support the selected language ({}). \
             Choose another transcription language or another model.",
            pack.title, unsupported.0
        )
    })
}

fn thread_count() -> usize {
    std::thread::available_parallelism().map_or(1, |cores| (cores.get() / 2).clamp(1, 4))
}

fn lock<T>(mutex: &StdMutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Words are separated by spaces except where the language writes them together.
pub fn join_words<'a>(words: impl Iterator<Item = &'a tinyasr::Word>) -> String {
    let mut text = String::new();
    for word in words {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::super::download::test_support::{artifact_for, gzip, serve};
    use super::*;

    fn engine(dir: &Path) -> TinyAsrEngine {
        TinyAsrEngine::with_source(dir.to_path_buf(), "http://127.0.0.1:9").unwrap()
    }

    fn status(engine: &TinyAsrEngine, name: &str) -> ModelStatus {
        engine.models().into_iter().find(|model| model.name == name).unwrap().status
    }

    fn word(text: &str, join: bool) -> tinyasr::Word {
        tinyasr::Word { text: text.to_string(), start: 0.0, end: 0.0, join }
    }

    #[test]
    fn words_are_joined_by_the_rules_of_the_language() {
        let spaced = [word("Да,", false), word("согласен.", false)];
        assert_eq!(join_words(spaced.iter()), "Да, согласен.");
        let together = [word("你", false), word("好", true), word("。", true)];
        assert_eq!(join_words(together.iter()), "你好。");
        assert_eq!(join_words(std::iter::empty()), "");
    }

    #[test]
    fn a_pack_is_available_only_with_its_shared_files() {
        let dir = tempfile::tempdir().unwrap();
        let engine = engine(dir.path());
        assert_eq!(status(&engine, "en-ru-uk"), ModelStatus::Missing);

        std::fs::write(dir.path().join("en-ru-uk.tzf"), b"x").unwrap();
        assert_eq!(status(&engine, "en-ru-uk"), ModelStatus::Missing);

        std::fs::write(dir.path().join(VAD.file), b"x").unwrap();
        std::fs::write(dir.path().join(LID.file), b"x").unwrap();
        assert_eq!(status(&engine, "en-ru-uk"), ModelStatus::Available);
        assert_eq!(status(&engine, "fr-de"), ModelStatus::Missing);
    }

    #[test]
    fn statuses_match_the_frontend_contract() {
        let json = |status| serde_json::to_value(status).unwrap();
        assert_eq!(json(ModelStatus::Available), serde_json::json!("Available"));
        assert_eq!(json(ModelStatus::Missing), serde_json::json!("Missing"));
        assert_eq!(
            json(ModelStatus::Downloading { progress: 42 }),
            serde_json::json!({ "Downloading": { "progress": 42 } })
        );
    }

    #[tokio::test]
    async fn missing_and_damaged_models_are_explained() {
        let dir = tempfile::tempdir().unwrap();
        let engine = engine(dir.path());
        let error = engine.start_session("en-ru-uk").await.err().unwrap().to_string();
        assert!(error.contains("not downloaded"), "{}", error);

        for file in ["en-ru-uk.tzf", VAD.file, LID.file] {
            std::fs::write(dir.path().join(file), b"not a model").unwrap();
        }
        let error = engine.start_session("en-ru-uk").await.err().unwrap().to_string();
        assert!(error.contains("damaged"), "{}", error);
        assert!(!engine.unload_model().await);
    }

    #[test]
    fn unsupported_language_names_the_model_and_the_language() {
        assert_eq!(ensure_language_supported("en-ru-uk", Some("ru")), Ok(()));
        assert_eq!(ensure_language_supported("en-ru-uk", Some("auto")), Ok(()));
        let error = ensure_language_supported("en-ru-uk", Some("de")).unwrap_err();
        assert!(error.contains("English, Russian, Ukrainian") && error.contains("(de)"), "{}", error);
    }

    #[tokio::test]
    async fn download_installs_shared_files_once_and_reports_growing_progress() {
        let packed = gzip(&(0..50_000u32).flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>());
        let url = serve("200 OK", packed.clone(), false).await;
        let dir = tempfile::tempdir().unwrap();
        let engine = TinyAsrEngine::with_source(dir.path().to_path_buf(), &url).unwrap();
        let shared = [artifact_for("a.bin", &packed), artifact_for("b.bin", &packed)];
        std::fs::write(dir.path().join("a.bin"), b"already here").unwrap();

        let seen = StdMutex::new(Vec::new());
        engine
            .download_files("demo", shared, artifact_for("demo.tzf", &packed), |p| lock(&seen).push(p))
            .await
            .unwrap();

        assert_eq!(std::fs::read(dir.path().join("a.bin")).unwrap(), b"already here");
        assert!(dir.path().join("b.bin").is_file() && dir.path().join("demo.tzf").is_file());
        let seen = lock(&seen);
        assert_eq!(seen.last(), Some(&99));
        assert!(seen.windows(2).all(|pair| pair[0] < pair[1]), "{:?}", seen);
        assert!(lock(&engine.downloads).is_empty());
    }

    #[tokio::test]
    async fn a_running_download_can_be_cancelled_but_not_started_twice() {
        let packed = gzip(&(0..200_000u32).flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>());
        let url = serve("200 OK", packed.clone(), true).await;
        let dir = tempfile::tempdir().unwrap();
        let engine = Arc::new(TinyAsrEngine::with_source(dir.path().to_path_buf(), &url).unwrap());
        let files = [artifact_for("a.bin", &packed), artifact_for("b.bin", &packed)];
        let own = artifact_for("demo.tzf", &packed);

        let running = tokio::spawn({
            let engine = engine.clone();
            async move { engine.download_files("en-ru-uk", files, own, |_| {}).await }
        });
        while !matches!(status(&engine, "en-ru-uk"), ModelStatus::Downloading { .. }) {
            tokio::task::yield_now().await;
        }

        let second = engine.download_files("en-ru-uk", files, own, |_| {}).await;
        assert!(matches!(second, Err(DownloadError::Failed(_))));
        assert!(engine.cancel_download("en-ru-uk"));
        assert_eq!(running.await.unwrap(), Err(DownloadError::Cancelled));
        assert_eq!(status(&engine, "en-ru-uk"), ModelStatus::Missing);
        assert!(!engine.cancel_download("en-ru-uk"));
    }

    /// Needs real files, see docs/TINYASR.md. Run with:
    /// `TINYASR_TEST_DIR=<dir> cargo test --lib tinyasr_engine -- --ignored`
    #[tokio::test]
    #[ignore = "needs downloaded models and speech samples"]
    async fn transcribes_real_speech() {
        let dir = PathBuf::from(std::env::var("TINYASR_TEST_DIR").expect("TINYASR_TEST_DIR"));
        let audio = |name: &str| -> Vec<f32> {
            std::fs::read(dir.join(name))
                .unwrap()
                .chunks_exact(4)
                .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
                .collect()
        };
        let engine = engine(&dir);
        let session = engine.start_session("en-ru-uk").await.unwrap();
        assert_eq!(session.model_name(), "en-ru-uk");

        for (file, expected) in [("ru.f32", "следующий квартал"), ("en.f32", "next quarter"), ("uk.f32", "наступний квартал")] {
            let text = session.transcribe(audio(file), Some("auto"), Effort::Fast).await.unwrap();
            assert!(text.contains(expected), "{}: {}", file, text);
        }
        let text = session.transcribe(audio("ru.f32"), Some("ru"), Effort::Fast).await.unwrap();
        assert!(text.contains("следующий квартал"), "{}", text);

        // With Russian and English selected, neither may come out in Ukrainian.
        for (file, expected) in [("ru.f32", "следующий квартал"), ("en.f32", "next quarter")] {
            let text = session.transcribe(audio(file), Some("ru,en"), Effort::Fast).await.unwrap();
            assert!(text.contains(expected), "{}: {}", file, text);
        }

        for silence in [0, 100, 1_600, 80_000] {
            for language in [None, Some("ru")] {
                assert_eq!(session.transcribe(vec![0.0; silence], language, Effort::Fast).await.unwrap(), "");
            }
        }
        let unsupported = session.transcribe(audio("en.f32"), Some("de"), Effort::Fast).await;
        assert!(matches!(unsupported, Err(TranscriptionError::UnsupportedLanguage(_))));

        // Automatic detection only works if the detector knows the languages it is asked about.
        let detector = tinyasr::lid::Model::from_bytes(&std::fs::read(dir.join(LID.file)).unwrap()).unwrap();
        for pack in PACKS {
            if let Ok(LanguageChoice::Detect(candidates)) = resolve_language(pack.languages, None) {
                for code in candidates {
                    let code = detection_code(&code);
                    assert!(detector.languages().iter().any(|known| known == code), "{}: {}", pack.name, code);
                }
            }
        }

        // Unloading the engine (as a finished import does) must not stop a running recording.
        assert!(engine.unload_model().await);
        assert!(!engine.unload_model().await);
        let text = session.transcribe(audio("ru.f32"), None, Effort::Fast).await.unwrap();
        assert!(text.contains("следующий квартал"), "{}", text);
    }
}
