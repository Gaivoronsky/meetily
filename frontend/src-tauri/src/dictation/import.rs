//! Old dictations of other programs, as text: a file with a line of JSON for each, or the folder "recordings" of
//! Superwhisper. The form of its files is known only from other programs that read them, so nothing in them is taken for
//! granted. What was dictated, not how: no sound, and not what a language model was asked. See docs/DICTATION.md

use super::commands::oldest_kept;
use super::history::{self, Dictation};
use super::{pictures, text};
use crate::state::AppState;
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Local, NaiveDateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};
use tauri::{command, AppHandle, Emitter, Manager, Runtime, State};

const LARGEST: u64 = 256 * 1024 * 1024;

/// For what comes without the name of a mode
const MODE: &str = "Imported";
/// Longer ones are in another unit. Their sum would be too large for the statistics.
const LONGEST_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Imported {
    added: usize,
    /// Were there already
    known: usize,
    /// Would be deleted at once
    too_old: usize,
    /// Not readable, or without a text or a time
    unusable: usize,
}

/// A text of one of these fields, or nothing if there is none
fn field<'a>(value: &'a Value, names: &[&str]) -> Option<&'a str> {
    names.iter().filter_map(|name| value[name].as_str()).map(str::trim).find(|text| !text.is_empty())
}

/// A time without a zone is meant as on this Mac.
fn time(text: &str) -> Option<DateTime<Utc>> {
    if let Ok(time) = DateTime::parse_from_rfc3339(text) {
        return Some(time.with_timezone(&Utc));
    }
    let time = ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"].iter().find_map(|form| NaiveDateTime::parse_from_str(text, form).ok())?;
    time.and_local_timezone(Local).earliest().map(|time| time.with_timezone(&Utc))
}

/// `result` is what a language model has made of it, if it is another text.
fn dictation(id: Option<&str>, time: DateTime<Utc>, spoken: Option<&str>, result: Option<&str>) -> Option<Dictation> {
    // One of tomorrow would stay at the top for ever
    if time > Utc::now() + chrono::Duration::days(1) {
        return None;
    }
    let raw_text = spoken.or(result)?;
    let result = result.filter(|result| *result != raw_text);
    let text = result.unwrap_or(raw_text);
    // The same dictation always gets the same ID, so that it comes only once
    let id = id.and_then(|id| uuid::Uuid::parse_str(id).ok()).unwrap_or_else(|| {
        let hash = Sha256::digest(format!("{}\n{text}", time.timestamp()));
        uuid::Uuid::from_slice(&hash[..16]).unwrap_or_default()
    });
    Some(Dictation {
        id: id.to_string(),
        created_at: time.to_rfc3339(),
        words: text::count_words(&pictures::without_marks(text)),
        raw_text: raw_text.to_string(),
        result: result.map(str::to_string),
        mode_name: MODE.to_string(),
        imported: true,
        ..Default::default()
    })
}

/// The names of `meetily export dictations --json` are understood too.
fn from_line(value: &Value) -> Option<Dictation> {
    let found = dictation(field(value, &["id"]), time(field(value, &["time", "created_at"])?)?, field(value, &["raw_text"]), field(value, &["text", "result"]))?;
    let ms = value["seconds"].as_f64().map(|seconds| seconds * 1000.0).or_else(|| value["duration_ms"].as_f64());
    Some(Dictation {
        app_id: field(value, &["app_id"]).map(str::to_string),
        app_name: field(value, &["program", "app_name"]).map(str::to_string),
        mode_name: field(value, &["mode", "mode_name"]).unwrap_or(MODE).to_string(),
        duration_ms: ms.filter(|ms| (1.0..=LONGEST_MS).contains(ms)).map_or(0, |ms| ms as i64),
        ..found
    })
}

/// `meta.json` of Superwhisper. The unit of its `duration` is not known, so it is left out.
fn from_meta(value: &Value, folder: &str) -> Option<Dictation> {
    let written = field(value, &["datetime"]);
    let told = written.and_then(time);
    let has_zone = written.is_some_and(|text| DateTime::parse_from_rfc3339(text).is_ok());
    // The name of the folder is the second when it began, which needs no zone
    let named = folder.parse().ok().and_then(|seconds| DateTime::from_timestamp(seconds, 0));
    let is_same = |named: &DateTime<Utc>| told.is_none_or(|told| !has_zone && (told - *named).abs() < chrono::Duration::days(1));
    let time = named.filter(is_same).or(told)?;
    let found = dictation(None, time, field(value, &["rawResult"]), field(value, &["llmResult", "result"]))?;
    Some(Dictation { mode_name: field(value, &["modeName"]).unwrap_or(MODE).to_string(), ..found })
}

