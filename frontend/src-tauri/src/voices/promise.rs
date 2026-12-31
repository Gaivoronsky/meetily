//! For the promise that a voice never leaves the computer. The tests beside everything that gives a text away use this: a
//! meeting with all that Tandem can know about voices, and a look whether a text or the log tells any of it.

use super::files;
use super::fingerprint::{Fingerprint, NUMBERS};
use crate::database::repositories::voice::made_up::{add_answers, add_names, add_people, add_voice};
use base64::Engine;
use sqlx::SqlitePool;
use std::path::Path;
use std::sync::{Mutex, Once};

/// Tandem only asks about her. No other test has this name.
pub const ASKED: &str = "Martha";
/// The user has said that he is not in the meeting.
pub const REFUSED: &str = "Rufus";
/// How the IDs of these samples begin
const SAMPLE: &str = "voice-5ec2e7";
/// Made-up ears hear the voice of this number in a sound that is so loud, see `recognition::made_up`. No other test uses it.
pub const SPEAKER: usize = 8;

/// Its numbers are all the same but for the sign, so that they can be found again. Two of these voices are not alike at all.
pub fn voice(which: usize) -> Fingerprint {
    let sign = |i: usize| if (i & which).count_ones() % 2 == 0 { 1.0 } else { -1.0 };
    Fingerprint { numbers: (0..NUMBERS).map(|i| sign(i) / (NUMBERS as f32).sqrt()).collect(), seconds: 20.0 }
}

/// The meeting `known` with four speakers. The user has named Anna, and there is a sample of her voice from it. Tandem has
/// named Boris, asks whether the third one is `ASKED`, and knows that the fourth one is not `REFUSED`. All four have a sample.
pub async fn add_meeting(pool: &SqlitePool, data_dir: &Path, folder: Option<&Path>) {
    listen();
    sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES ('known', 'Weekly', ?1, ?1, ?2)")
        .bind(chrono::Utc::now()).bind(folder.and_then(Path::to_str)).execute(pool).await.unwrap();
    for (i, text) in ["Shall we begin?", "The release is ready.", "Not yet.", "One test is missing."].into_iter().enumerate() {
        let start = i as f64 * 10.0;
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, 'known', ?, '', ?, ?, 10, ?)")
            .bind(format!("known-{i}")).bind(text).bind(start).bind(start + 10.0).bind(format!("spk_{i}")).execute(pool).await.unwrap();
    }
    let people = ["anna", "boris", &ASKED.to_lowercase(), &REFUSED.to_lowercase()];
    add_people(pool, &people).await;
    for (i, person) in people.into_iter().enumerate() {
        let id = format!("{SAMPLE}{i:026}");
        files::save(data_dir, &id, &[0.1; 1600]).unwrap();
        add_voice(pool, &id, person, "known", &voice(i)).await;
    }
    add_names(pool, "known", &[("spk_0", "anna"), ("spk_1", "boris")]).await;
    add_answers(pool, &["known spk_1 named boris", "known spk_2 ask martha", "known spk_3 refused rufus"]).await;
}

/// What the text has of all that, which should be nothing
pub fn told_in(text: &str) -> Vec<String> {
    let words = ["voice-", "voices/", "voices\\", ".wav", "fingerprint", "refused", "\"ask\"", "anna?"].map(str::to_string);
    found_in(text, &[&words[..], &own_secrets()[..]].concat())
}

/// The lines of the log that have something of it, or one of these secrets. The tests of all modules run at the same time and
/// write into one log, so only what no other test has can be looked for.
pub fn told_in_log(more: &[String]) -> Vec<String> {
    let secrets = [&own_secrets()[..], more].concat();
    let log = LOG.lock().unwrap();
    log.iter().filter(|line| !found_in(line, &secrets).is_empty()).cloned().collect()
}

/// The numbers in all forms in which somebody would write them, the samples, and the two people
fn own_secrets() -> Vec<String> {
    let number = voice(0).numbers[0];
    let bytes = number.to_le_bytes();
    // The mean of several pieces can be another one in its last digit, which is in the first byte
    let last = [bytes[1], bytes[2], bytes[3]];
    vec![
        number.to_string()[..7].to_string(),
        last.map(|byte| byte.to_string()).join(","),
        last.map(|byte| format!("{byte:02x}")).concat(),
        base64::engine::general_purpose::STANDARD.encode([bytes; 3].concat()),
        SAMPLE.to_string(),
        ASKED.to_string(),
        REFUSED.to_string(),
    ]
}

/// Without a look at capitals, spaces and lines
fn found_in(text: &str, secrets: &[String]) -> Vec<String> {
    let plain = |text: &str| text.to_lowercase().split_whitespace().collect::<String>();
    let text = plain(text);
    secrets.iter().filter(|secret| text.contains(&plain(secret))).cloned().collect()
}

/// Of all tests, but only lines that can have to do with this: the rest would be too much
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Listener;

impl log::Log for Listener {
    /// What the app writes at most, see `meetily_log_builder` in lib.rs
    fn enabled(&self, about: &log::Metadata) -> bool {
        about.level() <= if about.target().starts_with("app_lib") { log::Level::Debug } else { log::Level::Info }
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            let line = record.args().to_string();
            if line.contains("voice") || !found_in(&line, &own_secrets()).is_empty() {
                LOG.lock().unwrap().push(line);
            }
        }
    }

    fn flush(&self) {}
}

/// From now on `told_in_log` knows what is logged.
pub fn listen() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        log::set_logger(&Listener).unwrap();
        log::set_max_level(log::LevelFilter::Debug);
    });
}

#[test]
fn whatever_is_told_is_found() {
    let Fingerprint { numbers, .. } = voice(5);
    let bytes = voice(5).to_bytes();
    let hex: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    let base64 = base64::engine::general_purpose::STANDARD.encode(voice(0).to_bytes());
    let clip = files::path(Path::new("/data"), &files::new_id()).unwrap();
    let texts = [
        format!("{numbers:?}"), serde_json::to_string_pretty(&numbers).unwrap(), format!("{bytes:?}"), serde_json::to_string(&bytes).unwrap(), hex, base64,
        clip.display().to_string(), "Speaker 3 · Martha?".into(), "Also Anna?".into(), r#"{"person_id": "rufus"}"#.into(), r#"{ "state": "ask" }"#.into(),
    ];
    for text in texts {
        assert!(!told_in(&text).is_empty(), "{text}");
    }
    assert_eq!(told_in("[00:01] Anna: Shall we begin? 0.044, 243"), [""; 0]);

    // Also from another thread
    listen();
    let secret = files::new_id();
    let line = format!("A made-up line about {secret}");
    let logged = line.clone();
    std::thread::spawn(move || log::debug!("{logged}")).join().unwrap();
    assert_eq!(told_in_log(&[secret]), [line]);
}
