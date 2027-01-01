/// Summary module - handles all meeting summary generation functionality
///
/// This module contains:
/// - LLM client for communicating with various AI providers (OpenAI, Claude, Groq, Gemini, Grok, Ollama, OpenRouter, CustomOpenAI)
/// - Processor for chunking transcripts and generating summaries
/// - Service layer for orchestrating summary generation
/// - Templates for structured meeting summary generation
/// - Tauri commands for frontend integration

use serde::{Deserialize, Serialize};

/// Custom OpenAI-compatible endpoint configuration
/// Stored as JSON in the database and used for connecting to any OpenAI-compatible API server
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomOpenAIConfig {
    /// Base URL of the OpenAI-compatible API endpoint (e.g., "http://localhost:8000/v1")
    pub endpoint: String,
    /// API key for authentication (optional if server doesn't require it)
    #[serde(rename = "apiKey")]
    pub api_key: Option<String>,
    /// Model identifier to use (e.g., "gpt-4", "llama-3-70b", "mistral-7b")
    pub model: String,
    /// Maximum tokens for completion (optional)
    #[serde(rename = "maxTokens")]
    pub max_tokens: Option<i32>,
    /// Temperature parameter (0.0-2.0, optional)
    pub temperature: Option<f32>,
    /// Top-P sampling parameter (0.0-1.0, optional)
    #[serde(rename = "topP")]
    pub top_p: Option<f32>,
}

pub mod claude_code;
pub mod commands;
pub mod hosted_models;
pub(crate) mod language_detection;
pub mod llm_client;
pub(crate) mod metadata;
pub mod processor;
pub mod saved_model;
pub mod service;
pub mod summary_engine;
pub mod template_commands;
pub mod templates;
pub(crate) mod times;

// Re-export Tauri commands (with their generated __cmd__ variants)
pub use commands::{
    __cmd__api_cancel_summary, __cmd__api_detect_transcript_summary_language,
    __cmd__api_get_meeting_detected_summary_language, __cmd__api_get_meeting_summary_language,
    __cmd__api_get_summary, __cmd__api_process_transcript,
    __cmd__api_save_meeting_detected_summary_language, __cmd__api_save_meeting_summary,
    __cmd__api_save_meeting_summary_language, __tauri_command_name_api_cancel_summary,
    __tauri_command_name_api_detect_transcript_summary_language,
    __tauri_command_name_api_get_meeting_detected_summary_language,
    __tauri_command_name_api_get_meeting_summary_language,
    __tauri_command_name_api_get_summary, __tauri_command_name_api_process_transcript,
    __tauri_command_name_api_save_meeting_detected_summary_language,
    __tauri_command_name_api_save_meeting_summary,
    __tauri_command_name_api_save_meeting_summary_language, api_cancel_summary,
    api_detect_transcript_summary_language, api_get_meeting_detected_summary_language,
    api_get_meeting_summary_language, api_get_summary, api_process_transcript,
    api_save_meeting_detected_summary_language, api_save_meeting_summary,
    api_save_meeting_summary_language,
};

// Re-export template commands
pub use template_commands::{
    __cmd__api_get_template_details, __cmd__api_list_templates, __cmd__api_validate_template,
    __tauri_command_name_api_get_template_details, __tauri_command_name_api_list_templates,
    __tauri_command_name_api_validate_template,
    api_get_template_details, api_list_templates, api_validate_template,
};

// Re-export commonly used items
pub use llm_client::LLMProvider;
pub use processor::{chunk_text, extract_meeting_name_from_markdown, rough_token_count};
pub use service::SummaryService;

/// Makes the local model the default for summaries, unless there is a choice already. Nothing is
/// downloaded for it. A model that sends transcripts away is only ever set by the user.
pub async fn ensure_default_model(pool: &sqlx::SqlitePool) -> Result<(), sqlx::Error> {
    use crate::database::repositories::setting::SettingsRepository;

    if SettingsRepository::get_model_config(pool).await?.is_some() {
        return Ok(());
    }
    let model = summary_engine::commands::get_recommended_summary_model_for_current_system().unwrap_or("qwen3.5:2b");
    SettingsRepository::save_model_config(pool, "builtin-ai", model, "large-v3", None).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::setting::SettingsRepository;

    #[tokio::test]
    async fn summaries_stay_local_until_the_user_chooses_and_the_choice_is_kept() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();

        ensure_default_model(&pool).await.unwrap();
        let provider = SettingsRepository::get_model_config(&pool).await.unwrap().unwrap().provider;
        assert_eq!(provider, "builtin-ai");

        SettingsRepository::save_model_config(&pool, "claude-code", "opus", "large-v3", None).await.unwrap();
        ensure_default_model(&pool).await.unwrap();
        let chosen = SettingsRepository::get_model_config(&pool).await.unwrap().unwrap();
        assert_eq!((chosen.provider.as_str(), chosen.model.as_str()), ("claude-code", "opus"));
    }
}
