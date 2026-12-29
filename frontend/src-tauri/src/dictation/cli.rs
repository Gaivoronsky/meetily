//! What the command line and Claude read and change. See src/cli.rs and src/claude/server.rs

use super::by_claude;
use super::history::{self, Dictation, PENDING};
use super::modes::Modes;
use super::settings::{Links, Settings};
use super::text;
use super::vocabulary::{Entry, Vocabulary};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Local};
use serde::Serialize;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::SqlitePool;
use std::fs::File;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// Claude can add several words at once, and each change reads and writes the whole vocabulary.
static CHANGING: Mutex<()> = Mutex::new(());

/// Holds the others off until it is dropped. The server for Claude is another process than the app, so the folder is locked
/// too: <https://doc.rust-lang.org/std/fs/struct.File.html#method.lock>.
pub(super) fn one_change(data_dir: &Path) -> (MutexGuard<'static, ()>, Option<File>) {
    let alone = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    (alone, File::open(data_dir).ok().filter(|folder| folder.lock().is_ok()))
}

#[derive(Serialize)]
pub struct Line {
    #[serde(flatten)]
    dictation: Dictation,
}

impl Line {
    /// Without what the language model was asked: it has what the user had selected and copied, and a coding agent can
    /// run this command. The details of the dictation in the app show it.
    pub fn new(dictation: Dictation) -> Self {
        Self { dictation: Dictation { prompt: None, ..dictation } }
    }

    /// Without what a terminal would obey
    pub fn text(&self) -> String {
        text::printable(self.dictation.result.as_deref().unwrap_or(&self.dictation.raw_text))
    }

    /// The words before a language model has changed them, if it has
    pub fn spoken(&self) -> Option<String> {
        self.dictation.result.as_ref().filter(|result| **result != self.dictation.raw_text)?;
        Some(text::printable(&self.dictation.raw_text))
    }

    /// "2026-12-28 14:00 | Mail | Message | 12 words | id: ..."
    pub fn describe(&self) -> String {
        let Dictation { mode_name, words, id, .. } = &self.dictation;
        format!("{} | {} | {} | {words} words | id: {id}", self.time(), self.place(), text::one_line(&text::printable(mode_name)))
    }

    pub fn place(&self) -> String {
        text::one_line(&text::printable(self.dictation.app_name.as_deref().unwrap_or("-")))
    }

    /// Where the user is
    pub fn started(&self) -> Option<DateTime<Local>> {
        DateTime::parse_from_rfc3339(&self.dictation.created_at).ok().map(|time| time.with_timezone(&Local))
    }

    pub fn time(&self) -> String {
        self.started().map_or_else(|| self.dictation.created_at.clone(), |time| time.format("%Y-%m-%d %H:%M").to_string())
    }
}

/// Only reads, see `claude::meetings::open` for how
async fn open(data_dir: &Path) -> Result<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(data_dir.join("meeting_minutes.sqlite"))
        .create_if_missing(false)
        .busy_timeout(std::time::Duration::from_secs(5))
        .pragma("query_only", "ON");
    SqlitePool::connect_with(options).await.context("There is no data of Meetily yet. Open the app first.")
}

pub async fn list(data_dir: &Path, query: &str, count: i64) -> Result<Vec<Line>> {
    let found = history::list(&open(data_dir).await?, query, count.max(1), 0).await?;
    Ok(found.into_iter().map(Line::new).collect())
}

pub async fn all(data_dir: &Path) -> Result<Vec<Line>> {
    list(data_dir, "", i64::MAX).await
}

/// By its ID, or by its place: 1 is the last one
pub async fn get(data_dir: &Path, which: &str) -> Result<Line> {
    let pool = open(data_dir).await?;
    let found = match which.parse::<i64>() {
        Ok(place) if place > 0 => history::list(&pool, "", 1, place - 1).await?.pop(),
        _ => history::get(&pool, which).await?,
    };
    found.map(Line::new).context("There is no such dictation")
}

/// The ID of a dictation that can be written down once more
pub async fn with_sound(data_dir: &Path, which: &str) -> Result<String> {
    let Line { dictation } = get(data_dir, which).await?;
    if dictation.error.as_deref() == Some(PENDING) {
        bail!("This dictation is still being written. Try it again in a moment");
    }
    if !history::audio_path(data_dir, &dictation.id).is_file() {
        bail!("The sound of this dictation is gone");
    }
    Ok(dictation.id)
}

pub async fn stats(data_dir: &Path) -> Result<String> {
    let stats = history::stats(&open(data_dir).await?).await?;
    let speed = stats.words as f64 / (stats.duration_ms as f64 / 60_000.0).max(1.0 / 60.0);
    Ok(format!("{} words, {:.0} words per minute", stats.words, speed))
}

