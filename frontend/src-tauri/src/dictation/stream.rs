//! Sends the sound of a dictation to its company while the user still speaks. So the words of the chosen model are in the
//! window, and the text is there soon after the stop.
//!
//! The whole sound stays here as always, and the file of it is the way out. If the connection fails, does not end in time,
//! or if it is not sure that all that was said was heard, there is no text from here, and the file is sent instead.

use super::ahead::Fresh;
use super::capture::{Listener, SAMPLE_RATE};
use super::gate::Gate;
use super::modes::Mode;
use super::speech::{self, Care, Written};
use super::{cloud, text};
use crate::audio::encode::to_i16;
use crate::recording_window;
use base64::prelude::{Engine, BASE64_STANDARD};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;
use tokio::time::MissedTickBehavior;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use tokio_util::sync::{CancellationToken, DropGuard};

const RATE: usize = SAMPLE_RATE as usize;
const LOOK: Duration = Duration::from_millis(if cfg!(test) { 2 } else { 200 });
/// Both companies want about 0.1 seconds in a message
const PART: usize = RATE / 10;
/// What was said before the connection was open must not come faster than so many times as it was spoken:
/// https://developers.deepgram.com/docs/recovering-from-connection-errors-and-timeouts-when-live-streaming-audio
const PACE: f64 = if cfg!(test) { 2000.0 } else { 1.25 };
/// Every network sends as much as this at once now and then
const BURST: f64 = RATE as f64;
/// If more than this is left at the stop, the file is as fast
const MOST_LEFT: usize = 3 * RATE;
const CONNECT_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 10 } else { 5 });
const SEND_LIMIT: Duration = Duration::from_secs(3);
/// From the last sound to the last word. It usually takes less than one second.
const END_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 10 } else { 3 });
/// Deepgram closes a silent connection after 12 seconds, and ElevenLabs after 15
const KEEP_ALIVE: Duration = Duration::from_millis(if cfg!(test) { 30 } else { 4000 });
/// Without an answer to so much sound the connection is dead, although nobody has said so
const UNANSWERED: usize = 15 * RATE;
/// For the last word
const SILENCE_AT_END: usize = RATE * 3 / 10;

/// What the text depends on besides the sound
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    model: cloud::Model,
    language: Option<String>,
    words: Vec<String>,
    care: Care,
}

impl Asked {
    /// `None` if only a file can be sent in this mode: speakers are found in the whole sound, and that of the Mac is added
    /// at the end.
    fn new(mode: &Mode, words: &[String], care: Care) -> Option<Self> {
        let model = speech::company(mode).filter(|model| model.live_address().is_some() && !mode.speakers && !mode.system_sound)?;
        Some(Self { model, language: speech::language_of(mode), words: speech::words_for(model, mode, words).to_vec(), care })
    }
}

/// The switch is the live text: who does not want it, sends the sound only after the stop.
fn is_wanted(app: &AppHandle, mode: &Mode) -> bool {
    mode.live_text.unwrap_or_else(|| recording_window::has_live_text(app))
}

/// A dictation that is written by its company while it runs. Dropping this closes the connection at once, and nothing more
/// is sent.
pub struct Stream {
    asked: Asked,
    /// All of them, also if the mode does not send them
    words: Vec<String>,
    orders: UnboundedSender<Order>,
    ended: CancellationToken,
    _wanted: DropGuard,
}

/// What a microphone has heard since the last call, or `None` if it does not listen any more
type Source = Box<dyn FnMut() -> Option<Vec<f32>> + Send>;

enum Order {
    /// Another microphone listens now. `earlier` is all that was before it, at `SAMPLE_RATE`.
    GoOn { earlier: Vec<f32>, source: Source, rate: u32 },
    /// `whole`: the dictation at `SAMPLE_RATE`. No answer if the file has to be sent.
    Finish { whole: Vec<f32>, answer: oneshot::Sender<Heard> },
}

/// The text of the whole dictation, and where something was said, in seconds
type Heard = (String, Vec<(f64, f64)>);

impl Stream {
    /// `None` if the mode does not want it. Nothing is sent before a voice is heard.
    pub fn start(app: &AppHandle, mut listener: Listener, mode: &Mode, words: Vec<String>, care: Care) -> Option<Self> {
        let asked = Asked::new(mode, &words, care).filter(|_| is_wanted(app, mode))?;
        let pool = app.try_state::<crate::state::AppState>()?.db_manager.pool().clone();
        let open = {
            let asked = asked.clone();
            async move {
                let key = cloud::key(&pool, asked.model).await?;
                Line::open(&asked, asked.model.live_address().unwrap_or_default(), key.trim()).await
            }
        };
        let rate = listener.rate();
        let ears = Ears::new(Box::new(move || listener.fresh()), rate, care);
        Some(Self::follow(ears, asked, words, open, recording_window::show_dictation_text))
    }

    fn follow(
        ears: Ears,
        asked: Asked,
        words: Vec<String>,
        open: impl Future<Output = Result<Line, String>> + Send + 'static,
        show: impl Fn(String) + Send + 'static,
    ) -> Self {
        let (orders, receiver) = unbounded_channel();
        let (wanted, ended) = (CancellationToken::new(), CancellationToken::new());
        let stream = Self { asked: asked.clone(), words, orders, ended: ended.clone(), _wanted: wanted.clone().drop_guard() };
        tauri::async_runtime::spawn(async move {
            let _ended = ended.drop_guard();
            let company = asked.model.company;
            let show = move |text: String| show(speech::join(vec![(text, Vec::new())], asked.language.as_deref()).0);
            if let Some(Err(reason)) = wanted.run_until_cancelled(follow(ears, receiver, open, show)).await {
                log::warn!("{} gets the sound of a dictation only after the stop: {}", company, reason);
            }
        });
        stream
    }

    /// Cancelled when no more words come from here, for whatever reason
    pub fn ended(&self) -> CancellationToken {
        self.ended.clone()
    }

    /// Whether the text stays the same if the dictation goes on in this mode
    pub fn fits(&self, app: &AppHandle, mode: &Mode) -> bool {
        is_wanted(app, mode) && Asked::new(mode, &self.words, self.asked.care).as_ref() == Some(&self.asked)
    }

    /// `earlier`: the whole dictation before this microphone, at `SAMPLE_RATE`
    pub fn go_on(&self, earlier: Vec<f32>, mut listener: Listener) {
        let rate = listener.rate();
        // If nobody takes it, the file is sent
        let _ = self.orders.send(Order::GoOn { earlier, source: Box::new(move || listener.fresh()), rate });
    }

