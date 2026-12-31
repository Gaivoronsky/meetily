//! Voice models of other companies, with the user's own key: they get the sound. Only for modes of the dictation that ask
//! for one, and for a finished meeting if the user chooses one for it.

use super::capture::SAMPLE_RATE;
use super::modes::{BRITISH, TRADITIONAL};
use super::speech::spoken;
use crate::audio::encode::wav;
use crate::database::repositories::setting::SettingsRepository;
use reqwest::multipart::{Form, Part};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::Serialize;
use serde_json::Value;
use sqlx::SqlitePool;
use std::time::Duration;
use tinyasr::Word;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Model {
    /// The provider, as in the settings of the transcription, and its name of the model
    pub id: &'static str,
    pub company: &'static str,
    pub name: &'static str,
    #[serde(skip)]
    address: &'static str,
}

pub const MODELS: [Model; 6] = [
    Model { id: "deepgram/nova-3", company: "Deepgram", name: "Nova-3", address: "https://api.deepgram.com/v1/listen" },
    Model { id: "deepgram/nova-3-medical", company: "Deepgram", name: "Nova-3 Medical", address: "https://api.deepgram.com/v1/listen" },
    Model { id: "elevenLabs/scribe_v3", company: "ElevenLabs", name: "Scribe v3", address: "https://api.elevenlabs.io/v1/speech-to-text" },
    Model { id: "openai/gpt-transcribe", company: "OpenAI", name: "GPT Transcribe", address: "https://api.openai.com/v1/audio/transcriptions" },
    Model { id: "groq/whisper-large-v3-turbo", company: "Groq", name: "Whisper v3 Turbo", address: "https://api.groq.com/openai/v1/audio/transcriptions" },
    Model { id: "groq/whisper-large-v3", company: "Groq", name: "Whisper v3", address: "https://api.groq.com/openai/v1/audio/transcriptions" },
];

/// Some companies take at most 25 MB, which are 13 minutes
pub const LONGEST_PIECE: usize = 10 * 60 * SAMPLE_RATE as usize;
/// More would make other words worse
const MOST_WORDS: usize = 50;
/// The medical model knows English, or all of these at once
const OF_MEDICAL: [&str; 9] = ["de", "es", "fr", "hi", "it", "ja", "nl", "pt", "ru"];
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

    /// Whether it costs more to tell it words that may occur
    pub fn charges_for_words(&self) -> bool {
        self.provider() == "elevenLabs"
    }

    /// Whether it tells when the words were said
    pub fn tells_times(&self) -> bool {
        self.provider() != "openai"
    }

    /// Where it takes the sound while the user still speaks. The others want a whole file.
    pub fn live_address(&self) -> Option<&'static str> {
        match self.provider() {
            "deepgram" => Some("wss://api.deepgram.com/v1/listen"),
            "elevenLabs" => Some("wss://api.elevenlabs.io/v1/speech-to-text/realtime"),
            _ => None,
        }
    }
}

/// What is asked for besides the sound
#[derive(Clone, Copy, Default)]
struct Wanted<'a> {
    language: Option<&'a str>,
    words: &'a [String],
    /// With the times of the words, and nobody waits for it in the window of the dictation
    is_meeting: bool,
}

/// Which companies have a key. The keys themselves stay here.
pub async fn providers_with_key(pool: &SqlitePool) -> Vec<&'static str> {
    let mut found = Vec::new();
    for model in MODELS {
        if !found.contains(&model.provider()) && matches!(stored_key(pool, model).await, Ok(Some(_))) {
            found.push(model.provider());
        }
    }
    found
}

/// Also if the keychain does not answer, or not at once: a dictation does not wait for it to begin. `transcribe` tells
/// why there is no text then.
pub async fn has_key(pool: &SqlitePool, model: Model) -> bool {
    !matches!(tokio::time::timeout(Duration::from_millis(500), stored_key(pool, model)).await, Ok(Ok(None)))
}

async fn stored_key(pool: &SqlitePool, model: Model) -> Result<Option<String>, String> {
    let key = SettingsRepository::get_transcript_api_key(pool, model.provider()).await.map_err(|e| e.to_string())?;
    Ok(key.filter(|key| !key.trim().is_empty()))
}

