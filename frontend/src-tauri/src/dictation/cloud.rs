//! Voice models of other companies, with the user's own key. Only for modes that ask for one: it gets the sound.

use super::capture::SAMPLE_RATE;
use super::modes::{BRITISH, TRADITIONAL};
use super::speech::spoken;
use crate::database::repositories::setting::SettingsRepository;
use reqwest::multipart::{Form, Part};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::Serialize;
use sqlx::SqlitePool;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Model {
    /// The provider, as in the settings of the transcription, and its name of the model
    pub id: &'static str,
    pub company: &'static str,
    pub name: &'static str,
    #[serde(skip)]
    address: &'static str,
}

pub const MODELS: [Model; 5] = [
    Model { id: "deepgram/nova-3", company: "Deepgram", name: "Nova-3", address: "https://api.deepgram.com/v1/listen" },
    Model { id: "elevenLabs/scribe_v3", company: "ElevenLabs", name: "Scribe v3", address: "https://api.elevenlabs.io/v1/speech-to-text" },
    Model { id: "openai/gpt-transcribe", company: "OpenAI", name: "GPT Transcribe", address: "https://api.openai.com/v1/audio/transcriptions" },
    Model { id: "groq/whisper-large-v3-turbo", company: "Groq", name: "Whisper v3 Turbo", address: "https://api.groq.com/openai/v1/audio/transcriptions" },
    Model { id: "groq/whisper-large-v3", company: "Groq", name: "Whisper v3", address: "https://api.groq.com/openai/v1/audio/transcriptions" },
];

/// Some companies take at most 25 MB, which are 13 minutes
pub const LONGEST_PIECE: usize = 10 * 60 * SAMPLE_RATE as usize;
/// More would make other words worse
const MOST_WORDS: usize = 50;
/// An answer usually takes one or two seconds
const SLOW_AFTER: Duration = Duration::from_secs(6);
const PAUSES: [Duration; 2] = [Duration::from_millis(800), Duration::from_millis(2500)];

impl Model {
    pub fn find(id: &str) -> Option<Self> {
        MODELS.into_iter().find(|model| model.id == id)
    }

    fn provider(&self) -> &'static str {
        self.id.split_once('/').map_or(self.id, |(provider, _)| provider)
    }

    fn model(&self) -> &'static str {
        self.id.split_once('/').map_or("", |(_, model)| model)
    }

    pub fn is_whisper(&self) -> bool {
        self.model().starts_with("whisper")
    }
}

/// Which companies have a key. The keys themselves stay here.
pub async fn providers_with_key(pool: &SqlitePool) -> Vec<&'static str> {
    let mut found = Vec::new();
    for model in MODELS {
        if !found.contains(&model.provider()) && has_key(pool, model).await {
            found.push(model.provider());
        }
    }
    found
}

pub async fn has_key(pool: &SqlitePool, model: Model) -> bool {
    key(pool, model).await.is_ok()
}

async fn key(pool: &SqlitePool, model: Model) -> Result<String, String> {
    let key = SettingsRepository::get_transcript_api_key(pool, model.provider()).await.map_err(|e| e.to_string())?;
    key.filter(|key| !key.trim().is_empty()).ok_or_else(|| format!("There is no key for {}.", model.company))
}

/// `samples` at `SAMPLE_RATE`. `words` are spellings that may occur.
pub async fn transcribe(pool: &SqlitePool, model: Model, samples: &[f32], language: Option<&str>, words: &[String]) -> Result<String, String> {
    let key = key(pool, model).await?;
    send(model, model.address, key.trim(), super::wav(samples), language, words).await
}

async fn telling_if_slow<T>(company: &'static str, after: Duration, work: impl std::future::Future<Output = T>) -> T {
    let tell = |company| {
        *super::SLOW.lock().unwrap_or_else(|e| e.into_inner()) = company;
        super::send(super::Message::Slow);
    };
    tokio::pin!(work);
    if let Ok(done) = tokio::time::timeout(after, &mut work).await {
        return done;
    }
    tell(Some(company));
    let done = work.await;
    tell(None);
    done
}

/// Some failures pass by themselves.
async fn send(model: Model, address: &str, key: &str, wav: Vec<u8>, language: Option<&str>, words: &[String]) -> Result<String, String> {
    let seconds = wav.len() as u64 / (2 * SAMPLE_RATE as u64);
    let client = Client::builder().connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(20 + seconds / 4)).build().map_err(|e| e.to_string())?;
    let mut pauses = PAUSES.into_iter();
    loop {
        let (reason, can_pass) = match telling_if_slow(model.company, SLOW_AFTER, request(&client, model, address, key, wav.clone(), language, words).send()).await {
            Ok(answer) if answer.status().is_success() => {
                let answer: serde_json::Value = answer.json().await.map_err(|e| e.without_url().to_string())?;
                let text = answer.pointer("/results/channels/0/alternatives/0/transcript").or_else(|| answer.get("text"));
                return text.and_then(|text| text.as_str()).map(str::to_string).ok_or_else(|| format!("{} sent no text.", model.company));
            }
            Ok(answer) => {
                let status = answer.status();
                let reason = match status {
                    StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => format!("{} does not accept the key.", model.company),
                    StatusCode::PAYMENT_REQUIRED => format!("{} wants a payment first.", model.company),
                    StatusCode::TOO_MANY_REQUESTS => format!("{} allows no more requests now.", model.company),
                    _ => format!("{} answered with the error {}.", model.company, status.as_u16()),
                };
                (reason, status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error())
            }
            // Not the address: it has the words in it
            Err(e) => {
                let is_slow = e.is_timeout();
                log::warn!("{}: {}", model.company, e.without_url());
                (format!("{} was not reached.", model.company), !is_slow)
            }
        };
        match pauses.next().filter(|_| can_pass) {
            Some(pause) => tokio::time::sleep(pause).await,
            None => return Err(reason),
        }
    }
}