    /// The text of the dictation, or `None` if the file has to be sent.
    pub async fn finish(self, whole: &[f32], mode: &Mode, words: &[String], care: Care) -> Option<Written> {
        if Asked::new(mode, words, care).as_ref() != Some(&self.asked) {
            log::info!("A dictation is sent as a file: the language, the vocabulary or the settings have changed");
            return None;
        }
        let (answer, heard) = oneshot::channel();
        self.orders.send(Order::Finish { whole: whole.to_vec(), answer }).ok()?;
        let (text, said) = heard.await.ok()?;
        let (text, segments) = speech::join(vec![(text, said)], self.asked.language.as_deref());
        Some(Written { text, model: format!("{} {} live", self.asked.model.company, self.asked.model.name), segments, ..Default::default() })
    }
}

/// Follows the microphone, and gives what has to be sent
struct Ears {
    source: Source,
    fresh: Fresh,
    gate: Gate,
    /// The dictation has ended, or another microphone takes over
    is_closed: bool,
}

impl Ears {
    fn new(source: Source, rate: u32, care: Care) -> Self {
        Self { source, fresh: Fresh::new(rate), gate: Gate::new(care), is_closed: false }
    }

    /// What is missing at the end of the dictation, or before another microphone, comes with `finish` or `go_on`.
    fn listen(&mut self) -> anyhow::Result<Vec<f32>> {
        let fresh = (self.source)();
        self.is_closed = fresh.is_none();
        let Some(fresh) = fresh else { return Ok(Vec::new()) };
        self.fresh.add(&fresh);
        let sound = self.fresh.take(10)?;
        if sound.is_empty() { Ok(sound) } else { self.gate.pass(&sound) }
    }

    fn go_on(&mut self, earlier: &[f32], source: Source, rate: u32) -> anyhow::Result<Vec<f32>> {
        (self.source, self.fresh) = (source, Fresh::new(rate));
        self.gate.pass(earlier.get(self.gate.position()..).unwrap_or_default())
    }

    /// The VAD has work to do, and the task must not wait for it.
    async fn apart<T: Send + 'static>(mut self, work: impl FnOnce(&mut Self) -> anyhow::Result<T> + Send + 'static) -> Result<(Self, T), String> {
        let done = tokio::task::spawn_blocking(move || work(&mut self).map(|done| (self, done)));
        done.await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
    }
}

/// Until the end of the dictation. An error if the file has to be sent.
async fn follow(
    mut ears: Ears,
    mut orders: UnboundedReceiver<Order>,
    open: impl Future<Output = Result<Line, String>>,
    show: impl Fn(String),
) -> Result<(), String> {
    let mut look = tokio::time::interval(LOOK);
    look.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let open = async { tokio::time::timeout(CONNECT_LIMIT, open).await.unwrap_or_else(|_| Err("it did not answer in time".into())) };
    tokio::pin!(open);
    let mut line: Option<Line> = None;
    // Empty before the first voice
    let mut waiting = Vec::new();
    loop {
        tokio::select! {
            order = orders.recv() => match order {
                Some(Order::GoOn { earlier, source, rate }) => {
                    let (back, sound) = ears.apart(move |ears| ears.go_on(&earlier, source, rate)).await?;
                    ears = back;
                    waiting.extend(sound);
                }
                Some(Order::Finish { whole, answer }) => {
                    let _ = answer.send(finish(line.ok_or("it was not open before the end")?, ears, waiting, whole).await?);
                    return Ok(());
                }
                None => return Ok(()),
            },
            opened = &mut open, if line.is_none() && !waiting.is_empty() => line = Some(opened?),
            message = next(&mut line), if line.is_some() => {
                if let Some(line) = &mut line {
                    // It may wait for the text of an earlier dictation, and the window has the words of the next one then
                    if line.read(message)? && !ears.is_closed {
                        show(line.text.until_now());
                    }
                }
            }
            _ = look.tick() => {
                let (back, sound) = ears.apart(Ears::listen).await?;
                ears = back;
                waiting.extend(sound);
                if let Some(line) = &mut line {
                    line.send(&mut waiting, false).await?;
                    line.keep_alive(ears.gate.is_leaving_out()).await?;
                }
            }
        }
    }
}

async fn next(line: &mut Option<Line>) -> Option<Result<Message, tungstenite::Error>> {
    match line {
        Some(line) => line.socket.next().await,
        None => std::future::pending().await,
    }
}