/// The text or the error of a file that was opened after `started`, or nothing as long as it is being written
pub async fn finished_file(data_dir: &Path, name: &str, started: &str) -> Result<Option<Result<String, String>>> {
    let latest = history::list(&open(data_dir).await?, "", 20, 0).await?;
    let own = latest.into_iter().find(|d| d.app_name.as_deref() == Some(name) && d.app_id.is_none() && d.created_at.as_str() >= started);
    Ok(own.filter(|dictation| dictation.error.as_deref() != Some(PENDING)).map(|dictation| match dictation.error {
        Some(error) if dictation.raw_text.is_empty() => Err(text::printable(&error)),
        _ => Ok(text::printable(dictation.result.as_ref().unwrap_or(&dictation.raw_text))),
    }))
}

/// ID, name, and whether it is the active one
pub fn modes(data_dir: &Path) -> Result<Vec<(String, String, bool)>> {
    let modes = Modes::load(data_dir)?;
    let active = modes.active().id.clone();
    Ok(modes.modes.into_iter().map(|mode| (mode.id.clone(), mode.name, mode.id == active)).collect())
}

/// Whether the links of the command line are followed
pub fn links(data_dir: &Path) -> Result<Links> {
    Ok(Settings::load(data_dir)?.links())
}

/// The script that gets each dictation, for `meetily doctor`
pub fn script(data_dir: &Path) -> String {
    super::script::describe(data_dir)
}

pub fn words(data_dir: &Path) -> Result<Vec<String>> {
    let line = |entry: Entry| text::one_line(&text::printable(&entry.replacement.map_or(entry.word.clone(), |text| format!("{} -> {text}", entry.word))));
    Ok(Vocabulary::load(data_dir)?.0.into_iter().map(line).collect())
}

/// Returns whether the word was there before, and is now another one.
pub fn add_word(data_dir: &Path, word: &str, replacement: Option<String>) -> Result<bool> {
    change_word(data_dir, word, Some(Entry { word: word.trim().to_string(), replacement, by_claude: false }), false)
}

pub fn remove_word(data_dir: &Path, word: &str) -> Result<()> {
    change_word(data_dir, word, None, false).map(|_| ())
}

/// For a language model: only how a word is spelled. A replacement is written into any program later, also into a
/// terminal, so it needs another permission, see by_claude.rs.
pub fn add_spelling(data_dir: &Path, word: &str) -> Result<bool> {
    change_word(data_dir, word, Some(Entry { word: word.trim().to_string(), ..Default::default() }), true)
}

pub fn remove_spelling(data_dir: &Path, word: &str) -> Result<()> {
    change_word(data_dir, word, None, true).map(|_| ())
}