pub async fn key(pool: &SqlitePool, model: Model) -> Result<String, String> {
    stored_key(pool, model).await?.ok_or_else(|| format!("There is no key for {}.", model.company))
}

/// `samples` at `SAMPLE_RATE`. `words` are spellings that may occur.
pub async fn transcribe(pool: &SqlitePool, model: Model, samples: &[f32], language: Option<&str>, words: &[String]) -> Result<String, String> {
    let key = key(pool, model).await?;
    let answer = send(model, model.address, key.trim(), wav(samples), Wanted { language, words, is_meeting: false }).await?;
    text_of(&answer).map(str::to_string).ok_or_else(|| format!("{} sent no text.", model.company))
}

/// A part of a meeting. Its words have the seconds from the start of `samples`; without times it is one long word.
pub async fn transcribe_meeting(pool: &SqlitePool, model: Model, samples: &[f32], language: Option<&str>) -> Result<Vec<Word>, String> {
    let key = key(pool, model).await?;
    let answer = send(model, model.address, key.trim(), wav(samples), Wanted { language, is_meeting: true, ..Default::default() }).await?;
    words_of(model, &answer, samples.len() as f32 / SAMPLE_RATE as f32)
}

fn words_of(model: Model, answer: &Value, seconds: f32) -> Result<Vec<Word>, String> {
    let text = text_of(answer).ok_or_else(|| format!("{} sent no text.", model.company))?.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    if !model.tells_times() {
        return Ok(vec![Word { text: text.to_string(), start: 0.0, end: seconds, join: false }]);
    }
    let words = with_times(text, &times_of(answer));
    if words.is_empty() { Err(format!("{} did not say when the words were said.", model.company)) } else { Ok(words) }
}

fn text_of(answer: &Value) -> Option<&str> {
    answer.pointer("/results/channels/0/alternatives/0/transcript").or_else(|| answer.get("text"))?.as_str()
}

/// The words that a company tells, and the seconds where each begins and ends
fn times_of(answer: &Value) -> Vec<(&str, f32, f32)> {
    let words = answer.pointer("/results/channels/0/alternatives/0/words").or_else(|| answer.get("words")).and_then(Value::as_array);
    fn told(word: &Value) -> Option<(&str, f32, f32)> {
        let text = ["punctuated_word", "text", "word"].iter().find_map(|name| word.get(*name)?.as_str())?;
        Some((text.trim(), word.get("start")?.as_f64()? as f32, word.get("end")?.as_f64()? as f32))
    }
    words.into_iter().flatten().filter_map(told).filter(|(text, ..)| !text.is_empty()).collect()
}

