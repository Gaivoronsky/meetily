//! Google and xAI. Both take the same requests as OpenAI, at an address of their own.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
use tauri::command;

/// https://aistudio.google.com/docs/openai
pub const GEMINI: &str = "https://generativelanguage.googleapis.com/v1beta/openai";
/// https://docs.grok.com/developers/rest-api-reference/inference/chat-completions. Its newer "responses" keep what they
/// were asked, these do not.
pub const GROK: &str = "https://api.grok.com/v1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model {
    id: String,
}

/// The models that this key can use. The interface has some names for the case that nobody answers.
#[command]
pub async fn get_gemini_models(api_key: String) -> Result<Vec<Model>, String> {
    Ok(gemini_models(&ask(&format!("{GEMINI}/models"), &api_key).await?))
}

/// https://docs.grok.com/developers/rest-api-reference/inference/models
#[command]
pub async fn get_grok_models(api_key: String) -> Result<Vec<Model>, String> {
    Ok(models_in(&ask(&format!("{GROK}/language-models"), &api_key).await?, "models"))
}

async fn ask(address: &str, key: &str) -> Result<Value, String> {
    let answer = reqwest::Client::new().get(address).bearer_auth(key.trim()).timeout(Duration::from_secs(5)).send().await;
    let answer = answer.and_then(|answer| answer.error_for_status()).map_err(|e| format!("The models are not listed: {e}"))?;
    answer.json().await.map_err(|e| format!("The list of the models is not readable: {e}"))
}

fn models_in(answer: &Value, list: &str) -> Vec<Model> {
    let models = answer.get(list).and_then(Value::as_array).into_iter().flatten();
    models.filter_map(|model| Some(Model { id: model.get("id")?.as_str()?.to_string() })).collect()
}

/// Its list also has the models that make pictures, speech and numbers.
fn gemini_models(answer: &Value) -> Vec<Model> {
    const OTHERS: [&str; 9] = ["image", "tts", "audio", "live", "embedding", "omni", "robotics", "computer-use", "transcribe"];
    let names = models_in(answer, "data").into_iter().map(|model| model.id.trim_start_matches("models/").to_string());
    names.filter(|id| id.starts_with("gemini-") && !OTHERS.iter().any(|other| id.contains(other))).map(|id| Model { id }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn ids(models: Vec<Model>) -> Vec<String> {
        models.into_iter().map(|model| model.id).collect()
    }

    #[test]
    fn only_models_that_write_are_listed() {
        let list = |ids: &[&str]| ids.iter().map(|id| json!({ "id": id, "object": "model" })).collect::<Vec<_>>();
        let gemini = json!({ "object": "list", "data": list(&["models/gemini-3.8-flash", "models/gemini-2.5-flash-image", "models/gemini-embedding-2", "models/veo-3", "gemini-flash-latest"]) });
        assert_eq!(ids(gemini_models(&gemini)), ["gemini-3.8-flash", "gemini-flash-latest"]);
        assert_eq!(ids(models_in(&json!({ "models": list(&["grok-4.7", "grok-4.6"]) }), "models")), ["grok-4.7", "grok-4.6"]);
        assert!(gemini_models(&json!({ "error": "no" })).is_empty() && models_in(&json!([]), "models").is_empty());
    }

    #[tokio::test]
    async fn the_key_is_sent_in_the_header_only() {
        let answer = |status: &'static str| async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = format!("http://{}/v1/language-models", listener.local_addr().unwrap());
            let asked = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                let (mut request, mut part) = (Vec::new(), [0; 1024]);
                while !request.windows(4).any(|end| end == b"\r\n\r\n") {
                    let count = stream.read(&mut part).await.unwrap();
                    request.extend_from_slice(&part[..count]);
                }
                stream.write_all(format!("HTTP/1.1 {status}\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}").as_bytes()).await.unwrap();
                String::from_utf8(request).unwrap()
            });
            (ask(&address, " made-up-key ").await, asked.await.unwrap())
        };
        let (listed, asked) = answer("200 OK").await;
        assert_eq!(listed, Ok(json!({})));
        assert!(asked.starts_with("GET /v1/language-models HTTP/1.1\r\n") && asked.contains("authorization: Bearer made-up-key\r\n"));
        let (refused, _) = answer("401 No").await;
        assert!(refused.is_err_and(|e| e.contains("401") && !e.contains("made-up-key")));
    }
}