fn change_word(data_dir: &Path, word: &str, new: Option<Entry>, only_spellings: bool) -> Result<bool> {
    let _one = one_change(data_dir);
    let mut vocabulary = Vocabulary::load(data_dir)?;
    let word = word.trim();
    if word.is_empty() {
        bail!("The word is empty");
    }
    let is_same = |entry: &Entry| entry.word.to_lowercase() == word.to_lowercase();
    if only_spellings && vocabulary.0.iter().any(|entry| is_same(entry) && entry.replacement.is_some()) {
        bail!("This word has a replacement, which stays as it is. The user can change it on the page Vocabulary in Meetily.");
    }
    if only_spellings {
        by_claude::follow(data_dir, word, vocabulary.0.iter().find(|entry| is_same(entry)), new.as_ref())?;
    }
    let count = vocabulary.0.len();
    vocabulary.0.retain(|entry| !is_same(entry));
    let was_there = vocabulary.0.len() < count;
    match new {
        Some(entry) => vocabulary.0.insert(0, entry),
        None if !was_there => bail!("There is no such word"),
        None => {}
    }
    vocabulary.save(data_dir)?;
    Ok(was_there)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const SECRET: &str = "a copied password";

    #[test]
    fn the_app_and_the_server_change_the_vocabulary_one_after_another() {
        let dir = tempfile::tempdir().unwrap();
        // As the other process has it
        let other = File::open(dir.path()).unwrap();
        let one = one_change(dir.path());
        assert!(other.try_lock().is_err());
        drop(one);
        other.lock().unwrap();
    }

    /// Three dictations in the database of `claude::meetings::tests::sample`
    pub async fn add_samples(data_dir: &Path) {
        let pool = SqlitePool::connect_with(SqliteConnectOptions::new().filename(data_dir.join("meeting_minutes.sqlite"))).await.unwrap();
        let dictation = |id: &str, day: u8, raw_text: &str, app: &str| Dictation {
            id: id.into(),
            created_at: format!("2026-12-{day:02}T12:00:00+00:00"),
            raw_text: raw_text.into(),
            result: None,
            error: None,
            mode_name: "Message".into(),
            app_id: Some("com.example".into()),
            app_name: Some(app.into()),
            duration_ms: 4000,
            voice_ms: 90,
            language_ms: None,
            words: 5,
            voice_model: None,
            language_model: None,
            prompt: None,
            segments: None,
            imported: false,
            app_version: None,
            place: None,
            tuned: false,
        };
        let changed = Dictation {
            app_version: Some("0.5.0".into()),
            result: Some("Can we move the meeting to Monday?".into()),
            prompt: Some(format!("Rewrite this. Copied text: {SECRET}")),
            ..dictation("changed", 20, "uh can we move the meeting to Friday no Monday", "Mail")
        };
        for dictation in [dictation("first", 1, "Нужно обсудить сроки поставки", "Notes"), changed, dictation("silent", 21, "", "Mail")] {
            history::save(&pool, &dictation).await.unwrap();
        }
        pool.close().await;
    }

    #[tokio::test]
    async fn a_dictation_is_found_by_its_place_and_its_id() {
        let dir = crate::claude::meetings::tests::sample().await;
        add_samples(dir.path()).await;
        let by_id = get(dir.path(), "changed").await.unwrap();
        assert_eq!(by_id.text(), "Can we move the meeting to Monday?");
        assert_eq!(by_id.spoken().unwrap(), "uh can we move the meeting to Friday no Monday");
        assert_eq!(get(dir.path(), "2").await.unwrap().describe(), by_id.describe());
        assert!(by_id.describe().ends_with(" | Mail | Message | 5 words | id: changed"));
        assert_eq!(get(dir.path(), "3").await.unwrap().spoken(), None);
        for unknown in ["4", "0", "-1", "nobody"] {
            assert!(get(dir.path(), unknown).await.is_err(), "{unknown}");
        }
    }

    #[tokio::test]
    async fn only_a_dictation_with_its_sound_can_be_written_again() {
        let dir = crate::claude::meetings::tests::sample().await;
        add_samples(dir.path()).await;
        let sound = history::audio_path(dir.path(), "changed");
        std::fs::create_dir_all(sound.parent().unwrap()).unwrap();
        std::fs::write(sound, "RIFF").unwrap();
        assert_eq!(with_sound(dir.path(), "2").await.unwrap(), "changed");
        assert!(with_sound(dir.path(), "first").await.unwrap_err().to_string().contains("sound"));
        assert!(with_sound(dir.path(), "nobody").await.is_err());
        // Its first text is on the way
        let pool = SqlitePool::connect_with(SqliteConnectOptions::new().filename(dir.path().join("meeting_minutes.sqlite"))).await.unwrap();
        let written = get(dir.path(), "changed").await.unwrap().dictation;
        history::update(&pool, &Dictation { error: Some(PENDING.into()), ..written }).await.unwrap();
        assert!(with_sound(dir.path(), "2").await.unwrap_err().to_string().contains("still being written"));
    }

    #[tokio::test]
    async fn what_was_copied_is_not_told() {
        let dir = crate::claude::meetings::tests::sample().await;
        add_samples(dir.path()).await;
        let json = serde_json::to_string(&all(dir.path()).await.unwrap()).unwrap();
        assert!(json.contains("Monday") && !json.contains(SECRET), "{json}");
        let changed = serde_json::to_value(get(dir.path(), "changed").await.unwrap()).unwrap();
        assert!(!changed.to_string().contains(SECRET));
        assert_eq!(changed["app_version"], "0.5.0");
    }

    #[test]
    fn words_that_come_at_once_are_all_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::thread::scope(|scope| {
            for number in 0..30 {
                let data_dir = dir.path();
                scope.spawn(move || add_word(data_dir, &format!("word {number}"), None).unwrap());
            }
        });
        assert_eq!(words(dir.path()).unwrap().len(), 30);
    }

    #[test]
    fn a_word_is_there_only_once() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!add_word(dir.path(), "meetily", None).unwrap());
        add_word(dir.path(), "my mail", Some("me@example.com".into())).unwrap();
        assert!(add_word(dir.path(), " Meetily ", None).unwrap());
        assert_eq!(words(dir.path()).unwrap(), ["Meetily", "my mail -> me@example.com"]);
        remove_word(dir.path(), "MY MAIL").unwrap();
        assert_eq!(words(dir.path()).unwrap(), ["Meetily"]);
        assert!(remove_word(dir.path(), "none").is_err() && add_word(dir.path(), " ", None).is_err());
    }
}
