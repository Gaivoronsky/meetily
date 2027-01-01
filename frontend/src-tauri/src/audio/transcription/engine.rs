// audio/transcription/engine.rs
//
// TranscriptionEngine enum and model initialization/validation logic.

use super::cohere_provider::CohereProvider;
use super::provider::TranscriptionProvider;
use crate::audio::common::{acquire_engine_lifecycle_lock, BatchEngine, EngineInUse};
use crate::cohere_engine::Transcript;
use log::{info, warn};
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

// ============================================================================
// TRANSCRIPTION ENGINE ENUM
// ============================================================================

// Transcription engine abstraction to support multiple providers
pub enum TranscriptionEngine {
    Whisper(Arc<crate::whisper_engine::WhisperEngine>),  // Direct access (backward compat)
    Parakeet(Arc<crate::parakeet_engine::ParakeetEngine>), // Direct access (backward compat)
    Provider(Arc<dyn TranscriptionProvider>),  // Trait-based (preferred for new code)
}

impl TranscriptionEngine {
    /// Check if the engine has a model loaded
    pub async fn is_model_loaded(&self) -> bool {
        match self {
            Self::Whisper(engine) => engine.is_model_loaded().await,
            Self::Parakeet(engine) => engine.is_model_loaded().await,
            Self::Provider(provider) => provider.is_model_loaded().await,
        }
    }

    /// Get the current model name
    pub async fn get_current_model(&self) -> Option<String> {
        match self {
            Self::Whisper(engine) => engine.get_current_model().await,
            Self::Parakeet(engine) => engine.get_current_model().await,
            Self::Provider(provider) => provider.get_current_model().await,
        }
    }

    /// TinyASR and Cohere are behind the trait
    pub(crate) fn kind(&self) -> BatchEngine {
        match self {
            Self::Whisper(_) => BatchEngine::Whisper,
            Self::Parakeet(_) => BatchEngine::Parakeet,
            Self::Provider(provider) if provider.provider_name() == CohereProvider::NAME => BatchEngine::Cohere,
            Self::Provider(_) => BatchEngine::TinyAsr,
        }
    }

    /// Get the provider name for logging
    pub fn provider_name(&self) -> &str {
        match self {
            Self::Whisper(_) => "Whisper (direct)",
            Self::Parakeet(_) => "Parakeet (direct)",
            Self::Provider(provider) => provider.provider_name(),
        }
    }
}

// ============================================================================
// MODEL VALIDATION AND INITIALIZATION
// ============================================================================

/// The provider and the model of the transcription settings
pub async fn configured_model<R: Runtime>(app: &AppHandle<R>) -> crate::api::api::TranscriptConfig {
    let default = || crate::api::api::TranscriptConfig {
        provider: "parakeet".to_string(),
        model: crate::config::DEFAULT_PARAKEET_MODEL.to_string(),
        api_key: None,
    };
    match crate::api::api::api_get_transcript_config(app.clone(), app.clone().state(), None).await {
        Ok(Some(config)) => {
            info!("📝 Transcript config - provider: {}, model: {}", config.provider, config.model);
            config
        }
        Ok(None) => {
            info!("📝 No transcript config found, defaulting to parakeet");
            default()
        }
        Err(e) => {
            warn!("⚠️ Failed to get transcript config: {}, defaulting to parakeet", e);
            default()
        }
    }
}

