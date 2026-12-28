//! One request to the model that the user has chosen for summaries, whatever its provider.

use super::llm_client::{generate_summary, LLMProvider};
use crate::database::repositories::setting::SettingsRepository;
use sqlx::SqlitePool;
use std::path::PathBuf;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub const TOO_LONG: &str = "The language model took too long.";

/// After `limit` it is stopped, not only left: the built-in model would write its answer into the next request.
pub async fn ask(pool: &SqlitePool, data_dir: PathBuf, instructions: &str, message: &str, limit: Duration) -> Result<String, String> {
    let database = |e: sqlx::Error| format!("The settings of the summary model cannot be read: {}", e);
    let config = SettingsRepository::get_model_config(pool)
        .await
        .map_err(database)?
        .ok_or("Choose a summary model in the settings first.")?;
    let provider = LLMProvider::from_str(&config.provider)?;
    let custom = match provider {
        LLMProvider::CustomOpenAI => Some(
            SettingsRepository::get_custom_openai_config(pool)
                .await
                .map_err(database)?
                .ok_or("Set up the custom provider for summaries first.")?,
        ),
        _ => None,
    };
    let key = match (&provider, &custom) {
        (_, Some(custom)) => custom.api_key.clone().unwrap_or_default(),
        (LLMProvider::Ollama | LLMProvider::BuiltInAI | LLMProvider::ClaudeCode, _) => String::new(),
        _ => SettingsRepository::get_api_key(pool, &config.provider)
            .await
            .map_err(database)?
            .filter(|key| !key.is_empty())
            .ok_or_else(|| format!("There is no API key for {}.", config.provider))?,
    };
    let client = reqwest::Client::new();
    let stop = CancellationToken::new();
    let answer = generate_summary(
        &client,
        &provider,
        &config.model,
        &key,
        instructions,
        message,
        config.ollama_endpoint.as_deref(),
        custom.as_ref().map(|custom| custom.endpoint.as_str()),
        custom.as_ref().and_then(|custom| custom.max_tokens).map(|tokens| tokens as u32),
        custom.as_ref().and_then(|custom| custom.temperature),
        custom.as_ref().and_then(|custom| custom.top_p),
        Some(&data_dir),
        Some(&stop),
    );
    tokio::pin!(answer);
    tokio::select! {
        answer = &mut answer => Ok(answer?.content),
        _ = tokio::time::sleep(limit) => {
            stop.cancel();
            let _ = answer.await;
            Err(TOO_LONG.to_string())
        }
    }
}