/// The text with its own punctuation, in words with times. Some companies tell the times of the bare words only.
fn with_times(text: &str, told: &[(&str, f32, f32)]) -> Vec<Word> {
    /// A word that is written in another way in the text belongs to the one before. The next ones are not far.
    const NEAR: usize = 60;
    let mut begins: Vec<(usize, f32, f32)> = Vec::new();
    let mut from = 0;
    for &(word, start, end) in told {
        let Some(at) = text[from..].find(word).filter(|at| *at <= NEAR) else { continue };
        // With a quotation mark before it
        let begin = text[from..from + at].char_indices().rfind(|(_, c)| c.is_whitespace()).map_or(at, |(space, c)| space + c.len_utf8());
        begins.push((if begins.is_empty() { 0 } else { from + begin }, start, end));
        from += at + word.len();
    }
    let ends = begins.iter().skip(1).map(|(begin, ..)| *begin).chain([text.len()]);
    let word = |(&(begin, start, end), next): (&(usize, f32, f32), usize)| Word {
        text: text[begin..next].trim().to_string(),
        start,
        end,
        join: begin > 0 && !text[..begin].ends_with(char::is_whitespace),
    };
    begins.iter().zip(ends).map(word).collect()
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
async fn send(model: Model, address: &str, key: &str, wav: Vec<u8>, wanted: Wanted<'_>) -> Result<Value, String> {
    let seconds = wav.len() as u64 / (2 * SAMPLE_RATE as u64);
    let client = Client::builder().connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(20 + seconds / 4)).build().map_err(|e| e.to_string())?;
    let mut pauses = PAUSES.into_iter();
    loop {
        let asked = request(&client, model, address, key, wav.clone(), wanted).send();
        let answer = if wanted.is_meeting { asked.await } else { telling_if_slow(model.company, SLOW_AFTER, asked).await };
        let (reason, can_pass) = match answer {
            Ok(answer) if answer.status().is_success() => {
                return answer.json().await.map_err(|e| {
                    log::warn!("{}: {}", model.company, e.without_url());
                    format!("{} sent no answer that can be read.", model.company)
                });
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

/// They refuse a request with other letters in a word.
fn allowed(words: &[String]) -> Vec<String> {
    let words = words.iter().map(|word| word.trim()).filter(|word| {
        !word.is_empty() && word.chars().count() <= 50 && !word.contains(['<', '>', '{', '}', '[', ']', '\\', '\r', '\n'])
    });
    words.take(MOST_WORDS).map(str::to_string).collect()
}

/// As ElevenLabs wants it
fn is_short(word: &String) -> bool {
    word.split_whitespace().count() <= 5
}

/// The medical model detects no language, but knows several at once.
fn of_deepgram(model: Model, language: Option<String>) -> Option<String> {
    let is_multilingual = language.as_deref().is_none_or(|language| OF_MEDICAL.contains(&language));
    if model.model() == "nova-3-medical" && is_multilingual { Some("multi".to_string()) } else { language }
}

/// The address for the sound of a running dictation, with everything that is asked for, and the header with the key.
/// Nothing of it may be in a log: the address has the words in it.
pub fn live_request(model: Model, address: &str, key: &str, language: Option<&str>, words: &[String]) -> Result<(Url, (&'static str, String)), String> {
    let (rate, language) = (SAMPLE_RATE.to_string(), language.map(|language| spoken(language).to_string()));
    let words = allowed(words);
    let (query, header) = match model.provider() {
        // https://developers.deepgram.com/reference/speech-to-text/listen-streaming
        "deepgram" => {
            // It detects no language in a stream. Instead the model can know all of those at once:
            // https://developers.deepgram.com/docs/language-detection
            let language = of_deepgram(model, language).unwrap_or_else(|| "multi".into());
            // Milliseconds of a pause after which it does not wait for more. People stop to think in a dictation, but it
            // wants this for several languages: https://developers.deepgram.com/docs/multilingual-code-switching
            let pause = if language == "multi" { "100" } else { "300" };
            let mut query = vec![("model", model.model().to_string()), ("language", language), ("smart_format", "true".into())];
            query.extend([("encoding", "linear16"), ("sample_rate", &rate), ("channels", "1"), ("interim_results", "true"), ("endpointing", pause)].map(|(name, value)| (name, value.to_string())));
            // As in `request`
            query.push(("mip_opt_out", "true".into()));
            query.extend(words.into_iter().map(|word| ("keyterm", word)));
            (query, ("Authorization", format!("Token {key}")))
        }
        // https://elevenlabs.io/docs/api-reference/speech-to-text/v-1-speech-to-text-realtime
        _ => {
            // The model for streams that belongs to Scribe v3. It answers also in a pause, so that a lost connection is noticed.
            let mut query: Vec<(&str, String)> = [("model_id", "scribe_v3_live"), ("audio_format", "pcm_16000"), ("commit_strategy", "manual"), ("keepalive_interval_ms", "5000")]
                .map(|(name, value)| (name, value.to_string())).into();
            query.extend(language.map(|language| ("language_code", language)));
            // At most 1000 letters in all: https://elevenlabs.io/docs/overview/capabilities/speech-to-text
            let mut letters = 0;
            let words = words.into_iter().filter(is_short).take_while(|word| {
                letters += word.chars().count();
                letters <= 1000
            });
            query.extend(words.map(|word| ("keyterms", word)));
            (query, ("xi-api-key", key.to_string()))
        }
    };
    let address = Url::parse_with_params(address, &query).map_err(|_| format!("{} was not reached.", model.company))?;
    Ok((address, header))
}

fn request(client: &Client, model: Model, address: &str, key: &str, wav: Vec<u8>, wanted: Wanted) -> RequestBuilder {
    let Wanted { language, words, is_meeting } = wanted;
    let words = allowed(words);
    let prompt = whisper_prompt(&words, language);
    let language = language.map(|language| spoken(language).to_string());
    let file = || Part::bytes(wav.clone()).file_name("dictation.wav").mime_str("audio/wav").expect("a known type");
    match model.provider() {
        // https://developers.deepgram.com/docs/pre-recorded-audio
        "deepgram" => {
            let language = of_deepgram(model, language);
            let mut query = vec![("model", model.model().to_string()), ("smart_format", "true".into())];
            query.push(language.map_or(("detect_language", "true".into()), |language| ("language", language)));
            // Otherwise the company keeps the sound and trains its models with it. In a meeting it has the voices of others.
            // https://developers.deepgram.com/trust-security/your-data
            query.push(("mip_opt_out", "true".into()));
            query.extend(words.into_iter().map(|word| ("keyterm", word)));
            client.post(address).header("Authorization", format!("Token {key}")).header("Content-Type", "audio/wav").query(&query).body(wav)
        }
        // https://elevenlabs.io/docs/api-reference/speech-to-text/convert. If there are words, all of it costs 20% more.
        "elevenLabs" => {
            let form = Form::new().text("model_id", model.model()).text("tag_audio_events", "false").part("file", file());
            let form = language.into_iter().fold(form, |form, language| form.text("language_code", language));
            let words = words.into_iter().filter(is_short);
            let form = words.fold(form, |form, word| form.text("keyterms", word));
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
            let form = if is_meeting { form.text("response_format", "verbose_json").text("timestamp_granularities[]", "word") } else { form };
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
    use crate::api_keys::{tests::{start_with, Memory}, Error};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn a_keychain_that_does_not_answer_is_not_a_missing_key() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let store = Memory::default();
        let app = start_with(&store);
        assert!(!has_key(&pool, MODELS[0]).await);
        assert_eq!(transcribe(&pool, MODELS[0], &[], None, &[]).await.unwrap_err(), "There is no key for Deepgram.");

        drop(app);
        store.fail(0, Error::Refused);
        let app = start_with(&store);
        assert!(has_key(&pool, MODELS[0]).await);
        assert!(providers_with_key(&pool).await.is_empty());
        assert_eq!(transcribe(&pool, MODELS[0], &[], None, &[]).await.unwrap_err(), Error::Refused.to_string());

        // A dictation begins while macOS still asks
        drop(app);
        let (_answer, question) = std::sync::mpsc::channel();
        store.item().question = Some(question);
        let _app = start_with(&store);
        let begun = std::time::Instant::now();
        assert!(has_key(&pool, MODELS[0]).await && begun.elapsed() < Duration::from_secs(3));
    }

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
        let answer = send(Model::find(id).unwrap(), &address, "secret", vec![1, 2, 3], Wanted { language, words: &words, is_meeting: false }).await;
        (answer.map(|answer| text_of(&answer).unwrap_or("no text").to_string()), asked.await.unwrap())
    }

    /// The words of a meeting with their times, and what was asked
    async fn ask_meeting(id: &str, answer: &'static str) -> (Result<Vec<(String, f32, f32)>, String>, String) {
        let (address, asked) = server(vec![(200, answer)]).await;
        let model = Model::find(id).unwrap();
        let answer = send(model, &address, "secret", vec![1, 2, 3], Wanted { is_meeting: true, ..Default::default() }).await.unwrap();
        let words = words_of(model, &answer, 9.0).map(|words| words.into_iter().map(|word| (word.text, word.start, word.end)).collect());
        (words, asked.await.unwrap().remove(0))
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
        assert_eq!(first, "POST /listen?model=nova-3&smart_format=true&detect_language=true&mip_opt_out=true&keyterm=Priya&keyterm=S%C3%A3o+Paulo HTTP/1.1");
        assert!(asked[0].contains("authorization: Token secret"));

        let text = r#"{"text":"Hello."}"#;
        let (answer, asked) = ask("elevenLabs/scribe_v3", vec![(200, text)], Some("ru")).await;
        assert_eq!(answer.unwrap(), "Hello.");
        assert!(asked[0].contains("xi-api-key: secret") && asked[0].contains("name=\"language_code\"\r\n\r\nru\r\n"));
        assert!(asked[0].contains("name=\"keyterms\"\r\n\r\nPriya\r\n") && asked[0].contains("name=\"keyterms\"\r\n\r\nSão Paulo\r\n"));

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

    #[test]
    fn a_stream_is_asked_for_in_the_way_of_its_company() {
        let words = ["Priya".to_string(), "bad\nword".to_string(), "São Paulo".to_string()];
        let asked = |id, language, words: &[String]| {
            let model = Model::find(id).unwrap();
            let (address, header) = live_request(model, model.live_address().unwrap(), "secret", language, words).unwrap();
            assert!(!address.as_str().contains("secret"));
            (address.to_string(), header)
        };
        let (address, header) = asked("deepgram/nova-3", Some("en-GB"), &words);
        assert_eq!(address, "wss://api.deepgram.com/v1/listen?model=nova-3&language=en&smart_format=true&encoding=linear16&sample_rate=16000&channels=1&interim_results=true&endpointing=300&mip_opt_out=true&keyterm=Priya&keyterm=S%C3%A3o+Paulo");
        assert_eq!(header, ("Authorization", "Token secret".to_string()));
        // Without a language it knows several at once
        for (id, language, expected) in [("deepgram/nova-3", None, "multi"), ("deepgram/nova-3-medical", Some("ru"), "multi"), ("deepgram/nova-3-medical", Some("en"), "en"), ("deepgram/nova-3", Some("ru"), "ru")] {
            let (address, _) = asked(id, language, &[]);
            assert!(address.contains(&format!("&language={expected}&")) && address.ends_with("&mip_opt_out=true"), "{address}");
            assert!(address.contains(if expected == "multi" { "&endpointing=100&" } else { "&endpointing=300&" }));
        }

        let (address, header) = asked("elevenLabs/scribe_v3", None, &[]);
        assert_eq!(address, "wss://api.elevenlabs.io/v1/speech-to-text/realtime?model_id=scribe_v3_live&audio_format=pcm_16000&commit_strategy=manual&keepalive_interval_ms=5000");
        assert_eq!(header, ("xi-api-key", "secret".to_string()));
        let (address, _) = asked("elevenLabs/scribe_v3", Some("zh-Hant"), &words);
        assert!(address.ends_with("&language_code=zh&keyterms=Priya&keyterms=S%C3%A3o+Paulo"), "{address}");
        let many: Vec<String> = (10..60).map(|number| format!("{number}{}", "a".repeat(38))).collect();
        assert_eq!(asked("elevenLabs/scribe_v3", None, &many).0.matches("keyterms=").count(), 25);
        // The others only take a file
        assert!(MODELS.iter().filter(|model| model.live_address().is_none()).all(|model| ["OpenAI", "Groq"].contains(&model.company)));
    }

    #[tokio::test]
    async fn the_medical_model_knows_english_or_several_languages_at_once() {
        // It refuses what it does not know, and a model on this computer writes the text
        for (language, asked_for) in [(Some("en"), "en"), (Some("ru"), "multi"), (None, "multi"), (Some("uk"), "uk")] {
            let (_, asked) = ask("deepgram/nova-3-medical", vec![(200, "{}")], language).await;
            let first = asked[0].lines().next().unwrap();
            assert_eq!(first, format!("POST /listen?model=nova-3-medical&smart_format=true&language={asked_for}&mip_opt_out=true&keyterm=Priya&keyterm=S%C3%A3o+Paulo HTTP/1.1"));
        }
    }

    #[tokio::test]
    async fn the_words_of_a_meeting_have_times() {
        let said = |words: &[(&str, f32, f32)]| Ok(words.iter().map(|(text, start, end)| (text.to_string(), *start, *end)).collect::<Vec<_>>());
        let deepgram = r#"{"results":{"channels":[{"alternatives":[{"transcript":"Twenty pages, please.","words":[
            {"word":"twenty","punctuated_word":"Twenty","start":0.5,"end":1.0},{"word":"pages","punctuated_word":"pages,","start":1.0,"end":1.5},
            {"word":"please","punctuated_word":"please.","start":2.0,"end":2.5}]}]}]}}"#;
        let (words, asked) = ask_meeting("deepgram/nova-3", deepgram).await;
        assert_eq!(words, said(&[("Twenty", 0.5, 1.0), ("pages,", 1.0, 1.5), ("please.", 2.0, 2.5)]));
        assert!(asked.starts_with("POST /listen?model=nova-3&smart_format=true&detect_language=true&mip_opt_out=true HTTP/1.1"));

        let elevenlabs = r#"{"text":"Yes, sure.","words":[{"text":"Yes,","type":"word","start":0.5,"end":1.0},
            {"text":" ","type":"spacing","start":1.0,"end":1.5},{"text":"sure.","type":"word","start":1.5,"end":2.0}]}"#;
        assert_eq!(ask_meeting("elevenLabs/scribe_v3", elevenlabs).await.0, said(&[("Yes,", 0.5, 1.0), ("sure.", 1.5, 2.0)]));

        // Bare words, and one that is written in another way in the text
        let groq = r#"{"text":" He said: \"Go 20 miles.\" Then—he left.","words":[{"word":"He","start":0.5,"end":1.0},{"word":"said","start":1.0,"end":1.5},
            {"word":"Go","start":2.0,"end":2.5},{"word":"twenty","start":2.5,"end":3.0},{"word":"miles","start":3.0,"end":3.5},
            {"word":"Then","start":4.0,"end":4.5},{"word":"he","start":4.5,"end":5.0},{"word":"left","start":5.0,"end":5.5}]}"#;
        let (words, asked) = ask_meeting("groq/whisper-large-v3", groq).await;
        assert_eq!(words, said(&[
            ("He", 0.5, 1.0), ("said:", 1.0, 1.5), ("\"Go 20", 2.0, 2.5), ("miles.\"", 3.0, 3.5), ("Then—", 4.0, 4.5), ("he", 4.5, 5.0), ("left.", 5.0, 5.5),
        ]));
        for part in ["name=\"response_format\"\r\n\r\nverbose_json", "name=\"timestamp_granularities[]\"\r\n\r\nword"] {
            assert!(asked.contains(part), "{part}");
        }

        // This one tells no times, so it gets each remark alone
        let (words, asked) = ask_meeting("openai/gpt-transcribe", r#"{"text":"Yes, sure."}"#).await;
        assert_eq!(words, said(&[("Yes, sure.", 0.0, 9.0)]));
        assert!(!asked.contains("response_format"));
        assert_eq!(ask_meeting("groq/whisper-large-v3", r#"{"text":" "}"#).await.0, said(&[]));
        assert_eq!(ask_meeting("groq/whisper-large-v3", r#"{"text":"Yes."}"#).await.0.unwrap_err(), "Groq did not say when the words were said.");
        assert_eq!(ask_meeting("groq/whisper-large-v3", "{}").await.0.unwrap_err(), "Groq sent no text.");
    }

    #[test]
    fn a_text_without_spaces_stays_so() {
        let words = with_times("你好。再见 now", &[("你", 0.0, 0.5), ("好", 0.5, 1.0), ("再见", 1.5, 2.0), ("now", 2.0, 2.5)]);
        assert_eq!(crate::tinyasr_engine::engine::join_words(words.iter()), "你好。再见 now");
        // Nothing is lost if hardly any word is found again
        let words = with_times("One 2 three", &[("eins", 0.0, 0.5), ("2", 0.5, 1.0)]);
        assert_eq!(words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>(), ["One 2 three"]);
    }

    #[tokio::test]
    async fn only_what_can_pass_is_tried_again() {
        let text = r#"{"text":"Hello."}"#;
        let (answer, asked) = ask("openai/gpt-transcribe", vec![(503, ""), (200, text)], None).await;
        assert_eq!((answer.unwrap().as_str(), asked.len()), ("Hello.", 2));
        let (answer, _) = ask("openai/gpt-transcribe", vec![(401, "")], None).await;
        assert_eq!(answer.unwrap_err(), "OpenAI does not accept the key.");
        // As in the note about a meeting, before another sentence
        let (answer, _) = ask("openai/gpt-transcribe", vec![(200, "<html>")], None).await;
        assert_eq!(answer.unwrap_err(), "OpenAI sent no answer that can be read.");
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
