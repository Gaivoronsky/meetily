use std::process::Command;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::collections::HashSet;
use serde::{Deserialize, Serialize};
use tauri::{command, AppHandle, Emitter, Runtime};
use reqwest::Client;
use tokio::time::{timeout, Duration, sleep};
use futures_util::StreamExt;
use once_cell::sync::Lazy;
use crate::ollama::metadata::ModelMetadataCache;
use crate::utils::{answer_snippet, log_snippet, url_origin_for_log};

/// The models that are downloaded now
static DOWNLOADING_MODELS: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

/// A model is among them as long as this lives, so no way out of a download can forget to take it away.
struct Downloading<'a>(&'a str);

impl<'a> Downloading<'a> {
    /// None if somebody downloads it already
    fn begin(model: &'a str) -> Option<Self> {
        Self::models().insert(model.to_string()).then(|| Self(model))
    }

    fn models() -> MutexGuard<'static, HashSet<String>> {
        DOWNLOADING_MODELS.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Downloading<'_> {
    fn drop(&mut self) {
        Self::models().remove(self.0);
    }
}

// Global cache for model metadata (5 minute TTL)
static METADATA_CACHE: Lazy<ModelMetadataCache> = Lazy::new(|| {
    ModelMetadataCache::new(Duration::from_secs(300))
});

// Error categorization for better error handling and user feedback
#[derive(Debug)]
pub enum OllamaError {
    Timeout,
    NetworkError(String),
    InvalidEndpoint(String),
    ServerError(String),
    NoModelsFound,
    ParseError(String),
}

impl std::fmt::Display for OllamaError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            OllamaError::Timeout => write!(f, "Request timed out after 5 seconds. Please check if the Ollama server is running."),
            OllamaError::NetworkError(msg) => write!(f, "Network error: {}. Please check your connection and endpoint URL.", msg),
            OllamaError::InvalidEndpoint(msg) => write!(f, "Invalid endpoint: {}. Please check the URL format.", msg),
            OllamaError::ServerError(msg) => write!(f, "Ollama server error: {}", msg),
            OllamaError::NoModelsFound => write!(f, "No models found on the Ollama server. Please pull models using 'ollama pull <model>'."),
            OllamaError::ParseError(msg) => write!(f, "Failed to parse server response: {}", msg),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct OllamaModel {
    pub name: String,
    pub id: String,
    pub size: String,
    pub modified: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct OllamaApiResponse {
    models: Vec<OllamaApiModel>,
}

#[derive(Debug, Serialize, Deserialize)]
struct OllamaApiModel {
    name: String,
    model: String,
    modified_at: String,
    size: i64,
}

// Helper function to check if endpoint is localhost
fn is_localhost_endpoint(endpoint: Option<&str>) -> bool {
    match endpoint {
        None | Some("") => true,
        Some(url) => {
            url.contains("localhost") ||
            url.contains("127.0.0.1") ||
            url.contains("::1")
        }
    }
}

// Helper function to validate endpoint URL format
fn validate_endpoint_url(url: &str) -> Result<(), OllamaError> {
    if url.is_empty() {
        return Ok(()); // Empty is valid (uses default)
    }

    // Check if URL starts with http:// or https://
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(OllamaError::InvalidEndpoint(
            "URL must start with http:// or https://".to_string()
        ));
    }

    Ok(())
}

#[command]
pub async fn get_ollama_models(endpoint: Option<String>) -> Result<Vec<OllamaModel>, String> {
    // Validate endpoint format if provided
    if let Some(ref ep) = endpoint {
        if let Err(e) = validate_endpoint_url(ep) {
            return Err(e.to_string());
        }
    }

    // Add timeout wrapper (5 seconds max)
    match timeout(
        Duration::from_secs(5),
        get_models_via_http_with_retry(endpoint.as_deref())
    ).await {
        Ok(Ok(models)) => {
            if models.is_empty() {
                Err(OllamaError::NoModelsFound.to_string())
            } else {
                Ok(models)
            }
        }
        Ok(Err(http_err)) => {
            // Only fallback to CLI if endpoint is localhost/empty
            if is_localhost_endpoint(endpoint.as_deref()) {
                get_models_via_cli().map_err(|cli_err| {
                    format!("{}\n\nAlso tried CLI: {}", http_err, cli_err)
                })
            } else {
                Err(http_err)
            }
        }
        Err(_) => Err(OllamaError::Timeout.to_string()),
    }
}