/// Follows no links: only what is in the chosen folder is read.
fn read_text(path: &Path) -> Result<String> {
    let about = std::fs::symlink_metadata(path)?;
    if !about.is_file() || about.len() > LARGEST {
        bail!("The file is too large, or it is none");
    }
    String::from_utf8(std::fs::read(path)?).ok().context("The file is not a text in UTF-8")
}

fn read_lines(path: &Path) -> Result<Vec<Option<Dictation>>> {
    let text = read_text(path)?;
    let lines = text.trim_start_matches('\u{feff}').lines().filter(|line| !line.trim().is_empty());
    Ok(lines.map(|line| from_line(&serde_json::from_str(line).ok()?)).collect())
}

/// The folder with all of them, the one above it, or a single one
fn read_folders(path: &Path) -> Result<Vec<Option<Dictation>>> {
    let is_one = |folder: &PathBuf| folder.join("meta.json").is_file();
    let below = |folder: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).filter(is_one).collect()
    };
    let own = Some(path.to_path_buf()).filter(is_one).into_iter().collect();
    let found = [own, below(path), below(&path.join("recordings"))].into_iter().find(|found: &Vec<PathBuf>| !found.is_empty()).unwrap_or_default();
    let read = |folder: &PathBuf| {
        let value = serde_json::from_str(&read_text(&folder.join("meta.json")).ok()?).ok()?;
        from_meta(&value, &folder.file_name()?.to_string_lossy())
    };
    Ok(found.iter().map(read).collect())
}

/// `oldest`: what is from before would be deleted after the next dictation
async fn import(pool: &SqlitePool, path: PathBuf, oldest: Option<String>) -> Result<Imported> {
    let read = move || if path.is_dir() { read_folders(&path) } else { read_lines(&path) };
    let found = tokio::task::spawn_blocking(read).await??;
    if found.iter().all(Option::is_none) {
        bail!("There are no dictations in it");
    }
    let mut count = Imported::default();
    // All of them or none
    let mut transaction = pool.begin().await?;
    for dictation in found {
        match dictation {
            None => count.unusable += 1,
            Some(dictation) if oldest.as_ref().is_some_and(|oldest| dictation.created_at < *oldest) => count.too_old += 1,
            Some(dictation) if history::add(&mut *transaction, &dictation).await? => count.added += 1,
            Some(_) => count.known += 1,
        }
    }
    transaction.commit().await?;
    Ok(count)
}