fn request(client: &Client, model: Model, address: &str, key: &str, wav: Vec<u8>, language: Option<&str>, words: &[String]) -> RequestBuilder {
    // They refuse a request with other letters in a word
    let words = words.iter().map(|word| word.trim()).filter(|word| {
        !word.is_empty() && word.chars().count() <= 50 && !word.contains(['<', '>', '{', '}', '[', ']', '\\', '\r', '\n'])
    });
    let words: Vec<String> = words.take(MOST_WORDS).map(str::to_string).collect();
    let prompt = whisper_prompt(&words, language);
    let language = language.map(|language| spoken(language).to_string());
    let file = || Part::bytes(wav.clone()).file_name("dictation.wav").mime_str("audio/wav").expect("a known type");
    match model.provider() {
        // https://developers.deepgram.com/docs/pre-recorded-audio
        "deepgram" => {
            let mut query = vec![("model", model.model().to_string()), ("smart_format", "true".into())];
            query.push(language.map_or(("detect_language", "true".into()), |language| ("language", language)));
            query.extend(words.into_iter().map(|word| ("keyterm", word)));
            client.post(address).header("Authorization", format!("Token {key}")).header("Content-Type", "audio/wav").query(&query).body(wav)
        }
        // https://elevenlabs.io/docs/api-reference/speech-to-text/convert. Without the words, which cost extra there.
        "elevenLabs" => {
            let form = Form::new().text("model_id", model.model()).text("tag_audio_events", "false").part("file", file());
            let form = language.into_iter().fold(form, |form, language| form.text("language_code", language));
            client.post(address).header("xi-api-key", key).multipart(form)
        }
        // https://developers.openai.com/api/docs/guides/speech-to-text
        "openai" => {
            let form = Form::new().text("model", model.model()).part("file", file());
            let form = language.into_iter().fold(form, |form, language| form.text("languages[]", language));
            let form = words.into_iter().fold(form, |form, word| form.text("keywords[]", word));
            client.post(address).bearer_auth(key).multipart(form)
        }
        // https://console.groq.com/docs/speech-to-text
        _ => {
            let form = Form::new().text("model", model.model()).text("temperature", "0").part("file", file());
            let form = language.into_iter().fold(form, |form, language| form.text("language", language));
            let form = prompt.into_iter().fold(form, |form, prompt| form.text("prompt", prompt));
            client.post(address).bearer_auth(key).multipart(form)
        }
    }
}

/// Whisper takes the spellings from a text that could stand before, also which Chinese characters it writes. It reads
/// only its last 224 parts of words.
pub fn whisper_prompt(words: &[String], language: Option<&str>) -> Option<String> {
    let mut prompt = String::new();
    for word in words {
        if prompt.chars().count() + word.chars().count() > 400 {
            break;
        }
        prompt.push_str(if prompt.is_empty() { "" } else { ", " });
        prompt.push_str(word);
    }
    if !prompt.is_empty() {
        prompt.push('.');
    }
    if language == Some(TRADITIONAL) {
        prompt.push_str("以下是繁體中文的句子。");
    }
    Some(prompt).filter(|prompt| !prompt.is_empty())
}