// HTTP request with retry logic and exponential backoff
async fn get_models_via_http_with_retry(endpoint: Option<&str>) -> Result<Vec<OllamaModel>, String> {
    const MAX_RETRIES: u32 = 2;
    const INITIAL_BACKOFF_MS: u64 = 300;

    let mut last_error = String::new();

    for attempt in 0..=MAX_RETRIES {
        match get_models_via_http_async(endpoint).await {
            Ok(models) => return Ok(models),
            Err(e) => {
                last_error = e.clone();

                // Don't retry on certain errors
                if e.contains("Invalid endpoint") || e.contains("404") {
                    return Err(e);
                }

                // If not the last attempt, wait with exponential backoff
                if attempt < MAX_RETRIES {
                    let backoff_duration = INITIAL_BACKOFF_MS * 2_u64.pow(attempt);
                    sleep(Duration::from_millis(backoff_duration)).await;
                }
            }
        }
    }

    Err(format!("Failed after {} retries: {}", MAX_RETRIES, last_error))
}

async fn get_models_via_http_async(endpoint: Option<&str>) -> Result<Vec<OllamaModel>, String> {
    let client = Client::new();
    let base_url = endpoint.unwrap_or("http://localhost:11434");
    let url = format!("{}/api/tags", base_url);

    let response = client
        .get(&url)
        .timeout(Duration::from_secs(3)) // Per-request timeout
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                OllamaError::NetworkError("Connection timed out".to_string()).to_string()
            } else if e.is_connect() {
                OllamaError::NetworkError(format!("Cannot connect to {}. Please check if the server is running.", url_origin_for_log(base_url))).to_string()
            } else {
                OllamaError::NetworkError(e.without_url().to_string()).to_string()
            }
        })?;

    if !response.status().is_success() {
        return Err(OllamaError::ServerError(
            format!("HTTP {}: Server returned an error", response.status())
        ).to_string());
    }

    let api_response: OllamaApiResponse = response
        .json()
        .await
        .map_err(|e| OllamaError::ParseError(e.to_string()).to_string())?;

    Ok(api_response.models.into_iter().map(|m| OllamaModel {
        name: m.name,
        id: m.model,
        size: format_size(m.size),
        modified: m.modified_at,
    }).collect())
}

fn get_models_via_cli() -> Result<Vec<OllamaModel>, String> {
    let output = Command::new("ollama")
        .arg("list")
        .output()
        .map_err(|e| {
            OllamaError::NetworkError(
                format!("Ollama CLI not found or not in PATH: {}", e)
            ).to_string()
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(OllamaError::ServerError(
            format!("Ollama CLI error: {}", stderr)
        ).to_string());
    }

    let output_str = String::from_utf8_lossy(&output.stdout);
    let mut models = Vec::new();

    // Skip the header line
    for line in output_str.lines().skip(1) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 4 {
            models.push(OllamaModel {
                name: parts[0].to_string(),
                id: parts[1].to_string(),
                size: format!("{} {}", parts[2], parts[3]),
                modified: parts[4..].join(" "),
            });
        }
    }

    if models.is_empty() {
        return Err(OllamaError::NoModelsFound.to_string());
    }

    Ok(models)
}