/// Validate that transcription models (Whisper or Parakeet) are ready before starting recording
pub async fn validate_transcription_model_ready<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    // Check transcript configuration to determine which engine to validate
    let config = configured_model(app).await;

    // Validate based on provider
    match config.provider.as_str() {
        "localWhisper" => {
            info!("🔍 Validating Whisper model...");
            // Ensure whisper engine is initialized first
            if let Err(init_error) = crate::whisper_engine::commands::whisper_init().await {
                warn!("❌ Failed to initialize Whisper engine: {}", init_error);
                return Err(format!(
                    "Failed to initialize speech recognition: {}",
                    init_error
                ));
            }

            // Call the whisper validation command with config support
            match crate::whisper_engine::commands::whisper_validate_model_ready_with_config(app).await {
                Ok(model_name) => {
                    info!("✅ Whisper model validation successful: {} is ready", model_name);
                    Ok(())
                }
                Err(e) => {
                    warn!("❌ Whisper model validation failed: {}", e);
                    Err(e)
                }
            }
        }
        "parakeet" => {
            info!("🔍 Validating Parakeet model...");
            // Ensure parakeet engine is initialized first
            if let Err(init_error) = crate::parakeet_engine::commands::parakeet_init().await {
                warn!("❌ Failed to initialize Parakeet engine: {}", init_error);
                return Err(format!(
                    "Failed to initialize Parakeet speech recognition: {}",
                    init_error
                ));
            }

            // Use the validation command that includes auto-discovery and loading
            // This matches the Whisper behavior for consistency
            match crate::parakeet_engine::commands::parakeet_validate_model_ready_with_config(app).await {
                Ok(model_name) => {
                    info!("✅ Parakeet model validation successful: {} is ready", model_name);
                    Ok(())
                }
                Err(e) => {
                    warn!("❌ Parakeet model validation failed: {}", e);
                    Err(e)
                }
            }
        }
        "tinyasr" => {
            info!("🔍 Validating TinyASR model...");
            let language = crate::get_language_preference_internal();
            crate::tinyasr_engine::commands::start_session(&config.model, language.as_deref())
                .await
                .map(|_| ())
                .map_err(|e| {
                    warn!("❌ TinyASR model validation failed: {}", e);
                    e
                })
        }
        "cohere" => {
            info!("🔍 Validating Cohere model...");
            let language = crate::get_language_preference_internal();
            crate::cohere_engine::commands::start_session(&config.model, language.as_deref(), Transcript::Verbatim)
                .await
                .map(|_| ())
                .inspect_err(|e| warn!("❌ Cohere model validation failed: {}", e))
        }
        other => {
            warn!("❌ Unsupported transcription provider for local recording: {}", other);
            Err(format!(
                "Provider '{}' is not supported for local transcription. Please select 'localWhisper', 'parakeet', 'tinyasr' or 'cohere'.",
                other
            ))
        }
    }
}

/// Get or initialize the appropriate transcription engine based on provider configuration
pub async fn get_or_init_transcription_engine<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<TranscriptionEngine, String> {
    // Get provider configuration from API
    let config = configured_model(app).await;

    // Initialize the appropriate engine based on provider
    match config.provider.as_str() {
        "parakeet" => {
            info!("🦜 Initializing Parakeet transcription engine");

            // Get Parakeet engine
            let engine = {
                let guard = crate::parakeet_engine::commands::PARAKEET_ENGINE
                    .lock()
                    .unwrap();
                guard.as_ref().cloned()
            };

            match engine {
                Some(engine) => {
                    // A mode of dictation may have loaded another one. If the configured one is gone, that stays.
                    if engine.get_current_model().await.is_some_and(|model| model != config.model) && !EngineInUse::is_marked(BatchEngine::Parakeet) {
                        if let Err(e) = engine.load_model(&config.model).await {
                            warn!("The configured Parakeet model is not used: {}", e);
                        }
                    }
                    // Check if model is loaded
                    if engine.is_model_loaded().await {
                        let model_name = engine.get_current_model().await
                            .unwrap_or_else(|| "unknown".to_string());
                        info!("✅ Parakeet model '{}' already loaded", model_name);
                        Ok(TranscriptionEngine::Parakeet(engine))
                    } else {
                        Err("Parakeet engine initialized but no model loaded. This should not happen after validation.".to_string())
                    }
                }
                None => {
                    Err("Parakeet engine not initialized. This should not happen after validation.".to_string())
                }
            }
        }
        "tinyasr" => {
            info!("Initializing TinyASR transcription engine");
            let language = crate::get_language_preference_internal();
            // Validation has already loaded this model, so this only opens a session on it.
            let session =
                crate::tinyasr_engine::commands::start_session(&config.model, language.as_deref())
                    .await?;
            Ok(TranscriptionEngine::Provider(Arc::new(
                super::tinyasr_provider::TinyAsrProvider::new(session),
            )))
        }
        "cohere" => {
            info!("Initializing Cohere transcription engine");
            let language = crate::get_language_preference_internal();
            // A meeting is written down as it was said
            let session = crate::cohere_engine::commands::start_session(&config.model, language.as_deref(), Transcript::Verbatim).await?;
            Ok(TranscriptionEngine::Provider(Arc::new(CohereProvider::new(session))))
        }
        "localWhisper" | _ => {
            info!("🎤 Initializing Whisper transcription engine");
            let whisper_engine = get_or_init_whisper(app).await?;
            Ok(TranscriptionEngine::Whisper(whisper_engine))
        }
    }
}

