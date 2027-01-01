//! Tauri commands for the Cohere models.

use super::engine::{ensure_language_supported, CohereEngine, CohereSession, ModelInfo};
use super::model::Transcript;
use crate::tinyasr_engine::download::DownloadError;
use crate::tinyasr_engine::ModelStatus;
use std::sync::{Arc, OnceLock};
use tauri::{command, AppHandle, Emitter, Manager, Runtime};

static ENGINE: OnceLock<Arc<CohereEngine>> = OnceLock::new();

/// Create the engine during app setup. Models live next to those of the other engines.
pub fn init_engine<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let data = app.path().app_data_dir().map_err(|e| format!("Failed to get app data directory: {}", e))?;
    let engine = CohereEngine::new(data.join("models").join("cohere")).map_err(|e| e.to_string())?;
    let _ = ENGINE.set(Arc::new(engine));
    Ok(())
}

/// All tests share this engine. It has no models.
#[cfg(test)]
pub fn init_engine_without_models() {
    ENGINE.get_or_init(|| Arc::new(CohereEngine::new("no models".into()).unwrap()));
}

pub fn engine() -> Result<Arc<CohereEngine>, String> {
    ENGINE.get().cloned().ok_or_else(|| "Cohere engine not initialized".to_string())
}

/// Load a model after checking that it knows the language of the preference. Another one is never used instead.
pub async fn start_session(model: &str, language: Option<&str>, transcript: Transcript) -> Result<CohereSession, String> {
    if model.is_empty() {
        return Err("No Cohere model is selected. Please choose one in the settings.".to_string());
    }
    ensure_language_supported(model, language)?;
    engine()?.start_session(model, transcript).await.map_err(|e| e.to_string())
}

#[command]
pub async fn cohere_init() -> Result<(), String> {
    engine().map(|_| ())
}

#[command]
pub async fn cohere_get_available_models() -> Result<Vec<ModelInfo>, String> {
    Ok(engine()?.models())
}

#[command]
pub async fn cohere_has_available_models() -> Result<bool, String> {
    Ok(engine()?.models().iter().any(|model| model.status == ModelStatus::Available))
}

#[command]
pub async fn cohere_download_model<R: Runtime>(app_handle: AppHandle<R>, model_name: String) -> Result<(), String> {
    let _awake = crate::audio::awake::Awake::without_nap("Downloading a model");
    let emit = |event: &str, payload: serde_json::Value| {
        if let Err(e) = app_handle.emit(event, payload) {
            log::error!("Failed to emit {}: {}", event, e);
        }
    };
    let progress = |percent: u8, status: &str| {
        emit("cohere-model-download-progress", serde_json::json!({ "modelName": model_name, "progress": percent, "status": status }));
    };

    match engine()?.download_model(&model_name, |percent| progress(percent, "downloading")).await {
        Ok(()) => {
            log::info!("Cohere model '{}' downloaded", model_name);
            emit("cohere-model-download-complete", serde_json::json!({ "modelName": model_name }));
            Ok(())
        }
        Err(DownloadError::Cancelled) => {
            log::info!("Cohere model '{}' download cancelled", model_name);
            progress(0, "cancelled");
            Ok(())
        }
        Err(DownloadError::Failed(error)) => {
            log::error!("Cohere model '{}' download failed: {}", model_name, error);
            emit("cohere-model-download-error", serde_json::json!({ "modelName": model_name, "error": error }));
            Err(error)
        }
    }
}

#[command]
pub async fn cohere_cancel_download(model_name: String) -> Result<bool, String> {
    Ok(engine()?.cancel_download(&model_name))
}

#[command]
pub async fn cohere_delete_model(model_name: String) -> Result<(), String> {
    engine()?.delete_model(&model_name).await.map_err(|e| e.to_string())
}