fn format_size(size: i64) -> String {
    if size < 1024 {
        format!("{} B", size)
    } else if size < 1024 * 1024 {
        format!("{:.1} KB", size as f64 / 1024.0)
    } else if size < 1024 * 1024 * 1024 {
        format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", size as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DownloadProgress {
    pub status: String,
    pub completed: u64,
    pub total: u64,
}

/// For a whole download
const PULL_LIMIT: Duration = Duration::from_secs(600);

#[command]
pub async fn pull_ollama_model<R: Runtime>(
    app_handle: AppHandle<R>,
    model_name: String,
    endpoint: Option<String>,
) -> Result<(), String> {
    download(&app_handle, &model_name, endpoint.as_deref(), PULL_LIMIT).await
}

/// The page learns the end from one event, whatever it is. Before that the mark goes, so that the user can try again at once.
async fn download<R: Runtime>(app: &AppHandle<R>, model: &str, endpoint: Option<&str>, limit: Duration) -> Result<(), String> {
    // Ollama stops when nobody listens any more
    let _awake = crate::audio::awake::Awake::without_nap("Downloading a model");
    let Some(downloading) = Downloading::begin(model) else {
        log::warn!("Model {} is already being downloaded, ignoring duplicate request", model);
        // No event: it would end the other download in the page
        return Err(format!("{model} is already being downloaded"));
    };
    log::info!("Downloading the Ollama model {}", model);
    let result = pull(app, model, endpoint, limit).await;
    drop(downloading);
    let _ = match &result {
        Ok(()) => {
            log::info!("Ollama model {} downloaded successfully", model);
            app.emit("ollama-model-download-complete", serde_json::json!({ "modelName": model }))
        }
        Err(error) => {
            log::warn!("Could not download the Ollama model {}: {}", model, log_snippet(error, 200));
            app.emit("ollama-model-download-error", serde_json::json!({ "modelName": model, "error": error }))
        }
    };
    result
}

/// An error is the reason for the user.
async fn pull<R: Runtime>(app: &AppHandle<R>, model: &str, endpoint: Option<&str>, limit: Duration) -> Result<(), String> {
    let base_url = endpoint.unwrap_or("http://localhost:11434");
    let reason = |e: reqwest::Error| {
        if e.is_timeout() {
            format!("It was not ready after {} minutes. You can download it in a terminal: ollama pull {model}", PULL_LIMIT.as_secs() / 60)
        } else if e.is_connect() {
            // The page looks for this beginning, see `isOllamaNotInstalledError`
            format!("Cannot connect to {}. Check whether Ollama is running.", url_origin_for_log(base_url))
        } else {
            format!("The connection to Ollama has failed: {}", e.without_url())
        }
    };

    let response = Client::new()
        .post(format!("{base_url}/api/pull"))
        .json(&serde_json::json!({ "name": model, "stream": true }))
        .timeout(limit)
        .send()
        .await
        .map_err(reason)?;

    let status = response.status();
    if !status.is_success() {
        let answer = answer_snippet(&response.text().await.unwrap_or_default());
        return Err(format!("Ollama answers with the error {status}{}", answer.map(|answer| format!(": {answer}")).unwrap_or_default()));
    }

    // Process streaming response (NDJSON format)
    let mut stream = response.bytes_stream();
    let mut buffer = String::new();
    let mut last_progress = 0u8;

    while let Some(chunk) = stream.next().await {
        buffer.push_str(&String::from_utf8_lossy(&chunk.map_err(reason)?));

        // Process complete lines
        while let Some(newline_pos) = buffer.find('\n') {
            let line = buffer[..newline_pos].trim().to_string();
            buffer = buffer[newline_pos + 1..].to_string();

            let Ok(json) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            if let Some(error) = json.get("error").and_then(|v| v.as_str()) {
                return Err(error.to_string());
            }
            let (Some(completed), Some(total)) = (
                json.get("completed").and_then(|v| v.as_u64()),
                json.get("total").and_then(|v| v.as_u64()),
            ) else { continue };
            if total == 0 {
                continue;
            }
            // Each part of a model begins with zero again. An event only for another percentage
            let progress = ((completed as f64 / total as f64) * 100.0) as u8;
            if progress != last_progress {
                log::info!("Ollama download progress for {}: {}%", model, progress);
                let _ = app.emit("ollama-model-download-progress", serde_json::json!({ "modelName": model, "progress": progress }));
                last_progress = progress;
            }
        }
    }
    Ok(())
}

#[command]
pub async fn delete_ollama_model(
    model_name: String,
    endpoint: Option<String>,
) -> Result<(), String> {
    let client = Client::new();
    let base_url = endpoint.as_deref().unwrap_or("http://localhost:11434");
    let url = format!("{}/api/delete", base_url);

    let payload = serde_json::json!({
        "name": model_name
    });

    log::info!("Deleting Ollama model: {}", model_name);

    let response = client
        .delete(&url)
        .json(&payload)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                format!("Delete request timed out for model: {}", model_name)
            } else if e.is_connect() {
                format!("Cannot connect to {}. Please check if the Ollama server is running.", url_origin_for_log(base_url))
            } else {
                format!("Failed to delete model: {}", e.without_url())
            }
        })?;

    if !response.status().is_success() {
        let status = response.status();
        let error_text = response.text().await.unwrap_or_else(|_| "Unknown error".to_string());
        return Err(format!("Failed to delete model (HTTP {}): {}", status, error_text));
    }

    log::info!("Successfully deleted Ollama model: {}", model_name);

    Ok(())
}

