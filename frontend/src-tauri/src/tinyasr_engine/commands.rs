//! Tauri commands for TinyASR models.

use super::download::DownloadError;
use super::engine::{
    ensure_language_supported, ModelInfo, ModelStatus, TinyAsrEngine, TinyAsrSession,
};
use std::sync::{Arc, OnceLock};
use tauri::{command, AppHandle, Emitter, Manager, Runtime};

static ENGINE: OnceLock<Arc<TinyAsrEngine>> = OnceLock::new();

/// Create the engine during app setup. Models live next to the Whisper and Parakeet ones.
pub fn init_engine<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let models_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))?
        .join("models")
        .join("tinyasr");
    let engine = TinyAsrEngine::new(models_dir).map_err(|e| e.to_string())?;
    let _ = ENGINE.set(Arc::new(engine));
    Ok(())
}

pub fn engine() -> Result<Arc<TinyAsrEngine>, String> {
    ENGINE.get().cloned().ok_or_else(|| "TinyASR engine not initialized".to_string())
}

/// Load a model after checking that it can serve the language preference.
/// Another pack is never used instead: it would transcribe in the wrong language.
pub async fn start_session(model: &str, language: Option<&str>) -> Result<TinyAsrSession, String> {
    if model.is_empty() {
        return Err("No TinyASR model is selected. Please choose one in the settings.".to_string());
    }
    ensure_language_supported(model, language)?;
    engine()?.start_session(model).await.map_err(|e| e.to_string())
}

#[command]
pub async fn tinyasr_init() -> Result<(), String> {
    engine().map(|_| ())
}

#[command]
pub async fn tinyasr_get_available_models() -> Result<Vec<ModelInfo>, String> {
    Ok(engine()?.models())
}

#[command]
pub async fn tinyasr_has_available_models() -> Result<bool, String> {
    Ok(engine()?.models().iter().any(|model| model.status == ModelStatus::Available))
}

#[command]
pub async fn tinyasr_download_model<R: Runtime>(
    app_handle: AppHandle<R>,
    model_name: String,
) -> Result<(), String> {
    let _awake = crate::audio::awake::Awake::without_nap("Downloading a model");
    let emit = |event: &str, payload: serde_json::Value| {
        if let Err(e) = app_handle.emit(event, payload) {
            log::error!("Failed to emit {}: {}", event, e);
        }
    };
    let progress = |percent: u8, status: &str| {
        emit(
            "tinyasr-model-download-progress",
            serde_json::json!({ "modelName": model_name, "progress": percent, "status": status }),
        );
    };

    match engine()?.download_model(&model_name, |percent| progress(percent, "downloading")).await {
        Ok(()) => {
            log::info!("TinyASR model '{}' downloaded", model_name);
            emit(
                "tinyasr-model-download-complete",
                serde_json::json!({ "modelName": model_name }),
            );
            Ok(())
        }
        Err(DownloadError::Cancelled) => {
            log::info!("TinyASR model '{}' download cancelled", model_name);
            progress(0, "cancelled");
            Ok(())
        }
        Err(DownloadError::Failed(error)) => {
            log::error!("TinyASR model '{}' download failed: {}", model_name, error);
            emit(
                "tinyasr-model-download-error",
                serde_json::json!({ "modelName": model_name, "error": error }),
            );
            Err(error)
        }
    }
}

#[command]
pub async fn tinyasr_cancel_download(model_name: String) -> Result<bool, String> {
    Ok(engine()?.cancel_download(&model_name))
}

#[command]
pub async fn tinyasr_delete_model(model_name: String) -> Result<(), String> {
    engine()?.delete_model(&model_name).await.map_err(|e| e.to_string())
}
