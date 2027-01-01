//! One request to a model of the summary settings: the one that writes the summaries, or another one.

use super::llm_client::{can_pass, generate_summary, LLMProvider};
use super::service::Awaited;
use crate::database::repositories::setting::SettingsRepository;
use sqlx::SqlitePool;
use std::path::PathBuf;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub const TOO_LONG: &str = "The language model took too long.";
pub const NO_MODEL: &str = "Choose a summary model in the settings first.";
/// Before the next tries, if a failure can pass by itself. Somebody waits for the answer.
const PAUSES: [Duration; 2] = [Duration::from_millis(800), Duration::from_millis(2500)];

/// `own`: a provider and one of its models, instead of the one that writes the summaries. Its key and its address are
/// those of the settings. After `limit`, and with `stop`, the request is stopped, not only left: the built-in model would
/// write its answer into the next request.
pub async fn ask(
    pool: &SqlitePool,
    data_dir: PathBuf,
    own: Option<(&str, &str)>,
    instructions: &str,
    message: &str,
    limit: Duration,
    stop: &CancellationToken,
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
        None => config.map(|config| (config.provider, config.model)).ok_or(NO_MODEL)?,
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
    let stop = stop.child_token();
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

/// The same for somebody who waits for the answer, such as after a dictation: a model on this computer leaves the search for
/// tasks for it.
pub async fn ask_at_once(pool: &SqlitePool, data_dir: PathBuf, own: Option<(&str, &str)>, instructions: &str, message: &str, limit: Duration) -> Result<String, String> {
    // Before the request, which could not begin otherwise
    let _awaited = is_here(pool, own.map(|(provider, _)| provider)).await.then(Awaited::begin);
    ask(pool, data_dir, own, instructions, message, limit, &CancellationToken::new()).await
}

/// Whether the models of this provider work on this computer, where they are in the way of each other and of a recording.
/// `own` as in `ask`, without the model
pub async fn is_here(pool: &SqlitePool, own: Option<&str>) -> bool {
    let provider = match own {
        Some(provider) => provider.to_string(),
        None => match SettingsRepository::get_model_config(pool).await {
            Ok(Some(config)) => config.provider,
            _ => return false,
        },
    };
    match LLMProvider::from_str(&provider) {
        Ok(LLMProvider::Ollama | LLMProvider::BuiltInAI) => true,
        Ok(LLMProvider::CustomOpenAI) => SettingsRepository::get_custom_openai_config(pool).await.ok().flatten().is_some_and(|config| leads_here(&config.endpoint)),
        _ => false,
    }
}

fn leads_here(endpoint: &str) -> bool {
    let host = reqwest::Url::parse(endpoint.trim()).ok().and_then(|url| url.host_str().map(str::to_string));
    host.is_some_and(|host| ["localhost", "127.0.0.1", "[::1]"].contains(&host.as_str()))
}

#[cfg(test)]
mod tests {
    use super::super::llm_client::tests::{read_http_request, request_json};
    use super::super::service::until_somebody_waits;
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
        let answer = ask(&pool, PathBuf::new(), own, "Correct it.", "helo", Duration::from_secs(20), &CancellationToken::new()).await;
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
    async fn a_model_on_this_computer_is_known() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        assert!(!is_here(&pool, None).await && !is_here(&pool, Some("custom-openai")).await);
        for (provider, expected) in [("ollama", true), ("builtin-ai", true), ("claude", false), ("claude-code", false), ("gone", false)] {
            assert_eq!(is_here(&pool, Some(provider)).await, expected, "{provider}");
        }
        SettingsRepository::save_model_config(&pool, "builtin-ai", "gemma3:1b", "large-v3", None).await.unwrap();
        assert!(is_here(&pool, None).await);
        for (endpoint, expected) in [
            ("http://localhost:1234/v1", true), ("http://127.0.0.1:8000", true), (" http://[::1]:8000/v1", true), ("http://LOCALHOST/v1", true),
            ("https://localhost.example.com/v1", false), ("https://example.com/localhost", false), ("http://192.168.1.5:1234/v1", false), ("localhost", false),
        ] {
            assert_eq!(leads_here(endpoint), expected, "{endpoint}");
        }
        let config = CustomOpenAIConfig { endpoint: "http://localhost:1234/v1".into(), api_key: None, model: "small".into(), max_tokens: None, temperature: None, top_p: None };
        SettingsRepository::save_custom_openai_config(&pool, &config).await.unwrap();
        assert!(is_here(&pool, Some("custom-openai")).await);
    }

    #[tokio::test]
    async fn a_dictation_is_announced_before_its_request() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        SettingsRepository::save_model_config(&pool, "ollama", "gemma3:1b", "large-v3", Some(&address)).await.unwrap();
        let server = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            // The search for tasks hears of it, and leaves the model
            tokio::time::timeout(Duration::from_secs(10), until_somebody_waits(true)).await.unwrap();
            read_http_request(&mut stream).await;
            let head = format!("HTTP/1.1 200 X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", HELLO.len());
            stream.write_all(format!("{head}{HELLO}").as_bytes()).await.unwrap();
        };
        let (answer, ()) = tokio::join!(ask_at_once(&pool, PathBuf::new(), None, "Correct it.", "helo", Duration::from_secs(20)), server);
        assert_eq!(answer.unwrap(), "Hello.");
        // And begins again after it
        tokio::time::timeout(Duration::from_secs(10), until_somebody_waits(false)).await.unwrap();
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
        let answer = ask(&pool, PathBuf::new(), Some(("groq", "llama")), "", "", PAUSES[0], &CancellationToken::new()).await;
        assert_eq!(answer.unwrap_err(), Error::Refused.to_string());
    }

    #[tokio::test]
    async fn the_limit_counts_for_all_tries() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        assert_eq!(ask(&pool, PathBuf::new(), None, "", "", PAUSES[0], &CancellationToken::new()).await.unwrap_err(), NO_MODEL);
        assert!(ask(&pool, PathBuf::new(), Some(("groq", "llama")), "", "", PAUSES[0], &CancellationToken::new()).await.unwrap_err().contains("no API key"));
        // Nothing listens there
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        SettingsRepository::save_model_config(&pool, "ollama", "gemma3:1b", "large-v3", Some(&format!("http://{free}"))).await.unwrap();
        let begun = std::time::Instant::now();
        assert_eq!(ask(&pool, PathBuf::new(), None, "", "", Duration::from_millis(200), &CancellationToken::new()).await.unwrap_err(), TOO_LONG);
        assert!(begun.elapsed() < PAUSES[0]);
    }

    #[tokio::test]
    async fn whoever_stops_it_does_not_wait_for_the_answer() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        // Listens, and never answers
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        SettingsRepository::save_model_config(&pool, "ollama", "gemma3:1b", "large-v3", Some(&address)).await.unwrap();
        let (stop, begun) = (CancellationToken::new(), std::time::Instant::now());
        let stops = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            stop.cancel();
        };
        let (answer, ()) = tokio::join!(ask(&pool, PathBuf::new(), None, "", "", Duration::from_secs(20), &stop), stops);
        assert!(answer.is_err() && begun.elapsed() < Duration::from_secs(5));
    }
}