/// Get the context size for a specific Ollama model
///
/// This command fetches model metadata and returns the context size.
/// Results are cached for 5 minutes to avoid repeated API calls.
///
/// # Arguments
/// * `model_name` - Name of the model (e.g., "llama3.2:1b")
/// * `endpoint` - Optional custom Ollama endpoint
///
/// # Returns
/// Context size in tokens, or error message
#[command]
pub async fn get_ollama_model_context(
    model_name: String,
    endpoint: Option<String>,
) -> Result<usize, String> {
    log::info!("Fetching context size for model: {}", model_name);

    match METADATA_CACHE.get_or_fetch(&model_name, endpoint.as_deref()).await {
        Ok(metadata) => {
            log::info!(
                "Model {} context size: {} tokens",
                model_name,
                metadata.context_size
            );
            Ok(metadata.context_size)
        }
        Err(e) => {
            log::warn!(
                "Failed to fetch context for {}: {}. Returning default 4000",
                model_name,
                e
            );
            // Return default instead of error for better UX
            Ok(4000)
        }
    }
}

// The app of the tests is a part of tauri only there, see Cargo.toml
#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tauri::Listener;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// What the page hears: the name of each event without "ollama-model-download-", and its reason
    fn listen(app: &tauri::App<tauri::test::MockRuntime>) -> Arc<Mutex<Vec<(&'static str, String)>>> {
        let heard = Arc::new(Mutex::new(Vec::new()));
        for name in ["progress", "complete", "error"] {
            let heard = heard.clone();
            app.listen(format!("ollama-model-download-{name}"), move |event| {
                let payload: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
                heard.lock().unwrap().push((name, payload["error"].as_str().unwrap_or_default().to_string()));
            });
        }
        heard
    }

    /// An Ollama that says this to one question and hangs up, or does not hang up
    async fn ollama(answer: &'static str, hangs_up: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut connection, _) = listener.accept().await.unwrap();
            let _ = connection.read(&mut [0; 4096]).await;
            connection.write_all(answer.as_bytes()).await.unwrap();
            if !hangs_up {
                std::future::pending::<()>().await;
            }
        });
        address
    }

    const FINE: &str = "HTTP/1.1 200 OK\r\nConnection: close\r\n";

    #[tokio::test]
    async fn every_way_out_of_a_download_is_told_once_and_lets_the_user_try_again() {
        let app = tauri::test::mock_app();
        let heard = listen(&app);
        let (limit, short) = (Duration::from_secs(20), Duration::from_millis(300));
        // Nobody listens there any more
        let nobody = {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            format!("http://{}", listener.local_addr().unwrap())
        };
        let answer = |rest: &str| -> &'static str { Box::leak(format!("{FINE}{rest}").into_boxed_str()) };
        let refused = "HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n<html>A long page</html>";
        for (address, limit, reason) in [
            (nobody, limit, "Cannot connect to http://127.0.0.1:"),
            (ollama("", false).await, short, "It was not ready after 10 minutes."),
            (ollama(answer("\r\n{\"status\":\"pulling\"}\n"), false).await, short, "It was not ready after 10 minutes."),
            (ollama(answer("Content-Length: 900\r\n\r\n{}\n"), true).await, limit, "The connection to Ollama has failed"),
            (ollama(refused, true).await, limit, "Ollama answers with the error 502 Bad Gateway"),
            (ollama(answer("\r\n{\"error\":\"pull model manifest: file does not exist\"}\n"), true).await, limit, "pull model manifest: file does not exist"),
        ] {
            let error = download(app.handle(), "ways-out", Some(&address), limit).await.unwrap_err();
            assert!(error.starts_with(reason) && !error.contains('<'), "{error}");
            assert_eq!(std::mem::take(&mut *heard.lock().unwrap()), [("error", error)]);
            assert!(!Downloading::models().contains("ways-out"));
        }

        // The second part of the model begins with zero again
        let parts = answer("\r\n{\"completed\":5,\"total\":10}\n{\"completed\":1,\"total\":10}\n\n{\"status\":\"success\"}\n");
        download(app.handle(), "ways-out", Some(&ollama(parts, true).await), limit).await.unwrap();
        let names = heard.lock().unwrap().iter().map(|(name, _)| *name).collect::<Vec<_>>();
        assert_eq!(names, ["progress", "progress", "complete"]);
        assert!(!Downloading::models().contains("ways-out"));
    }

    #[tokio::test]
    async fn a_model_is_downloaded_only_once_at_a_time() {
        let app = tauri::test::mock_app();
        let heard = listen(&app);
        let first = Downloading::begin("at-a-time").unwrap();
        let error = download(app.handle(), "at-a-time", None, PULL_LIMIT).await.unwrap_err();
        assert_eq!(error, "at-a-time is already being downloaded");
        // The first one goes on
        assert!(heard.lock().unwrap().is_empty() && Downloading::models().contains("at-a-time"));
        drop(first);
        assert!(Downloading::begin("at-a-time").is_some());
    }
}