/// One language, as all of them take it. The settings can also say several, or that it is translated.
pub fn single_language(language: Option<&str>) -> Option<&str> {
    language.filter(|language| matches!(*language, BRITISH | TRADITIONAL) || (2..=3).contains(&language.len()) && language.chars().all(|c| c.is_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Answers one request after another, and returns what it was asked
    async fn server(answers: Vec<(u16, &'static str)>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/listen", listener.local_addr().unwrap());
        let asked = tokio::spawn(async move {
            let mut asked = Vec::new();
            for (status, answer) in answers {
                let (mut stream, _) = listener.accept().await.unwrap();
                let (mut request, mut part) = (Vec::new(), [0; 4096]);
                loop {
                    let count = stream.read(&mut part).await.unwrap();
                    request.extend_from_slice(&part[..count]);
                    let text = String::from_utf8_lossy(&request).into_owned();
                    let Some((head, _)) = text.split_once("\r\n\r\n") else { continue };
                    let length = head.lines().find_map(|line| line.to_lowercase().strip_prefix("content-length: ").map(str::to_string));
                    let start = request.windows(4).position(|four| four == b"\r\n\r\n").unwrap() + 4;
                    if request.len() - start >= length.map_or(0, |length| length.parse().unwrap()) {
                        break;
                    }
                }
                asked.push(String::from_utf8_lossy(&request).into_owned());
                let head = format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", answer.len());
                stream.write_all(format!("{head}{answer}").as_bytes()).await.unwrap();
            }
            asked
        });
        (address, asked)
    }

    async fn ask(id: &str, answers: Vec<(u16, &'static str)>, language: Option<&str>) -> (Result<String, String>, Vec<String>) {
        let (address, asked) = server(answers).await;
        let words = ["Priya".to_string(), "bad\nword".to_string(), "São Paulo".to_string()];
        let answer = send(Model::find(id).unwrap(), &address, "secret", vec![1, 2, 3], language, &words).await;
        (answer, asked.await.unwrap())
    }

    #[tokio::test]
    async fn a_slow_company_is_named_until_it_answers() {
        let slow = || *super::super::SLOW.lock().unwrap();
        assert_eq!(telling_if_slow("Acme", Duration::from_secs(5), async { 1 }).await, 1);
        assert_eq!(slow(), None);
        let work = async {
            tokio::time::sleep(Duration::from_millis(80)).await;
            slow()
        };
        assert_eq!(telling_if_slow("Acme", Duration::from_millis(10), work).await, Some("Acme"));
        assert_eq!(slow(), None);
    }

    #[tokio::test]
    async fn every_company_is_asked_in_its_way() {
        let deepgram = r#"{"results":{"channels":[{"alternatives":[{"transcript":"Hello."}]}]}}"#;
        let (answer, asked) = ask("deepgram/nova-3", vec![(200, deepgram)], None).await;
        assert_eq!(answer.unwrap(), "Hello.");
        let first = asked[0].lines().next().unwrap();
        assert_eq!(first, "POST /listen?model=nova-3&smart_format=true&detect_language=true&keyterm=Priya&keyterm=S%C3%A3o+Paulo HTTP/1.1");
        assert!(asked[0].contains("authorization: Token secret"));

        let text = r#"{"text":"Hello."}"#;
        let (answer, asked) = ask("elevenLabs/scribe_v3", vec![(200, text)], Some("ru")).await;
        assert_eq!(answer.unwrap(), "Hello.");
        assert!(asked[0].contains("xi-api-key: secret") && asked[0].contains("name=\"language_code\"\r\n\r\nru\r\n") && !asked[0].contains("Priya"));

        let (_, asked) = ask("openai/gpt-transcribe", vec![(200, text)], Some("en")).await;
        for part in ["authorization: Bearer secret", "name=\"languages[]\"\r\n\r\nen", "name=\"keywords[]\"\r\n\r\nPriya", "filename=\"dictation.wav\"\r\ncontent-type: audio/wav"] {
            assert!(asked[0].to_lowercase().contains(&part.to_lowercase()), "{part}");
        }
        let (_, asked) = ask("groq/whisper-large-v3", vec![(200, text)], None).await;
        assert!(asked[0].contains("name=\"prompt\"\r\n\r\nPriya, São Paulo.") && !asked[0].contains("name=\"language\""));
        // A spelling is no language there
        let (_, asked) = ask("groq/whisper-large-v3", vec![(200, text)], Some("zh-Hant")).await;
        assert!(asked[0].contains("name=\"language\"\r\n\r\nzh\r\n") && asked[0].contains("繁體中文"));
        let (_, asked) = ask("deepgram/nova-3", vec![(200, deepgram)], Some("en-GB")).await;
        assert!(asked[0].contains("&language=en&"));
    }

    #[tokio::test]
    async fn only_what_can_pass_is_tried_again() {
        let text = r#"{"text":"Hello."}"#;
        let (answer, asked) = ask("openai/gpt-transcribe", vec![(503, ""), (200, text)], None).await;
        assert_eq!((answer.unwrap().as_str(), asked.len()), ("Hello.", 2));
        let (answer, _) = ask("openai/gpt-transcribe", vec![(401, "")], None).await;
        assert_eq!(answer.unwrap_err(), "OpenAI does not accept the key.");
        let (answer, _) = ask("openai/gpt-transcribe", vec![(200, "{}")], None).await;
        assert_eq!(answer.unwrap_err(), "OpenAI sent no text.");
    }

    #[test]
    fn several_languages_are_none() {
        let languages = [Some("ru"), Some("auto"), Some("auto-translate"), Some("en,ru"), None, Some("en-GB")].map(single_language);
        assert_eq!(languages, [Some("ru"), None, None, None, None, Some("en-GB")]);
    }

    #[test]
    fn a_prompt_has_an_end() {
        let many: Vec<String> = (0..200).map(|i| format!("word{i}")).collect();
        assert!(whisper_prompt(&many, None).unwrap().chars().count() < 520);
        assert_eq!(whisper_prompt(&[], Some("zh")), None);
        assert_eq!(whisper_prompt(&["Priya".into()], Some("zh-Hant")).unwrap(), "Priya.以下是繁體中文的句子。");
    }
}
