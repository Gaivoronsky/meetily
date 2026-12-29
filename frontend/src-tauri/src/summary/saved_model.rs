//! One request to a model of the summary settings: the one that writes the summaries, or another one.

use super::llm_client::{can_pass, generate_summary, LLMProvider};
use crate::database::repositories::setting::SettingsRepository;
use sqlx::SqlitePool;
use std::path::PathBuf;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub const TOO_LONG: &str = "The language model took too long.";
/// Before the next tries, if a failure can pass by itself. Somebody waits for the answer.
const PAUSES: [Duration; 2] = [Duration::from_millis(800), Duration::from_millis(2500)];

/// `own`: a provider and one of its models, instead of the one that writes the summaries. Its key and its address are
/// those of the settings. After `limit` the request is stopped, not only left: the built-in model would write its answer
/// into the next request.
pub async fn ask(
    pool: &SqlitePool,
    data_dir: PathBuf,
    own: Option<(&str, &str)>,
    instructions: &str,
    message: &str,
    limit: Duration,
) -> Result<String, String> {
    let database = |e: sqlx::Error| match e {
        // Of the keychain. It says what to do
        sqlx::Error::InvalidArgument(reason) => reason,
        e => format!("The settings of the summary model cannot be read: {}", e),
    };
    let config = SettingsRepository::get_model_config(pool).await.map_err(database)?;
    let ollama_endpoint = config.as_ref().and_then(|config| config.ollama_endpoint.clone());
    let (provider_name, model) = match own {
        Some((provider, model)) => (provider.to_string(), model.to_string()),
        None => config.map(|config| (config.provider, config.model)).ok_or("Choose a summary model in the settings first.")?,
    };
    let provider = LLMProvider::from_str(&provider_name)?;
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
        _ => SettingsRepository::get_api_key(pool, &provider_name)
            .await
            .map_err(database)?
            .filter(|key| !key.is_empty())
            .ok_or_else(|| format!("There is no API key for {}.", provider_name))?,
    };
    let client = reqwest::Client::new();
    let stop = CancellationToken::new();
    let answer = async {
        let mut pauses = PAUSES.into_iter();
        loop {
            let answer = generate_summary(
                &client,
                &provider,
                &model,
                &key,
                instructions,
                message,
                ollama_endpoint.as_deref(),
                custom.as_ref().map(|custom| custom.endpoint.as_str()),
                custom.as_ref().and_then(|custom| custom.max_tokens).map(|tokens| tokens as u32),
                custom.as_ref().and_then(|custom| custom.temperature),
                custom.as_ref().and_then(|custom| custom.top_p),
                Some(&data_dir),
                Some(&stop),
            );
            let pause = match answer.await {
                Err(e) if can_pass(&e) => pauses.next().ok_or(e)?,
                answer => return answer.map(|answer| answer.content),
            };
            stop.run_until_cancelled(tokio::time::sleep(pause)).await;
        }
    };
    tokio::pin!(answer);
    tokio::select! {
        answer = &mut answer => answer,
        _ = tokio::time::sleep(limit) => {
            stop.cancel();
            let _ = answer.await;
            Err(TOO_LONG.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::llm_client::tests::{read_http_request, request_json};
    use super::super::CustomOpenAIConfig;
    use super::*;
    use tokio::io::AsyncWriteExt;

    const HELLO: &str = r#"{"choices":[{"message":{"content":"Hello."}}]}"#;

    /// Asks a server that answers in this way. Returns the answer and the models that it was asked for.
    async fn ask_server(own: Option<(&str, &str)>, answers: Vec<(u16, &'static str)>) -> (Result<String, String>, Vec<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let config = CustomOpenAIConfig { endpoint: endpoint.clone(), api_key: None, model: "strong".into(), max_tokens: None, temperature: None, top_p: None };
        SettingsRepository::save_model_config(&pool, "custom-openai", "strong", "large-v3", Some(&endpoint)).await.unwrap();
        SettingsRepository::save_custom_openai_config(&pool, &config).await.unwrap();
        let count = answers.len();
        let server = tokio::spawn(async move {
            let mut models = Vec::new();
            for (status, answer) in answers {
                let (mut stream, _) = listener.accept().await.unwrap();
                models.push(request_json(&read_http_request(&mut stream).await)["model"].as_str().unwrap().to_string());
                let head = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", answer.len());
                stream.write_all(format!("{head}{answer}").as_bytes()).await.unwrap();
            }
            models
        });
        let answer = ask(&pool, PathBuf::new(), own, "Correct it.", "helo", Duration::from_secs(20)).await;
        let models = server.await.unwrap();
        assert_eq!(models.len(), count);
        (answer, models)
    }

    #[tokio::test]
    async fn another_model_is_asked_without_a_change_of_the_settings() {
        assert_eq!(ask_server(None, vec![(200, HELLO)]).await, (Ok("Hello.".into()), vec!["strong".into()]));
        let (answer, models) = ask_server(Some(("custom-openai", "org/small")), vec![(200, HELLO)]).await;
        assert_eq!((answer.unwrap().as_str(), models), ("Hello.", vec!["org/small".to_string()]));
        // The address of Ollama is the one of the settings, also if another provider writes the summaries
        let (answer, models) = ask_server(Some(("ollama", "gemma3:1b")), vec![(200, HELLO)]).await;
        assert_eq!((answer.unwrap().as_str(), models), ("Hello.", vec!["gemma3:1b".to_string()]));
    }

    #[tokio::test]
    async fn only_what_can_pass_is_asked_again() {
        let (answer, models) = ask_server(None, vec![(503, "busy"), (200, HELLO)]).await;
        assert_eq!((answer.unwrap().as_str(), models.len()), ("Hello.", 2));
        let (answer, _) = ask_server(None, vec![(429, ""), (500, ""), (529, "too much")]).await;
        assert!(answer.unwrap_err().ends_with("too much"));
        for status in [400, 401, 404] {
            assert!(ask_server(None, vec![(status, "no")]).await.0.is_err());
        }
    }

    #[tokio::test]
    async fn a_keychain_that_does_not_answer_is_not_a_missing_key() {
        use crate::api_keys::{tests::{start_with, Memory}, Error};
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let store = Memory::default();
        store.fail(0, Error::Refused);
        let _app = start_with(&store);
        let answer = ask(&pool, PathBuf::new(), Some(("groq", "llama")), "", "", PAUSES[0]).await;
        assert_eq!(answer.unwrap_err(), Error::Refused.to_string());
    }

    #[tokio::test]
    async fn the_limit_counts_for_all_tries() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        assert_eq!(ask(&pool, PathBuf::new(), None, "", "", PAUSES[0]).await.unwrap_err(), "Choose a summary model in the settings first.");
        assert!(ask(&pool, PathBuf::new(), Some(("groq", "llama")), "", "", PAUSES[0]).await.unwrap_err().contains("no API key"));
        // Nothing listens there
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        SettingsRepository::save_model_config(&pool, "ollama", "gemma3:1b", "large-v3", Some(&format!("http://{free}"))).await.unwrap();
        let begun = std::time::Instant::now();
        assert_eq!(ask(&pool, PathBuf::new(), None, "", "", Duration::from_millis(200)).await.unwrap_err(), TOO_LONG);
        assert!(begun.elapsed() < PAUSES[0]);
    }
}
