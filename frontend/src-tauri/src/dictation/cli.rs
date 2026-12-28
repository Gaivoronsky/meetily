//! What the command line reads and changes. See src/cli.rs

use super::history::{self, Dictation, PENDING};
use super::modes::Modes;
use super::text;
use super::vocabulary::{Entry, Vocabulary};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::SqlitePool;
use std::path::Path;

#[derive(Serialize)]
pub struct Line {
    #[serde(flatten)]
    dictation: Dictation,
}

impl Line {
    /// Without what a terminal would obey
    pub fn text(&self) -> String {
        text::printable(self.dictation.result.as_deref().unwrap_or(&self.dictation.raw_text))
    }

    pub fn place(&self) -> String {
        text::one_line(&text::printable(self.dictation.app_name.as_deref().unwrap_or("-")))
    }

    /// Where the user is
    pub fn time(&self) -> String {
        chrono::DateTime::parse_from_rfc3339(&self.dictation.created_at)
            .map_or_else(|_| self.dictation.created_at.clone(), |time| time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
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
    let found = history::list(&open(data_dir).await?, query, count.clamp(1, 100_000), 0).await?;
    Ok(found.into_iter().map(|dictation| Line { dictation }).collect())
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

pub fn words(data_dir: &Path) -> Result<Vec<String>> {
    let line = |entry: Entry| text::one_line(&text::printable(&entry.replacement.map_or(entry.word.clone(), |text| format!("{} -> {text}", entry.word))));
    Ok(Vocabulary::load(data_dir)?.0.into_iter().map(line).collect())
}

pub fn add_word(data_dir: &Path, word: &str, replacement: Option<String>) -> Result<()> {
    let mut vocabulary = Vocabulary::load(data_dir)?;
    let word = word.trim();
    if word.is_empty() {
        bail!("The word is empty");
    }
    vocabulary.0.retain(|entry| entry.word.to_lowercase() != word.to_lowercase());
    vocabulary.0.insert(0, Entry { word: word.to_string(), replacement });
    vocabulary.save(data_dir)
}

pub fn remove_word(data_dir: &Path, word: &str) -> Result<()> {
    let mut vocabulary = Vocabulary::load(data_dir)?;
    let count = vocabulary.0.len();
    vocabulary.0.retain(|entry| entry.word.to_lowercase() != word.trim().to_lowercase());
    if vocabulary.0.len() == count {
        bail!("There is no such word");
    }
    vocabulary.save(data_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_there_only_once() {
        let dir = tempfile::tempdir().unwrap();
        add_word(dir.path(), "meetily", None).unwrap();
        add_word(dir.path(), "my mail", Some("me@example.com".into())).unwrap();
        add_word(dir.path(), " Meetily ", None).unwrap();
        assert_eq!(words(dir.path()).unwrap(), ["Meetily", "my mail -> me@example.com"]);
        remove_word(dir.path(), "MY MAIL").unwrap();
        assert_eq!(words(dir.path()).unwrap(), ["Meetily"]);
        assert!(remove_word(dir.path(), "none").is_err() && add_word(dir.path(), " ", None).is_err());
    }
}