async fn finish(mut line: Line, ears: Ears, mut waiting: Vec<f32>, whole: Vec<f32>) -> Result<Heard, String> {
    let (ears, (rest, said)) = ears.apart(move |ears| ears.gate.finish(&whole)).await?;
    let said = said.ok_or("a part of the voice was not sent")?;
    waiting.extend(rest);
    if waiting.len() > MOST_LEFT {
        return Err("too much was not sent at the end".into());
    }
    line.finish(waiting).await?;
    let sent: Vec<(f64, f64)> = said.iter().map(|(from, to)| (ears.gate.in_passed(*from), ears.gate.in_passed(*to))).collect();
    if line.text.misses(&sent) {
        return Err("its text does not fit the voice".into());
    }
    Ok((line.text.whole(), said))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Company {
    Deepgram,
    ElevenLabs,
}

/// An open connection
struct Line {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    company: Company,
    text: Text,
    segment: Segment,
    /// In samples, without what only keeps the connection alive
    sent: usize,
    /// How much of it was sent when the last answer came
    answered: usize,
    /// See `UNANSWERED`
    patience: usize,
    /// See `PACE`
    pace: f64,
    /// So many samples may be sent now
    credit: f64,
    counted: Instant,
    last_sent: Instant,
}

impl Line {
    async fn open(asked: &Asked, address: &str, key: &str) -> Result<Self, String> {
        let (address, (name, key)) = cloud::live_request(asked.model, address, key, cloud::single_language(asked.language.as_deref()), &asked.words)?;
        let mut request = address.as_str().into_client_request().map_err(|e| reason(&e))?;
        let mut key = HeaderValue::from_str(&key).map_err(|_| "the key has a sign that no key has")?;
        // So that it is in no log
        key.set_sensitive(true);
        request.headers_mut().insert(name, key);
        let (socket, _) = tokio_tungstenite::connect_async_with_config(request, None, true).await.map_err(|e| reason(&e))?;
        let company = if asked.model.company == "Deepgram" { Company::Deepgram } else { Company::ElevenLabs };
        let now = Instant::now();
        let mut line = Self {
            socket, company, text: Text::default(), segment: Segment::default(), sent: 0, answered: 0, patience: UNANSWERED, pace: PACE, credit: BURST, counted: now, last_sent: now,
        };
        // ElevenLabs refuses a key only after the connection is open
        while company == Company::ElevenLabs && !line.text.is_begun {
            let message = line.socket.next().await;
            line.read(message)?;
        }
        Ok(line)
    }

    /// Returns whether it was an answer.
    fn read(&mut self, message: Option<Result<Message, tungstenite::Error>>) -> Result<bool, String> {
        match message {
            Some(Ok(Message::Text(message))) => {
                let message = serde_json::from_str(&message).map_err(|_| "its answer cannot be read")?;
                self.answered = self.sent;
                self.text.read(self.company, &message, self.sent as f64 / RATE as f64)?;
                Ok(true)
            }
            Some(Ok(Message::Close(frame))) => Err(format!("it has closed the connection ({})", frame.map_or(1005, |frame| frame.code.into()))),
            Some(Ok(_)) => Ok(false),
            Some(Err(e)) => Err(reason(&e)),
            None => Err("the connection has ended".into()),
        }
    }

    /// Sends as much of it as may be sent now. Less than a full part waits for more, except at the end.
    async fn send(&mut self, waiting: &mut Vec<f32>, is_end: bool) -> Result<(), String> {
        self.credit = (self.credit + self.counted.elapsed().as_secs_f64() * self.pace * RATE as f64).min(BURST);
        self.counted = Instant::now();
        let mut done = 0;
        while done < waiting.len() && (is_end || waiting.len() - done >= PART) && self.credit >= PART as f64 {
            let part = &waiting[done..waiting.len().min(done + PART)];
            (done, self.sent, self.credit) = (done + part.len(), self.sent + part.len(), self.credit - part.len() as f64);
            // The end itself completes a text, and two in a row make the model worse
            let ends = !is_end && self.company == Company::ElevenLabs && self.segment.ends_with(part);
            self.put_sound(part, ends).await?;
        }
        waiting.drain(..done);
        if self.sent - self.answered > self.patience { Err("it does not answer any more".into()) } else { Ok(()) }
    }

    /// `is_pause`: a part of the sound is left out here. Everywhere else silence could come into the middle of a word, for
    /// example while the last moment of a dictation waits for the text of the one before.
    async fn keep_alive(&mut self, is_pause: bool) -> Result<(), String> {
        if self.last_sent.elapsed() <= KEEP_ALIVE {
            return Ok(());
        }
        match self.company {
            // https://developers.deepgram.com/docs/audio-keep-alive
            Company::Deepgram => self.put(Message::text(r#"{"type":"KeepAlive"}"#)).await,
            // It has no message for this and wants silence
            Company::ElevenLabs if is_pause => {
                let ends = self.segment.ends_with(&[0.0; PART]);
                self.put_sound(&[0.0; PART], ends).await
            }
            Company::ElevenLabs => Ok(()),
        }
    }

    /// `ends`: the text until here is wanted now
    async fn put_sound(&mut self, sound: &[f32], ends: bool) -> Result<(), String> {
        let bytes: Vec<u8> = sound.iter().flat_map(|sample| to_i16(*sample).to_le_bytes()).collect();
        let message = match self.company {
            Company::Deepgram => Message::binary(bytes),
            Company::ElevenLabs => {
                let sound = BASE64_STANDARD.encode(bytes);
                Message::text(json!({ "message_type": "input_audio_chunk", "audio_base_64": sound, "commit": ends, "sample_rate": RATE }).to_string())
            }
        };
        if ends {
            self.text.awaited.push_back(self.sent as f64 / RATE as f64);
        }
        self.put(message).await
    }

    async fn put(&mut self, message: Message) -> Result<(), String> {
        self.last_sent = Instant::now();
        match tokio::time::timeout(SEND_LIMIT, self.socket.send(message)).await {
            Ok(sent) => sent.map_err(|e| reason(&e)),
            Err(_) => Err("the network is too slow".into()),
        }
    }

    /// Sends the rest, and waits for the last words.
    async fn finish(&mut self, mut waiting: Vec<f32>) -> Result<(), String> {
        while !waiting.is_empty() {
            self.send(&mut waiting, true).await?;
            // The answers must not wait for all of it
            tokio::select! {
                message = self.socket.next() => { self.read(message)?; }
                _ = tokio::time::sleep(LOOK / 4) => {}
            }
        }
        match self.company {
            Company::Deepgram => {
                self.put_sound(&[0.0; SILENCE_AT_END], false).await?;
                // https://developers.deepgram.com/docs/close-stream
                self.put(Message::text(r#"{"type":"CloseStream"}"#)).await?;
            }
            Company::ElevenLabs => {
                // It listens only when it has two seconds:
                // https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/transcripts-and-commit-strategies
                let silence = SILENCE_AT_END.max((2 * RATE).saturating_sub(self.sent)).div_ceil(PART);
                for left in (0..silence).rev() {
                    self.put_sound(&[0.0; PART], left == 0).await?;
                }
            }
        }
        self.text.is_asked_to_end = true;
        let end = async {
            while !self.text.is_done {
                let message = self.socket.next().await;
                self.read(message)?;
            }
            Ok(())
        };
        tokio::time::timeout(END_LIMIT, end).await.unwrap_or_else(|_| Err("it did not tell the end in time".into()))
    }
}

/// Without the address, which has the words in it
fn reason(error: &tungstenite::Error) -> String {
    match error {
        tungstenite::Error::Http(answer) => format!("it answered with the error {}", answer.status().as_u16()),
        tungstenite::Error::Url(_) => "it was not reached".into(),
        other => other.to_string(),
    }
}

/// What ElevenLabs writes at once. It wants to be told after 20 to 30 seconds that a text is complete, best in a pause.
/// After 36 it would do so by itself, and then nobody could tell which answer is the last one:
/// https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/transcripts-and-commit-strategies
#[derive(Default)]
struct Segment {
    samples: usize,
    loudest: f32,
    /// The noise of the room: the quietest part. 0 if there was none, because some microphones begin without any sound.
    noise: f32,
    /// So many parts in a row were quiet
    quiet: usize,
}

impl Segment {
    /// Whether a text can end after this part of the sound
    fn ends_with(&mut self, part: &[f32]) -> bool {
        let loudness = (part.iter().map(|sample| sample * sample).sum::<f32>() / part.len().max(1) as f32).sqrt();
        self.samples += part.len();
        self.loudest = self.loudest.max(loudness);
        if loudness > 0.0 && (self.noise == 0.0 || loudness < self.noise) {
            self.noise = loudness;
        }
        // In a loud room no pause is that quiet, but it is as quiet as the others
        let is_quiet = loudness * 10.0 < self.loudest || loudness < self.noise * 1.5 && loudness * 3.0 < self.loudest;
        self.quiet = if is_quiet { self.quiet + 1 } else { 0 };
        // Who speaks on without a pause has at least a moment between two words, and none is cut
        let enough = if self.samples < 25 * RATE { 3 } else { 1 };
        let ends = self.samples >= 20 * RATE && self.quiet >= enough || self.samples >= 30 * RATE;
        if ends {
            *self = Self::default();
        }
        ends
    }
}

/// A text that does not change any more
#[derive(Debug, PartialEq)]
struct Part {
    text: String,
    /// Where it ends, in seconds of the sound that was sent. It begins at the end of the one before.
    until: f64,
}

/// What the company has written until now
#[derive(Default)]
struct Text {
    parts: Vec<Part>,
    /// Can still change
    interim: String,
    /// Of ElevenLabs: where the texts end that were asked for and are not here yet
    awaited: VecDeque<f64>,
    is_begun: bool,
    is_asked_to_end: bool,
    is_done: bool,
}

impl Text {
    /// `sent`: how much sound the company has, in seconds
    fn read(&mut self, company: Company, message: &Value, sent: f64) -> Result<(), String> {
        let kind = |name: &str| message.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
        let number = |name: &str| message.get(name).and_then(Value::as_f64);
        match company {
            Company::Deepgram => match kind("type").as_str() {
                "Results" => {
                    let text = message.pointer("/channel/alternatives/0/transcript").and_then(Value::as_str).unwrap_or_default().trim().to_string();
                    if message.get("is_final").and_then(Value::as_bool) != Some(true) {
                        self.interim = text;
                        return Ok(());
                    }
                    let (Some(start), Some(duration)) = (number("start"), number("duration")) else { return Err("a text has no time".into()) };
                    if start > self.parts.last().map_or(0.0, |last| last.until) + 0.1 {
                        self.parts.push(Part { text: String::new(), until: start });
                    }
                    self.add(text, start + duration);
                }
                // It comes after the last text, and tells how much was heard
                "Metadata" if self.is_asked_to_end => {
                    if number("duration").is_some_and(|heard| heard + 0.5 < sent) {
                        return Err("it did not get the whole sound".into());
                    }
                    return self.end();
                }
                "Error" => return Err("it has reported an error".into()),
                _ => {}
            },
            Company::ElevenLabs => match kind("message_type").as_str() {
                "session_started" => self.is_begun = true,
                "partial_transcript" => self.interim = kind("text").trim().to_string(),
                "committed_transcript" => {
                    let until = self.awaited.pop_front().ok_or("a text has ended by itself")?;
                    let (text, before) = (kind("text").trim().to_string(), self.interim.chars().count());
                    if before >= 20 && text.chars().count() * 2 < before {
                        return Err("words have disappeared".into());
                    }
                    self.add(text, until);
                    if self.is_asked_to_end && self.awaited.is_empty() {
                        return self.end();
                    }
                }
                // Each kind of error has a name of its own, and this field:
                // https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/event-reference
                other if message.get("error").is_some() => return Err(format!("it has reported “{other}”")),
                _ => {}
            },
        }
        Ok(())
    }

    fn add(&mut self, text: String, until: f64) {
        self.parts.push(Part { text, until });
        self.interim.clear();
    }

    fn end(&mut self) -> Result<(), String> {
        self.is_done = true;
        if self.interim.is_empty() { Ok(()) } else { Err("its last words were not final".into()) }
    }

    fn whole(&self) -> String {
        together(self.parts.iter().map(|part| part.text.as_str()))
    }

    /// The last words for the window, also those that can still change
    fn until_now(&self) -> String {
        /// The window shows less
        const RECENT: usize = 20;
        let recent = &self.parts[self.parts.len().saturating_sub(RECENT)..];
        together(recent.iter().map(|part| part.text.as_str()).chain([self.interim.as_str()]))
    }

    /// Whether there is no text where somebody spoke for a while, or a text although nobody did. `said`: seconds of the
    /// sound that was sent.
    fn misses(&self, said: &[(f64, f64)]) -> bool {
        /// A cough or a single word counts as one second or a little more, and three words as more than two
        const MOST: f64 = 2.0;
        let voice = |from: f64, to: f64| said.iter().map(|(begin, end)| (end.min(to) - begin.max(from)).max(0.0)).sum::<f64>();
        // The end of the last text, and of the last part, with or without a text
        let (mut heard, mut last) = (0.0, 0.0);
        let mut longest: f64 = 0.0;
        for part in &self.parts {
            if !part.text.is_empty() {
                longest = longest.max(voice(heard, last));
                heard = part.until;
            }
            last = part.until;
        }
        said.is_empty() || heard == 0.0 || longest.max(voice(heard, f64::INFINITY)) > MOST
    }
}

/// With spaces where the language has them
fn together<'a>(texts: impl Iterator<Item = &'a str>) -> String {
    let mut whole = String::new();
    for next in texts.filter(|text| !text.is_empty()) {
        if !whole.is_empty() && !whole.ends_with(text::is_cjk) && !next.starts_with(text::is_cjk) {
            whole.push(' ');
        }
        whole.push_str(next);
    }
    whole
}

#[cfg(test)]
mod tests {
    use super::super::ahead::tests::{hear_sound, speech};
    use super::*;
    use crate::audio::audio_processing::resample;
    use futures_util::future::join_all;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Mutex;
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;
    use tokio_tungstenite::accept_hdr_async;
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
    use tokio_tungstenite::tungstenite::protocol::{frame::coding::CloseCode, CloseFrame};

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Play {
        Usual,
        /// It takes the call, and says nothing
        NeverOpens,
        /// HTTP 401
        RefusesTheKey,
        ReportsAnError,
        Drops,
        Closes,
        /// It takes the sound, and that is all
        NeverAnswers,
        NeverEnds,
        HearsNothing,
        /// Everything after the first text
        MissesTheMiddle,
        GotHalf,
        EndsATextByItself,
    }

    /// What a company was asked and has heard
    #[derive(Debug, Default)]
    struct Got {
        address: String,
        key: String,
        sound: Vec<f32>,
        others: Vec<String>,
        /// How much of the dictation was there when the connection came
        opened_at: usize,
        commits: usize,
    }

    fn written(sound: &[f32]) -> String {
        hear_sound(sound).iter().map(usize::to_string).collect::<Vec<_>>().join(" ")
    }

    /// Plays a company. It knows each word by its length, and writes its number.
    async fn company(play: Play, given: Arc<AtomicUsize>, received: Arc<AtomicUsize>) -> (String, JoinHandle<Got>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("ws://{}/listen", listener.local_addr().unwrap());
        let got = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut got = Got { opened_at: given.load(Ordering::Relaxed), ..Default::default() };
            if play == Play::NeverOpens {
                let _ = tokio::io::copy(&mut stream, &mut tokio::io::sink()).await;
                return got;
            }
            let accepted = accept_hdr_async(stream, |request: &Request, answer: Response| {
                got.address = request.uri().to_string();
                let key = ["authorization", "xi-api-key"].iter().find_map(|name| request.headers().get(*name)).unwrap();
                got.key = key.to_str().unwrap().to_string();
                if play == Play::RefusesTheKey && got.key.starts_with("Token") {
                    return Err(tungstenite::http::Response::builder().status(401).body(None).unwrap());
                }
                Ok(answer)
            });
            let Ok(mut socket) = accepted.await else { return got };
            let is_deepgram = got.key.starts_with("Token");
            if !is_deepgram {
                let first = if play == Play::RefusesTheKey { json!({ "message_type": "auth_error", "error": "No." }) } else { json!({ "message_type": "session_started", "session_id": "1", "config": {} }) };
                socket.send(Message::text(first.to_string())).await.unwrap();
            }
            let samples = |bytes: &[u8]| bytes.chunks(2).map(|two| i16::from_le_bytes([two[0], two[1]]) as f32 / 32767.0).collect::<Vec<_>>();
            // Where the last text has ended, and where something was told
            let (mut last, mut told, mut texts) = (0, 0, 0);
            let results = |sound: &[f32], from: usize, text: &str, is_final: bool| {
                let seconds = |samples: usize| samples as f64 / RATE as f64;
                json!({ "type": "Results", "start": seconds(from), "duration": seconds(sound.len() - from), "is_final": is_final, "channel": { "alternatives": [{ "transcript": text }] } })
            };
            while let Some(Ok(message)) = socket.next().await {
                let (mut ends, mut commits) = (false, false);
                match message {
                    Message::Binary(bytes) => got.sound.extend(samples(&bytes)),
                    Message::Text(text) if is_deepgram => {
                        ends = text.contains("CloseStream");
                        got.others.push(text.to_string());
                    }
                    Message::Text(text) => {
                        let message: Value = serde_json::from_str(&text).unwrap();
                        assert_eq!((message["message_type"].as_str(), message["sample_rate"].as_u64()), (Some("input_audio_chunk"), Some(16_000)));
                        let sound = samples(&BASE64_STANDARD.decode(message["audio_base_64"].as_str().unwrap()).unwrap());
                        assert!((RATE / 100..=RATE).contains(&sound.len()));
                        got.sound.extend(sound);
                        commits = message["commit"].as_bool().unwrap();
                        assert!(got.sound.len() - last < 36 * RATE, "it would end a text by itself");
                        assert!(!commits || got.sound.len() - last > SILENCE_AT_END, "a text has nothing in it");
                    }
                    _ => {}
                }
                let heard = got.sound.len();
                // Not what only keeps the connection alive
                if got.sound[heard.saturating_sub(PART)..].iter().any(|sample| *sample != 0.0) {
                    received.store(heard, Ordering::Relaxed);
                }
                match play {
                    Play::Drops if heard > 3 * RATE => return got,
                    Play::Closes if heard > 3 * RATE => {
                        let _ = socket.close(Some(CloseFrame { code: CloseCode::Error, reason: "NET-0001".into() })).await;
                        return got;
                    }
                    Play::ReportsAnError if heard > 3 * RATE => {
                        let error = if is_deepgram { json!({ "type": "Error", "description": "No." }) } else { json!({ "message_type": "quota_exceeded", "error": "No." }) };
                        let _ = socket.send(Message::text(error.to_string())).await;
                        continue;
                    }
                    Play::EndsATextByItself if heard > 3 * RATE && texts == 0 => {
                        texts = 1;
                        let _ = socket.send(Message::text(json!({ "message_type": "committed_transcript", "text": written(&got.sound) }).to_string())).await;
                        continue;
                    }
                    _ => {}
                }
                let is_pause = got.sound[heard.saturating_sub(RATE / 5)..].iter().all(|sample| sample.abs() < 0.01);
                if play == Play::NeverAnswers {
                    continue;
                }
                if !ends && !commits && heard - told <= RATE / 2 && !(is_deepgram && is_pause && heard - last > 2 * RATE) {
                    continue;
                }
                let text = match play {
                    Play::HearsNothing => String::new(),
                    // It does not listen before that
                    _ if !is_deepgram && heard < 2 * RATE => String::new(),
                    Play::MissesTheMiddle if texts > 0 && !ends => String::new(),
                    _ => written(&got.sound[last..]),
                };
                let mut answers = Vec::new();
                if is_deepgram {
                    // The last word is often not complete, and corrected later
                    if ends || is_pause && heard - last > 2 * RATE {
                        answers.push(results(&got.sound, last, &text, true));
                        (last, told, texts) = (heard, heard, texts + 1);
                    } else {
                        answers.push(results(&got.sound, last, &format!("{text} perhaps"), false));
                        told = heard;
                    }
                    if ends && play == Play::NeverEnds {
                        answers.clear();
                    } else if ends {
                        let duration = heard as f64 / RATE as f64 / if play == Play::GotHalf { 2.0 } else { 1.0 };
                        answers.push(json!({ "type": "Metadata", "duration": duration, "channels": 1 }));
                    }
                } else if commits {
                    got.commits += 1;
                    answers.push(json!({ "message_type": "committed_transcript", "text": text }));
                    if play == Play::NeverEnds {
                        answers.clear();
                    }
                    (last, told, texts) = (heard, heard, texts + 1);
                } else {
                    answers.push(json!({ "message_type": "partial_transcript", "text": format!("{text} perhaps") }));
                    told = heard;
                }
                for answer in answers {
                    if socket.send(Message::text(answer.to_string())).await.is_err() {
                        return got;
                    }
                }
            }
            got
        });
        (address, got)
    }

    fn mode(id: &str) -> Mode {
        Mode { voice_model: Some(id.into()), language: Some("en".into()), ..Default::default() }
    }

    struct Dictation {
        stream: Stream,
        shown: Arc<Mutex<Vec<String>>>,
        got: JoinHandle<Got>,
        /// See `source`
        heard: Option<oneshot::Receiver<()>>,
        /// How much sound the company had when it last got a voice
        received: Arc<AtomicUsize>,
        words: Vec<String>,
    }

    /// Gives a sound bit by bit, and tells when the company has had enough looks after that to get all of it. That does not
    /// depend on how busy the computer is. Also if nobody asks any more, because the stream has ended.
    fn source(sound: &[f32], rate: usize, given: Arc<AtomicUsize>, is_open: Arc<AtomicBool>) -> (Source, oneshot::Receiver<()>) {
        let (all, heard) = oneshot::channel();
        let (mut parts, mut all) = (sound.chunks(rate / 5).map(<[f32]>::to_vec).collect::<VecDeque<_>>(), Some(all));
        let (is_silent, mut looks) = (sound.iter().all(|sample| *sample == 0.0), 0);
        let source = move || {
            let part = parts.pop_front().unwrap_or_default();
            given.fetch_add(part.len(), Ordering::Relaxed);
            if part.is_empty() && (is_silent || is_open.load(Ordering::Relaxed)) {
                looks += 1;
            }
            if looks > 150 {
                let _ = all.take().map(|all| all.send(()));
            }
            Some(part)
        };
        (Box::new(source), heard)
    }

    async fn dictate_at(pace: f64, id: &str, play: Play, sound: &[f32]) -> Dictation {
        let (mode, words, care) = (mode(id), vec!["Priya".to_string()], Care::default());
        let (given, received, is_open) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (address, got) = company(play, given.clone(), received.clone()).await;
        let asked = Asked::new(&mode, &words, care).unwrap();
        let open = {
            let (asked, is_open) = (asked.clone(), is_open.clone());
            async move {
                let line = Line::open(&asked, &address, "secret").await?;
                is_open.store(true, Ordering::Relaxed);
                // The sound comes much faster than speech here, and the answers do not
                let patience = if play == Play::NeverAnswers { UNANSWERED } else { usize::MAX };
                Ok(Line { pace, patience, ..line })
            }
        };
        let (source, heard) = source(sound, RATE, given, is_open);
        let shown = Arc::new(Mutex::new(Vec::new()));
        let show = { let shown = shown.clone(); move |text| shown.lock().unwrap().push(text) };
        let stream = Stream::follow(Ears::new(source, SAMPLE_RATE, care), asked, words.clone(), open, show);
        Dictation { stream, shown, got, heard: Some(heard), received, words }
    }

    async fn dictate(id: &str, play: Play, sound: &[f32]) -> Dictation {
        dictate_at(PACE, id, play, sound).await
    }

    impl Dictation {
        async fn hear_all(&mut self) {
            let _ = tokio::time::timeout(LONG, self.heard.take().unwrap()).await.expect("nothing more is asked");
            // The company may need longer for its answers
            let (mut last, mut same) = (0, 0);
            while same < 3 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let now = self.received.load(Ordering::Relaxed);
                (last, same) = (now, if now == last { same + 1 } else { 0 });
            }
        }

        /// The text after the stop, and what the company has got. `None` if the file has to be sent.
        async fn stop(mut self, id: &str, whole: &[f32]) -> Option<(Written, Got)> {
            self.hear_all().await;
            let mode = mode(id);
            let written = self.stream.finish(whole, &mode, &self.words, Care::default());
            let written = tokio::time::timeout(LONG, written).await.expect("it ends")?;
            Some((written, tokio::time::timeout(LONG, self.got).await.expect("the connection is closed").unwrap()))
        }
    }

    /// Also on a busy computer
    const LONG: Duration = Duration::from_secs(60);
    const DEEPGRAM: &str = "deepgram/nova-3";
    const ELEVENLABS: &str = "elevenLabs/scribe_v3";

    fn numbers(said: &[usize]) -> String {
        said.iter().map(usize::to_string).collect::<Vec<_>>().join(" ")
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_text_is_there_with_the_end_and_no_word_is_missing() {
        let (sound, said) = speech(&[(6, 0.8), (9, 1.4), (4, 5.0), (12, 0.6), (3, 0.2)]);
        let sound = [vec![0.0; 3 * RATE], sound].concat();
        for id in [DEEPGRAM, ELEVENLABS] {
            let dictation = dictate(id, Play::Usual, &sound).await;
            let shown = dictation.shown.clone();
            let (written, got) = dictation.stop(id, &sound).await.unwrap_or_else(|| panic!("{id}: a file is sent"));
            assert_eq!((written.text.as_str(), hear_sound(&got.sound)), (numbers(&said).as_str(), said.clone()), "{id}");
            assert!(written.note.is_none() && !written.segments.is_empty());
            // In the times of the dictation, and not of what was sent
            assert!(written.segments[0].start > 2.5 && written.segments.last().unwrap().end > 20.0);
            assert!(got.opened_at >= 3 * RATE, "{id}: nobody had spoken yet");
            // Words appear before they are sure, and then change
            let shown = shown.lock().unwrap();
            assert!(shown.iter().any(|text| text.ends_with("perhaps")) && shown.iter().all(|text| !text.contains("perhaps ")), "{shown:?}");
            let sure: Vec<_> = shown.iter().filter(|text| !text.is_empty() && !text.ends_with("perhaps")).collect();
            assert!(!sure.is_empty() || id == ELEVENLABS && sound.len() < 20 * RATE);
            assert!(sure.iter().all(|text| numbers(&said).starts_with(text.as_str())), "{sure:?}");
            if id == DEEPGRAM {
                assert_eq!((written.model.as_str(), got.key.as_str()), ("Deepgram Nova-3 live", "Token secret"));
                assert!(got.address.starts_with("/listen?model=nova-3&language=en&") && got.address.ends_with("&mip_opt_out=true&keyterm=Priya"), "{}", got.address);
                assert_eq!(got.others.last().unwrap(), r#"{"type":"CloseStream"}"#);
                assert!(got.others.iter().any(|message| message == r#"{"type":"KeepAlive"}"#));
                // The start and the long pause
                assert!(got.sound.len() < sound.len() - 4 * RATE, "silence was sent");
            } else {
                assert_eq!((written.model.as_str(), got.key.as_str()), ("ElevenLabs Scribe v3 live", "secret"));
                // The words cost extra, and the mode does not say that they are wanted
                assert!(got.address.contains("model_id=scribe_v3_live") && got.address.ends_with("&language_code=en"), "{}", got.address);
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_long_dictation_ends_its_texts_in_pauses() {
        let (sound, said) = speech(&[(8, 0.7); 14]);
        let (written, got) = dictate(ELEVENLABS, Play::Usual, &sound).await.stop(ELEVENLABS, &sound).await.expect("no file");
        assert_eq!(written.text, numbers(&said));
        assert!((3..=5).contains(&got.commits), "{} in {} seconds", got.commits, sound.len() / RATE);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_end_completes_the_last_text_only_once() {
        // Long enough for the end of a text, but without a pause. That comes only with the stop, as in every dictation.
        let (sound, said) = speech(&[(42, 0.0)]);
        assert!((20 * RATE..25 * RATE).contains(&sound.len()));
        let whole = [&sound[..], &vec![0.0; RATE * 6 / 10]].concat();
        let (written, got) = dictate(ELEVENLABS, Play::Usual, &sound).await.stop(ELEVENLABS, &whole).await.expect("no file");
        assert_eq!((written.text, got.commits), (numbers(&said), 1));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_single_word_is_enough() {
        let (sound, said) = speech(&[(2, 0.2)]);
        assert!(sound.len() < 2 * RATE);
        for id in [DEEPGRAM, ELEVENLABS] {
            let (written, _) = dictate(id, Play::Usual, &sound).await.stop(id, &sound).await.expect("no file");
            assert_eq!(written.text, numbers(&said), "{id}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn whatever_goes_wrong_the_file_is_sent() {
        let (sound, _) = speech(&[(8, 0.8), (9, 1.4), (14, 0.6), (3, 0.2)]);
        let plays = [Play::NeverOpens, Play::RefusesTheKey, Play::ReportsAnError, Play::Drops, Play::Closes, Play::NeverEnds, Play::HearsNothing];
        let cases = plays.into_iter().flat_map(|play| [(DEEPGRAM, play), (ELEVENLABS, play)]);
        let cases = cases.chain([(DEEPGRAM, Play::MissesTheMiddle), (DEEPGRAM, Play::GotHalf), (ELEVENLABS, Play::EndsATextByItself)]);
        join_all(cases.map(|(id, play)| {
            let sound = &sound;
            async move {
                let dictation = dictate(id, play, sound).await;
                let ended = dictation.stream.ended();
                let written = dictation.stop(id, sound).await;
                assert!(written.is_none(), "{id} {play:?}: {written:?}");
                // The words of this Mac take over in the window
                tokio::time::timeout(LONG, ended.cancelled()).await.expect("it has ended");
            }
        }))
        .await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn who_never_answers_gets_nothing_more() {
        let (sound, _) = speech(&[(40, 0.2)]);
        for id in [DEEPGRAM, ELEVENLABS] {
            let mut dictation = dictate(id, Play::NeverAnswers, &sound).await;
            dictation.hear_all().await;
            // Before the stop, so that the words of this Mac are in the window
            tokio::time::timeout(LONG, dictation.stream.ended().cancelled()).await.expect("it has ended");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_is_sent_without_a_voice_or_after_it_was_discarded() {
        let silence = vec![0.0; 10 * RATE];
        let mut dictation = dictate(DEEPGRAM, Play::Usual, &silence).await;
        dictation.hear_all().await;
        assert!(dictation.stream.finish(&silence, &mode(DEEPGRAM), &dictation.words, Care::default()).await.is_none());
        // The company would be done with a connection that was opened and closed
        assert!(tokio::time::timeout(Duration::from_millis(300), &mut dictation.got).await.is_err(), "a connection was opened");
        dictation.got.abort();

        let (sound, _) = speech(&[(20, 0.8); 3]);
        let mut dictation = dictate(DEEPGRAM, Play::Usual, &sound).await;
        let ended = dictation.stream.ended();
        dictation.hear_all().await;
        assert!(!ended.is_cancelled());
        drop(dictation.stream);
        let got = tokio::time::timeout(LONG, dictation.got).await.expect("the connection is closed").unwrap();
        assert!(!got.sound.is_empty() && !got.others.iter().any(|message| message.contains("CloseStream")));
        tokio::time::timeout(LONG, ended.cancelled()).await.expect("it has ended");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_words_of_a_dictation_that_has_ended_are_not_shown() {
        // The next one may have the window, while this one waits for the text of the one before
        let (sound, said) = speech(&[(8, 0.8), (9, 0.4)]);
        for id in [DEEPGRAM, ELEVENLABS] {
            let received = Arc::new(AtomicUsize::new(0));
            let (address, _got) = company(Play::Usual, Default::default(), received.clone()).await;
            let asked = Asked::new(&mode(id), &[], Care::default()).unwrap();
            let (closed, is_closed) = oneshot::channel();
            let open = {
                let asked = asked.clone();
                async move {
                    // So everything that it writes comes after the end
                    let _ = is_closed.await;
                    Line::open(&asked, &address, "secret").await.map(|line| Line { patience: usize::MAX, ..line })
                }
            };
            let (mut all, mut closed) = (Some(sound.clone()), Some(closed));
            let source = move || {
                let sound = all.take();
                if sound.is_none() {
                    let _ = closed.take().map(|closed| closed.send(()));
                }
                sound
            };
            let shown = Arc::new(Mutex::new(Vec::new()));
            let show = { let shown = shown.clone(); move |text| shown.lock().unwrap().push(text) };
            let stream = Stream::follow(Ears::new(Box::new(source), SAMPLE_RATE, Care::default()), asked, Vec::new(), open, show);
            let all_received = async {
                while received.load(Ordering::Relaxed) < sound.len() - 2 * RATE {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                // For the answers
                tokio::time::sleep(Duration::from_millis(200)).await;
            };
            tokio::time::timeout(LONG, all_received).await.expect("it gets the sound");
            let written = tokio::time::timeout(LONG, stream.finish(&sound, &mode(id), &[], Care::default())).await.expect("it ends");
            assert_eq!(written.expect("no file").text, numbers(&said), "{id}");
            assert_eq!(*shown.lock().unwrap(), Vec::<String>::new(), "{id}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn another_microphone_goes_on_in_the_same_text() {
        let ((first, one), (second, two)) = (speech(&[(7, 0.6)]), speech(&[(9, 0.6), (8, 0.4)]));
        let mut dictation = dictate(DEEPGRAM, Play::Usual, &first).await;
        dictation.hear_all().await;
        // A headset with another rate
        let headset = resample(&second, SAMPLE_RATE, 48_000).unwrap();
        let (source, heard) = source(&headset, 48_000, Default::default(), Arc::new(AtomicBool::new(true)));
        dictation.heard = Some(heard);
        dictation.stream.orders.send(Order::GoOn { earlier: first.clone(), source, rate: 48_000 }).ok().unwrap();
        let whole = [first, resample(&headset, 48_000, SAMPLE_RATE).unwrap()].concat();
        let (written, got) = dictation.stop(DEEPGRAM, &whole).await.expect("no file");
        assert_eq!(written.text, numbers(&[one, two].concat()));
        assert!(got.sound.len() < whole.len() + RATE, "something was sent twice");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_change_sends_the_file() {
        let (sound, _) = speech(&[(8, 0.8)]);
        for change in 0..4 {
            let mut dictation = dictate(DEEPGRAM, Play::Usual, &sound).await;
            dictation.hear_all().await;
            let (mut mode, mut words, mut care) = (mode(DEEPGRAM), dictation.words.clone(), Care::default());
            match change {
                0 => mode.language = Some("ru".into()),
                1 => words.push("São Paulo".into()),
                2 => care.shortens_pauses = false,
                _ => mode.voice_model = Some("deepgram/nova-3-medical".into()),
            }
            assert!(dictation.stream.finish(&sound, &mode, &words, care).await.is_none(), "{change}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_was_said_before_the_connection_comes_not_faster_than_allowed() {
        let (sound, _) = speech(&[(30, 0.2)]);
        // So slow that much is left at the stop, however long this takes
        const SLOW: f64 = 0.02;
        let begun = Instant::now();
        let mut dictation = dictate_at(SLOW, DEEPGRAM, Play::Usual, &sound).await;
        dictation.hear_all().await;
        let mode = mode(DEEPGRAM);
        let written = dictation.stream.finish(&sound, &mode, &dictation.words, Care::default());
        assert!(tokio::time::timeout(LONG, written).await.expect("it ends").is_none());
        let got = tokio::time::timeout(LONG, dictation.got).await.expect("the connection is closed").unwrap();
        let most = BURST + begun.elapsed().as_secs_f64() * SLOW * RATE as f64;
        assert!(got.sound.len() > RATE / 2 && got.sound.len() as f64 <= most, "{} of {most}", got.sound.len());
        // The file is faster than the rest would be, so nobody waits for the end
        assert!(!got.others.iter().any(|message| message.contains("CloseStream")));
    }

    #[test]
    fn only_some_modes_can_send_their_sound_early() {
        let is_possible = |mode: &Mode| Asked::new(mode, &[], Care::default()).is_some();
        assert!([DEEPGRAM, "deepgram/nova-3-medical", ELEVENLABS].iter().all(|id| is_possible(&mode(id))));
        assert!(!["openai/gpt-transcribe", "groq/whisper-large-v3", "localWhisper/small"].iter().any(|id| is_possible(&mode(id))));
        assert!(!is_possible(&Mode::default()));
        assert!(!is_possible(&Mode { speakers: true, ..mode(DEEPGRAM) }) && !is_possible(&Mode { system_sound: true, ..mode(DEEPGRAM) }));
        // The paid words belong to what must not change
        let words = ["Priya".to_string()];
        let asked = |paid_words| Asked::new(&Mode { paid_words, ..mode(ELEVENLABS) }, &words, Care::default()).unwrap().words.len();
        assert_eq!((asked(false), asked(true)), (0, 1));
    }

    #[test]
    fn a_text_without_words_for_a_voice_is_not_trusted() {
        let text = |parts: &[(&str, f64)]| Text { parts: parts.iter().map(|(text, until)| Part { text: text.to_string(), until: *until }).collect(), ..Default::default() };
        let said = [(0.0, 9.0), (12.0, 20.0)];
        assert!(!text(&[("One.", 5.0), ("", 7.0), ("Two.", 13.0), ("Three.", 19.0)]).misses(&said));
        // At the start, in the middle, at the end, and everywhere
        for parts in [
            &[("", 5.0), ("Two.", 13.0), ("Three.", 20.0)][..],
            &[("One.", 5.0), ("", 9.0), ("", 14.0), ("Three.", 20.0)],
            &[("One.", 13.0)],
            &[("One.", 13.0), ("", 20.0)],
            &[("", 20.0)],
            &[],
        ] {
            assert!(text(parts).misses(&said), "{parts:?}");
        }
        // A cough, but not three words
        assert!(!text(&[("One.", 9.0), ("", 20.0)]).misses(&[(0.0, 9.0), (15.0, 16.2)]));
        assert!(text(&[("One.", 9.0), ("", 20.0)]).misses(&[(0.0, 9.0), (15.0, 17.2)]));
        // Words for a noise
        assert!(text(&[("Thank you.", 2.0)]).misses(&[]));
    }

    #[test]
    fn a_hole_between_two_texts_is_a_part_without_words() {
        let mut text = Text::default();
        let mut read = |start: f64, is_final: bool, words: &str| {
            let message = json!({ "type": "Results", "start": start, "duration": 3.0, "is_final": is_final, "channel": { "alternatives": [{ "transcript": words }] } });
            text.read(Company::Deepgram, &message, 20.0).unwrap();
            text.until_now()
        };
        assert_eq!(read(0.0, false, "Hello word"), "Hello word");
        assert_eq!(read(0.0, true, " Hello, world."), "Hello, world.");
        assert_eq!(read(8.0, false, "Yes"), "Hello, world. Yes");
        read(8.0, true, "Yes.");
        assert_eq!(text.parts.iter().map(|part| (part.text.as_str(), part.until)).collect::<Vec<_>>(), [("Hello, world.", 3.0), ("", 8.0), ("Yes.", 11.0)]);
        // Something can still change, but the end has come
        (text.interim, text.is_asked_to_end) = ("And".into(), true);
        assert!(text.read(Company::Deepgram, &json!({ "type": "Metadata", "duration": 20.0 }), 20.0).is_err());
    }

    #[test]
    fn a_text_that_shrinks_at_the_end_is_not_trusted() {
        let committed = |interim: &str, text: &str| {
            let mut own = Text { interim: interim.into(), awaited: [4.0].into(), ..Default::default() };
            own.read(Company::ElevenLabs, &json!({ "message_type": "committed_transcript", "text": text }), 4.0)
        };
        assert!(committed("one two three four five six", "One, two, three, four, five.").is_ok());
        assert!(committed("one two three four five six", "One.").is_err() && committed("one two three four five six", "").is_err());
        assert!(committed("uh", "").is_ok());
    }

    #[test]
    fn a_text_of_elevenlabs_ends_between_two_words() {
        // How many parts of the sound a text has, if the parts from `pause` on are quiet
        let length = |pause: std::ops::Range<usize>| {
            let mut segment = Segment::default();
            1 + (0..).position(|part| segment.ends_with(&[if pause.contains(&part) { 0.001 } else { 0.2 }; PART])).unwrap()
        };
        // Not in a pause that comes early, and before 25 seconds only in a real one
        assert_eq!((length(100..130), length(220..221), length(220..240)), (300, 300, 223));
        // Between two words of somebody who speaks on
        assert_eq!((length(270..271), length(0..0)), (271, 300));
    }

    #[test]
    fn a_text_of_elevenlabs_ends_in_a_pause_also_in_a_loud_room() {
        let (clean, _) = speech(&[(8, 0.6); 30]);
        for volume in [0.01, 0.04, 0.06] {
            let mut seed = 1u32;
            let noise = std::iter::repeat_with(|| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((seed >> 16) as f32 / 32_768.0 - 1.0) * volume
            });
            // Some microphones send nothing at first
            let sound: Vec<f32> = std::iter::repeat_n(0.0, RATE / 5).chain(clean.iter().zip(noise).map(|(sample, noise)| sample + noise)).collect();
            let mut segment = Segment::default();
            let ends: Vec<usize> = (1..).zip(sound.chunks(PART)).filter_map(|(part, sound)| segment.ends_with(sound).then(|| part * PART - RATE / 5)).collect();
            assert!(ends.len() >= 5, "{volume}: {ends:?}");
            for end in ends {
                assert!(clean[end - PART..end + PART].iter().all(|sample| sample.abs() < 0.01), "{volume}: in a word at {end}");
            }
        }
    }

    #[test]
    fn texts_are_joined_as_the_language_writes() {
        assert_eq!(together(["Hello.", "", "And you?"].into_iter()), "Hello. And you?");
        assert_eq!(together(["你好。", "再见"].into_iter()), "你好。再见");
    }
}