/// Whether a meeting is recorded, or a file is imported or transcribed again. Then no model is unloaded.
pub async fn are_models_in_use() -> bool {
    crate::audio::recording_commands::is_recording().await
        || crate::audio::import::is_import_in_progress()
        || crate::audio::retranscription::is_retranscription_in_progress()
}

/// A model on this computer: the provider as in the transcription settings, and its name
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalModel {
    pub provider: String,
    pub name: String,
}

impl LocalModel {
    /// "localWhisper/small" for example. `None` if no engine here has this provider.
    pub fn from_id(id: &str) -> Option<Self> {
        let (provider, name) = id.split_once('/')?;
        let is_known = matches!(provider, "localWhisper" | "parakeet" | "tinyasr" | "cohere") && !name.is_empty();
        is_known.then(|| Self { provider: provider.to_string(), name: name.to_string() })
    }
}

/// Why there is nothing to transcribe with
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    NotDownloaded,
    Downloading,
}

/// Whether the engine of the settings has no model. Whisper and Parakeet take another one of theirs if the chosen one is
/// gone, TinyASR and Cohere do not.
pub async fn missing_model<R: Runtime>(app: &AppHandle<R>) -> Option<Missing> {
    app.try_state::<crate::state::AppState>()?;
    let config = configured_model(app).await;
    // Whether each of them is ready, and whether it is on its way
    let models: Vec<(bool, bool)> = match config.provider.as_str() {
        "localWhisper" => {
            use crate::whisper_engine::ModelStatus::{Available, Downloading};
            let models = crate::whisper_engine::commands::whisper_get_available_models().await.ok()?;
            models.iter().map(|model| (matches!(model.status, Available), matches!(model.status, Downloading { .. }))).collect()
        }
        "parakeet" => {
            use crate::parakeet_engine::ModelStatus::{Available, Downloading};
            let models = crate::parakeet_engine::commands::parakeet_get_available_models().await.ok()?;
            models.iter().map(|model| (matches!(model.status, Available), matches!(model.status, Downloading { .. }))).collect()
        }
        "tinyasr" => {
            use crate::tinyasr_engine::ModelStatus::{Available, Downloading};
            let models = crate::tinyasr_engine::commands::engine().ok()?.models();
            let chosen = models.iter().filter(|model| model.name == config.model);
            chosen.map(|model| (matches!(model.status, Available), matches!(model.status, Downloading { .. }))).collect()
        }
        "cohere" => {
            use crate::tinyasr_engine::ModelStatus::{Available, Downloading};
            let models = crate::cohere_engine::commands::engine().ok()?.models();
            let chosen = models.iter().filter(|model| model.name == config.model);
            chosen.map(|model| (matches!(model.status, Available), matches!(model.status, Downloading { .. }))).collect()
        }
        _ => return None,
    };
    why_missing(&models)
}

fn why_missing(models: &[(bool, bool)]) -> Option<Missing> {
    if models.iter().any(|(is_ready, _)| *is_ready) {
        return None;
    }
    let is_on_its_way = models.iter().any(|(_, is_downloading)| *is_downloading);
    Some(if is_on_its_way { Missing::Downloading } else { Missing::NotDownloaded })
}

/// Whether a dictation takes the loaded model as it is. It has the wanted one, or others work with it.
fn stays(loaded: &str, wanted: &str, is_in_use: bool) -> bool {
    loaded == wanted || is_in_use
}

/// The engine for a dictation, with a model of its own or with the one of the settings, and the name of the model that
/// it has. What a meeting or an import uses is never replaced: then the engine still has their model.
pub async fn get_engine_for_dictation<R: Runtime>(
    app: &AppHandle<R>,
    own: Option<&LocalModel>,
    language: Option<&str>,
) -> Result<(TranscriptionEngine, String), String> {
    let wanted = match own {
        Some(own) => own.clone(),
        None => {
            let config = configured_model(app).await;
            LocalModel { provider: config.provider, name: config.model }
        }
    };
    // A session of TinyASR keeps its model whatever is loaded after it
    if wanted.provider == "tinyasr" {
        let session = crate::tinyasr_engine::commands::start_session(&wanted.name, language).await?;
        return Ok((TranscriptionEngine::Provider(Arc::new(super::tinyasr_provider::TinyAsrProvider::new(session))), wanted.name));
    }
    if wanted.provider == "cohere" {
        return cohere_for_dictation(&wanted.name, language).await;
    }
    if let Some(loaded) = loaded_engine(&wanted.provider).await.filter(|(_, model)| stays(model, &wanted.name, false)) {
        return Ok(loaded);
    }
    // Not while a recording starts or a model is unloaded
    let _lifecycle = acquire_engine_lifecycle_lock().await;
    let is_in_use = EngineInUse::is_marked(BatchEngine::from_provider(Some(&wanted.provider)));
    if let Some(loaded) = loaded_engine(&wanted.provider).await.filter(|(_, model)| stays(model, &wanted.name, is_in_use)) {
        return Ok(loaded);
    }
    let engine = match own {
        Some(own) => load_own(own).await?,
        None => {
            validate_transcription_model_ready(app).await?;
            get_or_init_transcription_engine(app).await?
        }
    };
    let model = engine.get_current_model().await.unwrap_or_default();
    Ok((engine, model))
}