/// Asks for a file, or for a folder. Nothing, if the user has changed their mind.
#[command]
pub async fn import_dictations<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, from_folder: bool) -> Result<Option<Imported>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (sender, chosen) = tokio::sync::oneshot::channel();
    let done = move |path| {
        let _ = sender.send(path);
    };
    if from_folder {
        app.dialog().file().pick_folder(done);
    } else {
        app.dialog().file().add_filter("Lines of JSON", &["jsonl", "ndjson", "json", "txt"]).pick_file(done);
    }
    let Some(path) = chosen.await.ok().flatten() else { return Ok(None) };
    let path = path.into_path().map_err(|e| e.to_string())?;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let settings = super::settings::Settings::load(&data_dir).map_err(|e| e.to_string())?;
    let imported = import(state.db_manager.pool(), path, oldest_kept(settings.keep_days)).await.map_err(|e| format!("{e:#}"))?;
    let _ = app.emit("dictations-changed", ());
    Ok(Some(imported))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn pool() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    fn count(added: usize, known: usize, too_old: usize, unusable: usize) -> Imported {
        Imported { added, known, too_old, unusable }
    }

    #[tokio::test]
    async fn a_file_with_lines_comes_only_once() {
        let (pool, dir) = (pool().await, tempfile::tempdir().unwrap());
        let file = dir.path().join("old.jsonl");
        let lines = [
            json!({ "time": "2026-11-02T10:00:00+01:00", "text": "Hello there.", "raw_text": "uh hello there", "program": "Mail", "mode": "Mail", "seconds": 2.5 }).to_string(),
            json!({ "time": "2026-11-03T10:00:00Z", "text": "Второй текст" }).to_string(),
            String::new(),
            json!({ "time": "2026-11-03T10:00:00Z", "text": "  " }).to_string(),
            json!({ "text": "No time" }).to_string(),
            json!({ "time": "2999-01-01T00:00:00Z", "text": "Not yet" }).to_string(),
            "[1, 2".into(),
        ];
        std::fs::write(&file, format!("\u{feff}{}\r\n", lines.join("\r\n"))).unwrap();
        assert_eq!(import(&pool, file.clone(), None).await.unwrap(), count(2, 0, 0, 4));
        assert_eq!(import(&pool, file.clone(), None).await.unwrap(), count(0, 2, 0, 4));
        let all = history::list(&pool, "", 10, 0).await.unwrap();
        let expected = Dictation {
            id: all[1].id.clone(), created_at: "2026-11-02T09:00:00+00:00".into(), raw_text: "uh hello there".into(), result: Some("Hello there.".into()),
            mode_name: "Mail".into(), app_name: Some("Mail".into()), duration_ms: 2500, words: 2, imported: true, ..Default::default()
        };
        assert_eq!(all[1], expected);
        assert_eq!((all[0].raw_text.as_str(), all[0].result.as_ref(), all[0].mode_name.as_str(), all[0].words), ("Второй текст", None, MODE, 2));
        // The page finds its files by this
        assert!(all.iter().all(|dictation| uuid::Uuid::parse_str(&dictation.id).is_ok_and(|id| id.to_string() == dictation.id)));
        std::fs::write(&file, "word\nother\n").unwrap();
        assert!(import(&pool, file, None).await.is_err());
    }

    #[tokio::test]
    async fn an_own_export_comes_back_without_touching_what_is_there() {
        let (pool, dir) = (pool().await, tempfile::tempdir().unwrap());
        let own = |id: &str, text: &str| Dictation {
            id: id.into(), created_at: "2026-12-01T10:00:00.5+00:00".into(), raw_text: text.into(), mode_name: "Note".into(), app_id: Some("com.example".into()),
            app_name: Some("Notes".into()), duration_ms: 4000, voice_ms: 90, words: 2, voice_model: Some("TinyASR".into()), segments: Some("[]".into()), ..Default::default()
        };
        let (here, gone) = (own("7b0c2a52-6a3e-4c55-9d5b-0d9d3f6a4a11", "Still here"), own("5f2d9f0e-1c7b-4b43-8f0e-3b1f0a9c2d22", "Was deleted"));
        history::save(&pool, &Dictation { result: Some("Written again".into()), ..here.clone() }).await.unwrap();
        let file = dir.path().join("dictations.jsonl");
        let line = |dictation: &Dictation| serde_json::to_string(dictation).unwrap();
        std::fs::write(&file, format!("{}\n{}\n", line(&here), line(&gone))).unwrap();
        assert_eq!(import(&pool, file, None).await.unwrap(), count(1, 1, 0, 0));
        assert_eq!(history::get(&pool, &here.id).await.unwrap().unwrap().result.as_deref(), Some("Written again"));
        let back = history::get(&pool, &gone.id).await.unwrap().unwrap();
        // The sentences are for playing, and nothing was written down here
        let expected = Dictation { created_at: back.created_at.clone(), voice_ms: 0, voice_model: None, segments: None, imported: true, ..gone };
        assert_eq!(back, expected);
        assert_eq!(history::stats(&pool).await.unwrap().words, 4);
    }

    #[tokio::test]
    async fn folders_of_superwhisper_are_read() {
        let (pool, dir) = (pool().await, tempfile::tempdir().unwrap());
        let add = |name: &str, meta: &str| {
            let folder = dir.path().join("recordings").join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("meta.json"), meta).unwrap();
            std::fs::write(folder.join("output.wav"), "sound").unwrap();
        };
        add("1764583200", &json!({ "rawResult": "um send it", "llmResult": "Send it.", "result": "um send it", "prompt": "Copied text: a password", "modeName": "Message", "datetime": "2025-12-01T10:00:00Z", "duration": 1200 }).to_string());
        // Without a language model, and with a time that nobody can read
        add("1764583300", &json!({ "result": "Plain text", "llmResult": "", "datetime": 5, "segments": [{ "text": "Plain text" }] }).to_string());
        add("broken", "{");
        std::fs::create_dir_all(dir.path().join("recordings/empty")).unwrap();
        // The folder above works too
        assert_eq!(import(&pool, dir.path().to_path_buf(), None).await.unwrap(), count(2, 0, 0, 1));
        assert_eq!(import(&pool, dir.path().join("recordings"), None).await.unwrap(), count(0, 2, 0, 1));
        assert_eq!(import(&pool, dir.path().join("recordings/1764583200"), None).await.unwrap(), count(0, 1, 0, 0));
        let all = history::list(&pool, "", 10, 0).await.unwrap();
        assert_eq!((all[0].raw_text.as_str(), all[0].created_at.as_str(), all[0].mode_name.as_str()), ("Plain text", "2025-12-01T10:01:40+00:00", MODE));
        assert_eq!((all[1].raw_text.as_str(), all[1].result.as_deref(), all[1].mode_name.as_str()), ("um send it", Some("Send it."), "Message"));
        assert!(all.iter().all(|dictation| dictation.prompt.is_none() && dictation.duration_ms == 0 && dictation.imported));
        // Nobody knows how long they took, so they would make the user faster
        assert_eq!(history::stats(&pool).await.unwrap(), history::Stats { words: 0, duration_ms: 0 });
        assert!(import(&pool, dir.path().join("recordings/empty"), None).await.is_err());
    }

    #[test]
    fn the_name_of_a_folder_knows_its_zone() {
        let begun = |folder: &str, datetime: &str| from_meta(&json!({ "result": "Text", "datetime": datetime }), folder).unwrap().created_at;
        // Nobody knows whether this is UTC or the time of the place where it was
        for datetime in ["2025-12-01T10:00:00", "2025-12-01T15:00:00", "2025-12-01T05:00:00"] {
            assert_eq!(begun("1764583200", datetime), "2025-12-01T10:00:00+00:00", "{datetime}");
        }
        assert_eq!(begun("1764583200", "2025-12-01T15:00:00Z"), "2025-12-01T15:00:00+00:00");
        // Not a time, or no number
        let own = time("2025-12-01T15:00:00").unwrap().to_rfc3339();
        assert_eq!((begun("12", "2025-12-01T15:00:00"), begun("first", "2025-12-01T15:00:00")), (own.clone(), own));
    }

    #[tokio::test]
    async fn the_statistics_have_only_what_has_a_length() {
        let (pool, dir) = (pool().await, tempfile::tempdir().unwrap());
        let file = dir.path().join("old.jsonl");
        let line = |day: u8, seconds: Value| json!({ "time": format!("2026-11-{day:02}T10:00:00Z"), "text": "Two words", "program": "Mail", "app_id": "com.apple.mail", "seconds": seconds });
        // A length in another unit would end in an overflow
        let lines = [line(1, json!(2)), line(2, Value::Null), line(3, json!(1e300)), line(4, json!(-1))];
        std::fs::write(&file, lines.map(|line| line.to_string()).join("\n")).unwrap();
        assert_eq!(import(&pool, file, None).await.unwrap(), count(4, 0, 0, 0));
        assert_eq!(history::stats(&pool).await.unwrap(), history::Stats { words: 2, duration_ms: 2000 });
        let report = history::report(&pool).await.unwrap();
        assert_eq!((report.days.len(), report.places.iter().map(|place| place.words).sum::<i64>()), (1, 2));
    }

    #[test]
    fn a_mark_for_a_picture_is_no_word() {
        let found = from_line(&json!({ "time": "2026-11-01T10:00:00Z", "raw_text": "See [image 1] here" })).unwrap();
        assert_eq!((found.words, found.raw_text.as_str()), (2, "See [image 1] here"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_does_not_lead_out_of_the_folder() {
        let (pool, dir, other) = (pool().await, tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let meta = other.path().join("meta.json");
        std::fs::write(&meta, json!({ "result": "Elsewhere", "datetime": "2025-12-01T10:00:00Z" }).to_string()).unwrap();
        std::os::unix::fs::symlink(other.path(), dir.path().join("linked")).unwrap();
        std::fs::create_dir(dir.path().join("own")).unwrap();
        std::os::unix::fs::symlink(&meta, dir.path().join("own/meta.json")).unwrap();
        assert!(import(&pool, dir.path().to_path_buf(), None).await.is_err());
    }

    #[tokio::test]
    async fn what_would_be_deleted_at_once_is_left_out() {
        let (pool, dir) = (pool().await, tempfile::tempdir().unwrap());
        let file = dir.path().join("old.jsonl");
        let recent = (Utc::now() - chrono::Duration::days(2)).to_rfc3339();
        let lines = [json!({ "time": "2020-01-01T00:00:00Z", "text": "Old" }), json!({ "time": recent, "text": "Recent" })];
        std::fs::write(&file, lines.map(|line| line.to_string()).join("\n")).unwrap();
        assert_eq!(import(&pool, file, oldest_kept(Some(7))).await.unwrap(), count(1, 0, 1, 0));
    }

    #[test]
    fn a_time_without_a_zone_is_of_this_mac() {
        let expected = NaiveDateTime::parse_from_str("2026-06-01 09:30:00", "%Y-%m-%d %H:%M:%S").unwrap().and_local_timezone(Local).unwrap();
        for text in ["2026-06-01T09:30:00", "2026-06-01 09:30:00", "2026-06-01T09:30:00.000"] {
            assert_eq!(time(text), Some(expected.with_timezone(&Utc)), "{text}");
        }
        assert_eq!((time("yesterday"), time("")), (None, None));
    }
}