/// A session keeps its model here too, but two of these would need a lot of memory: that of a meeting is taken as it is.
async fn cohere_for_dictation(wanted: &str, language: Option<&str>) -> Result<(TranscriptionEngine, String), String> {
    let engine = crate::cohere_engine::commands::engine()?;
    // Not while a recording starts or a model is unloaded
    let _lifecycle = if engine.loaded_model().await == Some(wanted) { None } else { Some(acquire_engine_lifecycle_lock().await) };
    let loaded = engine.loaded_model().await;
    let name = loaded.filter(|loaded| stays(loaded, wanted, EngineInUse::is_marked(BatchEngine::Cohere))).unwrap_or(wanted);
    // Filler words and false starts are no part of a dictation
    let session = crate::cohere_engine::commands::start_session(name, language, Transcript::Clean).await?;
    Ok((TranscriptionEngine::Provider(Arc::new(CohereProvider::new(session))), name.to_string()))
}

fn engine_of(provider: &str) -> Option<TranscriptionEngine> {
    match provider {
        "localWhisper" => {
            let engine = crate::whisper_engine::commands::WHISPER_ENGINE.lock().unwrap_or_else(|e| e.into_inner()).clone();
            engine.map(TranscriptionEngine::Whisper)
        }
        "parakeet" => {
            let engine = crate::parakeet_engine::commands::PARAKEET_ENGINE.lock().unwrap_or_else(|e| e.into_inner()).clone();
            engine.map(TranscriptionEngine::Parakeet)
        }
        _ => None,
    }
}

/// The engine of Whisper or Parakeet and the model in it, if there is one
async fn loaded_engine(provider: &str) -> Option<(TranscriptionEngine, String)> {
    let engine = engine_of(provider)?;
    let model = engine.get_current_model().await?;
    engine.is_model_loaded().await.then_some((engine, model))
}

/// Another model is not taken instead: the settings have one for that.
async fn load_own(model: &LocalModel) -> Result<TranscriptionEngine, String> {
    match model.provider.as_str() {
        "parakeet" => crate::parakeet_engine::commands::parakeet_init().await?,
        _ => crate::whisper_engine::commands::whisper_init().await?,
    }
    let engine = engine_of(&model.provider).ok_or("The speech recognition is not ready.")?;
    let loading = async {
        match &engine {
            TranscriptionEngine::Whisper(engine) => {
                engine.discover_models().await?;
                engine.load_model(&model.name).await
            }
            TranscriptionEngine::Parakeet(engine) => {
                engine.discover_models().await?;
                engine.load_model(&model.name).await
            }
            TranscriptionEngine::Provider(_) => Ok(()),
        }
    };
    loading.await.map_err(|e| e.to_string())?;
    Ok(engine)
}

async fn is_downloaded(engine: &crate::whisper_engine::WhisperEngine, name: &str) -> bool {
    let models = engine.discover_models().await.unwrap_or_default();
    models.iter().any(|model| model.name == name && matches!(model.status, crate::whisper_engine::ModelStatus::Available))
}

/// Get or initialize transcription engine using API configuration
/// Returns Whisper engine if provider is localWhisper, otherwise returns error for non-Whisper providers
pub async fn get_or_init_whisper<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Arc<crate::whisper_engine::WhisperEngine>, String> {
    // Check if engine already exists and has a model loaded
    let existing_engine = {
        let engine_guard = crate::whisper_engine::commands::WHISPER_ENGINE
            .lock()
            .unwrap();
        engine_guard.as_ref().cloned()
    };

    if let Some(engine) = existing_engine {
        // Check if a model is already loaded
        if engine.is_model_loaded().await {
            let current_model = engine
                .get_current_model()
                .await
                .unwrap_or_else(|| "unknown".to_string());

            // NEW: Check if loaded model matches saved config
            let configured_model = match crate::api::api::api_get_transcript_config(
                app.clone(),
                app.clone().state(),
                None,
            )
            .await
            {
                Ok(Some(config)) => {
                    info!(
                        "📝 Saved transcript config - provider: {}, model: {}",
                        config.provider, config.model
                    );
                    if config.provider == "localWhisper" && !config.model.is_empty() {
                        Some(config.model)
                    } else {
                        None
                    }
                }
                Ok(None) => {
                    info!("📝 No transcript config found in database");
                    None
                }
                Err(e) => {
                    warn!("⚠️ Failed to get transcript config: {}", e);
                    None
                }
            };

            // If loaded model matches config, reuse it
            if let Some(ref expected_model) = configured_model {
                if current_model == *expected_model {
                    info!(
                        "✅ Loaded model '{}' matches saved config, reusing",
                        current_model
                    );
                    return Ok(engine);
                } else if !is_downloaded(&engine, expected_model).await {
                    warn!("Whisper model '{}' is not downloaded, using '{}'", expected_model, current_model);
                    return Ok(engine);
                } else {
                    info!(
                        "🔄 Loaded model '{}' doesn't match saved config '{}', reloading correct model...",
                        current_model, expected_model
                    );
                    // Unload the incorrect model
                    engine.unload_model().await;
                    info!("📉 Unloaded incorrect model '{}'", current_model);
                    // Continue to model loading logic below
                }
            } else {
                // No specific config saved, accept currently loaded model
                info!(
                    "✅ No specific model configured, using currently loaded model: '{}'",
                    current_model
                );
                return Ok(engine);
            }
        } else {
            info!("🔄 Whisper engine exists but no model loaded, will load model from config");
        }
    }

    // Initialize new engine if needed
    info!("Initializing Whisper engine");

    // First ensure the engine is initialized
    if let Err(e) = crate::whisper_engine::commands::whisper_init().await {
        return Err(format!("Failed to initialize Whisper engine: {}", e));
    }

    // Get the engine reference
    let engine = {
        let engine_guard = crate::whisper_engine::commands::WHISPER_ENGINE
            .lock()
            .unwrap();
        engine_guard
            .as_ref()
            .cloned()
            .ok_or("Failed to get initialized engine")?
    };

    // Get model configuration from API
    let model_to_load =
        match crate::api::api::api_get_transcript_config(app.clone(), app.clone().state(), None)
            .await
        {
            Ok(Some(config)) => {
                info!(
                    "Got transcript config from API - provider: {}, model: {}",
                    config.provider, config.model
                );
                if config.provider == "localWhisper" {
                    info!("Using model from API config: {}", config.model);
                    config.model
                } else {
                    // Non-Whisper provider (e.g., parakeet) - this function shouldn't be called
                    return Err(format!(
                        "Cannot initialize Whisper engine: Config uses '{}' provider. This is a bug in the transcription task initialization.",
                        config.provider
                    ));
                }
            }
            Ok(None) => {
                info!("No transcript config found in API, falling back to 'small'");
                "small".to_string()
            }
            Err(e) => {
                warn!(
                    "Failed to get transcript config from API: {}, falling back to 'small'",
                    e
                );
                "small".to_string()
            }
        };

    info!("Selected model to load: {}", model_to_load);

    // Discover available models to check if the desired model is downloaded
    let models = engine
        .discover_models()
        .await
        .map_err(|e| format!("Failed to discover models: {}", e))?;

    info!("Discovered {} models", models.len());
    for model in &models {
        info!(
            "Model: {} - Status: {:?} - Path: {}",
            model.name,
            model.status,
            model.path.display()
        );
    }

    // Check if the desired model is available
    let model_info = models.iter().find(|model| model.name == model_to_load);

    if model_info.is_none() {
        info!(
            "Model '{}' not found in discovered models. Available models: {:?}",
            model_to_load,
            models.iter().map(|m| &m.name).collect::<Vec<_>>()
        );
    }

    match model_info {
        Some(model) => {
            match model.status {
                crate::whisper_engine::ModelStatus::Available => {
                    info!("Loading model: {}", model_to_load);
                    engine
                        .load_model(&model_to_load)
                        .await
                        .map_err(|e| format!("Failed to load model '{}': {}", model_to_load, e))?;
                    info!("✅ Model '{}' loaded successfully", model_to_load);
                }
                crate::whisper_engine::ModelStatus::Missing => {
                    return Err(format!(
                        "Model '{}' is not downloaded. Please download it first from the settings.",
                        model_to_load
                    ));
                }
                crate::whisper_engine::ModelStatus::Downloading { progress } => {
                    return Err(format!("Model '{}' is currently downloading ({}%). Please wait for it to complete.", model_to_load, progress));
                }
                crate::whisper_engine::ModelStatus::Error(ref err) => {
                    return Err(format!("Model '{}' has an error: {}. Please check the model or try downloading it again.", model_to_load, err));
                }
                crate::whisper_engine::ModelStatus::Corrupted { .. } => {
                    return Err(format!("Model '{}' is corrupted. Please delete it and download again from the settings.", model_to_load));
                }
            }
        }
        None => {
            // Check if we have any available models and try to load the first one
            let available_models: Vec<_> = models
                .iter()
                .filter(|m| matches!(m.status, crate::whisper_engine::ModelStatus::Available))
                .collect();

            if let Some(fallback_model) = available_models.first() {
                warn!(
                    "Model '{}' not found, falling back to available model: '{}'",
                    model_to_load, fallback_model.name
                );
                engine.load_model(&fallback_model.name).await.map_err(|e| {
                    format!(
                        "Failed to load fallback model '{}': {}",
                        fallback_model.name, e
                    )
                })?;
                info!(
                    "✅ Fallback model '{}' loaded successfully",
                    fallback_model.name
                );
            } else {
                return Err(format!("Model '{}' is not supported and no other models are available. Please download a model from the settings.", model_to_load));
            }
        }
    }

    Ok(engine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_of_a_mode_has_an_engine_on_this_computer() {
        let model = LocalModel::from_id("localWhisper/large-v3-turbo-q5_0").unwrap();
        assert_eq!((model.provider.as_str(), model.name.as_str()), ("localWhisper", "large-v3-turbo-q5_0"));
        assert!(LocalModel::from_id("parakeet/parakeet-tdt-0.6b-v3-int8").is_some() && LocalModel::from_id("tinyasr/en-ru-uk").is_some());
        assert!(LocalModel::from_id("cohere/transcribe-2-nano").is_some());
        for other in ["deepgram/nova-3", "groq/whisper-large-v3", "localWhisper/", "localWhisper", ""] {
            assert_eq!(LocalModel::from_id(other), None, "{other}");
        }
    }

    struct Named(&'static str);

    #[async_trait::async_trait]
    impl TranscriptionProvider for Named {
        async fn transcribe(&self, _: Vec<f32>, _: Option<String>, _: crate::effort::Effort) -> Result<crate::audio::transcription::TranscriptResult, crate::audio::transcription::TranscriptionError> {
            unreachable!()
        }
        async fn is_model_loaded(&self) -> bool {
            true
        }
        async fn get_current_model(&self) -> Option<String> {
            None
        }
        fn provider_name(&self) -> &'static str {
            self.0
        }
    }

    #[test]
    fn the_engines_behind_the_trait_are_told_apart() {
        let kind = |name| TranscriptionEngine::Provider(Arc::new(Named(name))).kind();
        assert_eq!((kind("Cohere"), kind("TinyASR")), (BatchEngine::Cohere, BatchEngine::TinyAsr));
    }

    #[test]
    fn a_running_download_is_told_apart_from_no_model() {
        assert_eq!(why_missing(&[]), Some(Missing::NotDownloaded));
        assert_eq!(why_missing(&[(false, false), (false, false)]), Some(Missing::NotDownloaded));
        assert_eq!(why_missing(&[(false, false), (false, true)]), Some(Missing::Downloading));
        assert_eq!(why_missing(&[(true, false), (false, true)]), None);
    }

    #[test]
    fn a_dictation_never_replaces_a_model_that_is_in_use() {
        assert!(stays("large-v3", "large-v3", false) && stays("large-v3", "large-v3", true));
        assert!(stays("large-v3", "small", true));
        assert!(!stays("large-v3", "small", false));
    }

    #[tokio::test]
    async fn a_dictation_with_cohere_waits_while_a_recording_loads_its_model() {
        use futures_util::FutureExt;
        crate::cohere_engine::commands::init_engine_without_models();
        let recording = acquire_engine_lifecycle_lock().await;
        let mut dictation = Box::pin(cohere_for_dictation("transcribe-2-nano", None));
        assert!((&mut dictation).now_or_never().is_none());
        drop(recording);
        assert!(dictation.await.err().unwrap().contains("not downloaded"));
    }
}
