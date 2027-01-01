//! Old dictations of other programs, as text: a file with named columns, the database of Wispr Flow, or the folder
//! "recordings" of Superwhisper. The forms of the last two are known only from other programs that read them, so nothing
//! in them is taken for granted. What was dictated, not how: no sound, and not what a language model was asked. See
//! docs/DICTATION.md

use super::commands::oldest_kept;
use super::history::{self, Dictation};
use super::mode_file::without_hidden;
use super::rows::{self, plain, Row, Rows};
use super::{pictures, text};
use crate::state::AppState;
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{command, AppHandle, Emitter, Manager, Runtime, State};

/// For what comes without the name of a mode
const MODE: &str = "Imported";
/// Longer ones are in another unit. Their sum would be too large for the statistics.
const LONGEST_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
/// Letters of the name of a program, a mode or a column
const LONGEST_NAME: usize = 100;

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

/// What was understood of a column
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Column {
    part: &'static str,
    /// As it is in the file
    name: String,
}

#[derive(Debug, Default)]
struct Found {
    /// `None` for one that is not usable
    dictations: Vec<Option<Dictation>>,
    /// Of a folder there are none
    columns: Vec<Column>,
}

/// What the user sees before anything is added
#[derive(Debug, PartialEq, Serialize)]
pub struct Preview {
    /// What an import would do now
    count: Imported,
    /// When the first and the last of the new ones were dictated
    first: Option<String>,
    last: Option<String>,
    /// The beginning of the last one
    example: Option<String>,
    columns: Vec<Column>,
}

/// What was read, until the user has answered. The page has only the preview of it, and cannot name a file.
static FOUND: Mutex<Option<Found>> = Mutex::new(None);

fn keep_found(found: Option<Found>) -> Option<Found> {
    std::mem::replace(&mut *FOUND.lock().unwrap_or_else(|e| e.into_inner()), found)
}

/// A text of one of these fields, or nothing if there is none
fn field<'a>(value: &'a Value, names: &[&str]) -> Option<&'a str> {
    names.iter().filter_map(|name| value[name].as_str()).map(str::trim).find(|text| !text.is_empty())
}

/// A time without a zone is meant as on this Mac, unless it `is_utc`. A number is in seconds or milliseconds since 1970.
fn time(text: &str, is_utc: bool) -> Option<DateTime<Utc>> {
    if let Ok(number) = text.parse::<f64>() {
        // In seconds this would be after the year 5000
        let ms = if number < 1e11 { number * 1000.0 } else { number };
        // The number of a row, or a day such as 20261201, is no time
        return DateTime::from_timestamp_millis(ms as i64).filter(|time| time.year() >= 2000);
    }
    let zoned = ["%Y-%m-%dT%H:%M:%S%.f%z", "%Y-%m-%d %H:%M:%S%.f %z"].iter().find_map(|form| DateTime::parse_from_str(text, form).ok());
    if let Some(time) = DateTime::parse_from_rfc3339(text).ok().or(zoned) {
        return Some(time.with_timezone(&Utc));
    }
    let (text, is_utc) = text.strip_suffix(" UTC").map_or((text, is_utc), |text| (text, true));
    let forms = ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M"];
    let time = forms.iter().find_map(|form| NaiveDateTime::parse_from_str(text, form).ok());
    let time = time.or_else(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?.and_hms_opt(0, 0, 0))?;
    if is_utc { Some(time.and_utc()) } else { time.and_local_timezone(Local).earliest().map(|time| time.with_timezone(&Utc)) }
}

/// `result` is what a language model has made of it, if it is another text.
fn dictation(id: Option<&str>, time: DateTime<Utc>, spoken: Option<&str>, result: Option<&str>) -> Option<Dictation> {
    // One of tomorrow would stay at the top for ever
    if time > Utc::now() + chrono::Duration::days(1) {
        return None;
    }
    let text = result.or(spoken)?;
    // The same dictation always gets the same ID, so that it comes only once
    let id = id.and_then(|id| uuid::Uuid::parse_str(id).ok()).unwrap_or_else(|| {
        let hash = Sha256::digest(format!("{}\n{text}", time.timestamp()));
        uuid::Uuid::from_slice(&hash[..16]).unwrap_or_default()
    });
    let clean = |text: &str| Some(without_hidden(text)).filter(|text| !text.trim().is_empty());
    let result = result.and_then(clean);
    let raw_text = spoken.and_then(clean).or_else(|| result.clone())?;
    if [Some(&raw_text), result.as_ref()].into_iter().flatten().any(|text| text.chars().nth(rows::LONGEST).is_some()) {
        return None;
    }
    let result = result.filter(|result| *result != raw_text);
    Some(Dictation {
        id: id.to_string(),
        created_at: time.to_rfc3339(),
        words: text::count_words(&pictures::without_marks(result.as_ref().unwrap_or(&raw_text))),
        mode_name: MODE.to_string(),
        imported: true,
        raw_text,
        result,
        ..Default::default()
    })
}

fn name(text: &str) -> Option<String> {
    let name: String = text::one_line(&without_hidden(text)).chars().take(LONGEST_NAME).collect();
    (!name.is_empty()).then_some(name)
}

/// Such as "com.apple.mail". Some programs write only this down.
fn is_program_id(text: &str) -> bool {
    text.len() <= LONGEST_NAME && text.contains('.') && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// What is in a field, also a number
fn content(row: &Row, name: &str) -> Option<String> {
    let text = match row.get(name)? {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

/// Milliseconds, or a number in an unknown unit. "1:05" is always in minutes and seconds.
fn length(text: &str, unit: Option<f64>) -> Option<f64> {
    let ms = match text.split_once(':') {
        None => text.parse::<f64>().ok()? * unit?,
        Some(_) => text.split(':').try_fold(0.0, |sum, part| Some(sum * 60.0 + part.parse::<f64>().ok()?))? * 1000.0,
    };
    (1.0..=LONGEST_MS).contains(&ms).then_some(ms)
}

/// Which column of a file has what
#[derive(Debug, Default)]
struct Columns {
    id: Option<String>,
    text: Option<String>,
    spoken: Option<String>,
    /// Two if the day has a column of its own
    time: Vec<String>,
    program: Option<String>,
    /// Also if it is empty: then the name of the program is no ID, but maybe that of a file
    program_id: Option<String>,
    mode: Option<String>,
    /// And the milliseconds of its unit
    length: Option<(String, Option<f64>)>,
}

impl Columns {
    fn of(Rows { rows, is_utc }: &Rows) -> Self {
        let rows: Vec<&Row> = rows.iter().flatten().collect();
        // Every name of the file by how it is compared. In lines of JSON each can have its own.
        let mut names: HashMap<String, &str> = HashMap::new();
        rows.iter().flat_map(|row| row.keys()).for_each(|name| drop(names.entry(plain(name)).or_insert(name)));
        let is_filled = |name: &str| rows.iter().any(|row| content(row, name).is_some());
        let find = |wanted: &[&str]| wanted.iter().filter_map(|name| names.get(*name)).find(|name| is_filled(name)).map(|name| name.to_string());
        let text = find(rows::TEXT);
        let spoken: Vec<&str> = rows::SPOKEN.iter().copied().filter(|name| text.as_deref().is_none_or(|text| plain(text) != *name)).collect();
        let is_time = |wanted: &Vec<String>| rows.iter().any(|row| when(row, wanted).is_some_and(|text| time(&text, *is_utc).is_some()));
        let day = names.get("date").zip(names.get("time")).map(|(day, clock)| vec![day.to_string(), clock.to_string()]);
        let times = day.into_iter().chain(rows::TIME.iter().filter_map(|name| names.get(*name)).map(|name| vec![name.to_string()]));
        let mut columns = Self {
            id: find(rows::ID),
            spoken: find(&spoken),
            time: times.into_iter().find(is_time).unwrap_or_default(),
            program: find(rows::PROGRAM),
            program_id: rows::PROGRAM_ID.iter().find_map(|name| names.get(*name)).map(|name| name.to_string()),
            mode: find(rows::MODE),
            length: None,
            text,
        };
        let known = |wanted: &[&str], unit: f64| find(wanted).map(|name| (name, Some(unit)));
        columns.length = known(rows::SECONDS, 1000.0).or_else(|| known(rows::MILLISECONDS, 1.0)).or_else(|| {
            let name = find(rows::LENGTH)?;
            let unit = columns.unit(&rows, &name);
            Some((name, unit))
        });
        columns
    }

    /// The length has no unit, but the texts tell it: nobody speaks a thousand times faster or slower than the others.
    fn unit(&self, rows: &[&Row], length: &str) -> Option<f64> {
        let speed = |row: &&Row| {
            let words = text::count_words(&self.text.iter().chain(&self.spoken).find_map(|name| content(row, name))?);
            let length: f64 = content(row, length)?.parse().ok()?;
            (words > 0 && length > 0.0).then(|| words as f64 / length)
        };
        let mut speeds: Vec<f64> = rows.iter().filter_map(speed).collect();
        speeds.sort_by(f64::total_cmp);
        let words_per_second = 0.3..=10.0;
        let usual = *speeds.get(speeds.len() / 2)?;
        [1000.0, 1.0].into_iter().find(|unit| words_per_second.contains(&(usual * 1000.0 / unit)))
    }

    fn dictation(&self, row: &Row, is_utc: bool) -> Option<Dictation> {
        let get = |name: &Option<String>| name.as_ref().and_then(|name| content(row, name));
        let time = time(&when(row, &self.time)?, is_utc)?;
        let found = dictation(get(&self.id).as_deref(), time, get(&self.spoken).as_deref(), get(&self.text).as_deref())?;
        let program = get(&self.program).and_then(|program| name(&program));
        let app_id = if self.program_id.is_some() { get(&self.program_id) } else { program.clone() }.filter(|id| is_program_id(id));
        let length = self.length.as_ref().and_then(|(name, unit)| length(&content(row, name)?, *unit));
        Some(Dictation {
            app_name: program.or_else(|| app_id.clone()),
            app_id,
            mode_name: get(&self.mode).and_then(|mode| name(&mode)).unwrap_or(MODE.to_string()),
            duration_ms: length.map_or(0, |ms| ms as i64),
            ..found
        })
    }

    /// For the user, who can see whether it was understood
    fn told(&self) -> Vec<Column> {
        // Without a finished text the spoken one is what comes
        let (text, spoken) = if self.text.is_some() { (&self.text, &self.spoken) } else { (&self.spoken, &None) };
        let length = self.length.as_ref().filter(|(_, unit)| unit.is_some()).map(|(name, _)| name.clone());
        let time = (!self.time.is_empty()).then(|| self.time.join(", "));
        let program = self.program.clone().or_else(|| self.program_id.clone());
        [("text", text.clone()), ("spoken", spoken.clone()), ("time", time), ("program", program), ("mode", self.mode.clone()), ("length", length)]
            .into_iter()
            .filter_map(|(part, column)| Some(Column { part, name: name(&column?)? }))
            .collect()
    }
}

/// The time of a row, also from two columns
fn when(row: &Row, columns: &[String]) -> Option<String> {
    let parts: Option<Vec<String>> = columns.iter().map(|name| content(row, name)).collect();
    parts.map(|parts| parts.join(" ")).filter(|text| !text.is_empty())
}

fn understand(rows: Rows) -> Result<Found> {
    let columns = Columns::of(&rows);
    if columns.text.is_none() && columns.spoken.is_none() || columns.time.is_empty() {
        bail!("There are no dictations in it. Each needs a field or a column with the name “text” and one with the name “time”");
    }
    let dictations = rows.rows.iter().map(|row| columns.dictation(row.as_ref()?, rows.is_utc)).collect();
    Ok(Found { dictations, columns: columns.told() })
}

/// `meta.json` of Superwhisper. The unit of its `duration` is not known, so it is left out.
fn from_meta(value: &Value, folder: &str) -> Option<Dictation> {
    let written = field(value, &["datetime"]);
    let told = written.and_then(|text| time(text, false));
    let has_zone = written.is_some_and(|text| DateTime::parse_from_rfc3339(text).is_ok());
    // The name of the folder is the second when it began, which needs no zone
    let named = folder.parse().ok().and_then(|seconds| DateTime::from_timestamp(seconds, 0));
    let is_same = |named: &DateTime<Utc>| told.is_none_or(|told| !has_zone && (told - *named).abs() < chrono::Duration::days(1));
    let time = named.filter(is_same).or(told)?;
    let found = dictation(None, time, field(value, &["rawResult"]), field(value, &["llmResult", "result"]))?;
    Some(Dictation { mode_name: field(value, &["modeName"]).and_then(name).unwrap_or(MODE.to_string()), ..found })
}

/// The folder with all of them, the one above it, or a single one
fn read_folders(path: &Path) -> Result<Found> {
    let is_one = |folder: &PathBuf| folder.join("meta.json").is_file();
    let below = |folder: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).filter(is_one).collect()
    };
    let own = Some(path.to_path_buf()).filter(is_one).into_iter().collect();
    let found = [own, below(path), below(&path.join("recordings"))].into_iter().find(|found: &Vec<PathBuf>| !found.is_empty()).unwrap_or_default();
    let read = |folder: &PathBuf| {
        let value = serde_json::from_str(&rows::read_text(&folder.join("meta.json")).ok()?).ok()?;
        from_meta(&value, &folder.file_name()?.to_string_lossy())
    };
    if found.len() > rows::MOST {
        bail!("There are more than {} dictations in it", rows::MOST);
    }
    Ok(Found { dictations: found.iter().map(read).collect(), columns: Vec::new() })
}

async fn read(path: PathBuf) -> Result<Found> {
    let mut found = if path.is_dir() {
        tokio::task::spawn_blocking(move || read_folders(&path)).await??
    } else {
        let rows = rows::read(path).await?;
        tokio::task::spawn_blocking(move || understand(rows)).await??
    };
    if found.dictations.iter().all(Option::is_none) {
        bail!("There are no dictations in it");
    }
    if found.dictations.iter().flatten().any(|dictation| dictation.app_id.is_some() && dictation.app_id == dictation.app_name) {
        name_programs(&mut found, &programs().await);
    }
    Ok(found)
}

/// The names of the installed programs by their IDs
async fn programs() -> HashMap<String, String> {
    #[cfg(target_os = "macos")]
    let programs = tokio::task::spawn_blocking(super::macos::programs).await.unwrap_or_default().into_iter().map(|program| (program.id, program.name)).collect();
    #[cfg(not(target_os = "macos"))]
    let programs = HashMap::new();
    programs
}

/// One that is not on this Mac keeps its ID as its name.
fn name_programs(found: &mut Found, programs: &HashMap<String, String>) {
    for dictation in found.dictations.iter_mut().flatten().filter(|dictation| dictation.app_id == dictation.app_name) {
        if let Some(name) = dictation.app_id.as_ref().and_then(|id| programs.get(id)) {
            dictation.app_name = Some(name.clone());
        }
    }
}

/// The new ones, and how many are left out. `known` are the IDs in the history. `oldest`: what is from before would be
/// deleted after the next dictation.
fn sort<'a>(found: &'a Found, mut known: HashSet<String>, oldest: &Option<String>) -> (Vec<&'a Dictation>, Imported) {
    let (mut new, mut count) = (Vec::new(), Imported::default());
    for dictation in &found.dictations {
        match dictation {
            None => count.unusable += 1,
            Some(dictation) if oldest.as_ref().is_some_and(|oldest| dictation.created_at < *oldest) => count.too_old += 1,
            Some(dictation) if known.insert(dictation.id.clone()) => new.push(dictation),
            Some(_) => count.known += 1,
        }
    }
    count.added = new.len();
    (new, count)
}

async fn preview(pool: &SqlitePool, found: &Found, oldest: Option<String>) -> Result<Preview> {
    const EXAMPLE: usize = 200;
    let (new, count) = sort(found, history::ids(pool).await?, &oldest);
    let last = new.iter().max_by(|one, other| one.created_at.cmp(&other.created_at));
    Ok(Preview {
        count,
        first: new.iter().map(|dictation| dictation.created_at.clone()).min(),
        last: last.map(|dictation| dictation.created_at.clone()),
        example: last.map(|dictation| text::one_line(dictation.result.as_ref().unwrap_or(&dictation.raw_text)).chars().take(EXAMPLE).collect()),
        columns: found.columns.clone(),
    })
}

async fn import(pool: &SqlitePool, found: &Found, oldest: Option<String>) -> Result<Imported> {
    let (new, count) = sort(found, history::ids(pool).await?, &oldest);
    // All of them or none
    let mut transaction = pool.begin().await?;
    for dictation in new {
        history::add(&mut *transaction, dictation).await?;
    }
    transaction.commit().await?;
    Ok(count)
}

fn oldest<R: Runtime>(app: &AppHandle<R>) -> Result<Option<String>, String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let settings = super::settings::Settings::load(&data_dir).map_err(|e| e.to_string())?;
    Ok(oldest_kept(settings.keep_days))
}

/// Asks for a file, or for a folder, and tells what is in it. Nothing is added yet. Nothing at all, if the user has changed
/// their mind.
#[command]
pub async fn read_old_dictations<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, from_folder: bool) -> Result<Option<Preview>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (sender, chosen) = tokio::sync::oneshot::channel();
    let done = move |path| {
        let _ = sender.send(path);
    };
    if from_folder {
        app.dialog().file().pick_folder(done);
    } else {
        app.dialog().file().add_filter("JSON, CSV or a database", &["jsonl", "ndjson", "json", "csv", "tsv", "txt", "sqlite"]).pick_file(done);
    }
    let Some(path) = chosen.await.ok().flatten() else { return Ok(None) };
    let path = path.into_path().map_err(|e| e.to_string())?;
    let found = read(path).await.map_err(|e| format!("{e:#}"))?;
    let preview = preview(state.db_manager.pool(), &found, oldest(&app)?).await.map_err(|e| format!("{e:#}"))?;
    keep_found(Some(found));
    Ok(Some(preview))
}

/// Adds what `read_old_dictations` has shown.
#[command]
pub async fn import_dictations<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>) -> Result<Imported, String> {
    let _awake = crate::audio::awake::Awake::without_nap("Importing dictations");
    let found = keep_found(None).ok_or("Choose the file again")?;
    let imported = import(state.db_manager.pool(), &found, oldest(&app)?).await.map_err(|e| format!("{e:#}"))?;
    let _ = app.emit("dictations-changed", ());
    Ok(imported)
}

/// The user does not want them.
#[command]
pub async fn forget_old_dictations() {
    keep_found(None);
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

    async fn bring(pool: &SqlitePool, path: PathBuf, oldest: Option<String>) -> Result<Imported> {
        import(pool, &read(path).await?, oldest).await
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
        assert_eq!(bring(&pool, file.clone(), None).await.unwrap(), count(2, 0, 0, 4));
        assert_eq!(bring(&pool, file.clone(), None).await.unwrap(), count(0, 2, 0, 4));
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
        assert!(bring(&pool, file, None).await.is_err());
    }

    #[tokio::test]
    async fn an_own_export_comes_back_without_touching_what_is_there() {
        let (pool, dir) = (pool().await, tempfile::tempdir().unwrap());
        let own = |id: &str, text: &str| Dictation {
            id: id.into(), created_at: "2026-12-01T10:00:00.5+00:00".into(), raw_text: text.into(), mode_name: "Note".into(), app_id: Some("com.example".into()),
            app_name: Some("Notes".into()), duration_ms: 4000, voice_ms: 90, words: 2, voice_model: Some("TinyASR".into()), segments: Some("[]".into()),
            app_version: Some("0.5.0".into()), ..Default::default()
        };
        let (here, gone) = (own("7b0c2a52-6a3e-4c55-9d5b-0d9d3f6a4a11", "Still here"), own("5f2d9f0e-1c7b-4b43-8f0e-3b1f0a9c2d22", "Was deleted"));
        history::save(&pool, &Dictation { result: Some("Written again".into()), ..here.clone() }).await.unwrap();
        let file = dir.path().join("dictations.jsonl");
        let line = |dictation: &Dictation| serde_json::to_string(dictation).unwrap();
        std::fs::write(&file, format!("{}\n{}\n", line(&here), line(&gone))).unwrap();
        assert_eq!(bring(&pool, file, None).await.unwrap(), count(1, 1, 0, 0));
        assert_eq!(history::get(&pool, &here.id).await.unwrap().unwrap().result.as_deref(), Some("Written again"));
        let back = history::get(&pool, &gone.id).await.unwrap().unwrap();
        // The sentences are for playing, and nothing was written down here
        let expected = Dictation { created_at: back.created_at.clone(), voice_ms: 0, voice_model: None, segments: None, app_version: None, imported: true, ..gone };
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
        add("1764583200", &json!({ "rawResult": "um send it", "llmResult": "Send it.", "result": "um send it", "prompt": "Copied text: a password", "modeName": "Mes\u{200b}sage", "datetime": "2025-12-01T10:00:00Z", "duration": 1200 }).to_string());
        // Without a language model, and with a time that nobody can read
        add("1764583300", &json!({ "result": "Plain text", "llmResult": "", "datetime": 5, "segments": [{ "text": "Plain text" }] }).to_string());
        add("broken", "{");
        std::fs::create_dir_all(dir.path().join("recordings/empty")).unwrap();
        // The folder above works too
        assert_eq!(bring(&pool, dir.path().to_path_buf(), None).await.unwrap(), count(2, 0, 0, 1));
        assert_eq!(bring(&pool, dir.path().join("recordings"), None).await.unwrap(), count(0, 2, 0, 1));
        assert_eq!(bring(&pool, dir.path().join("recordings/1764583200"), None).await.unwrap(), count(0, 1, 0, 0));
        let all = history::list(&pool, "", 10, 0).await.unwrap();
        assert_eq!((all[0].raw_text.as_str(), all[0].created_at.as_str(), all[0].mode_name.as_str()), ("Plain text", "2025-12-01T10:01:40+00:00", MODE));
        assert_eq!((all[1].raw_text.as_str(), all[1].result.as_deref(), all[1].mode_name.as_str()), ("um send it", Some("Send it."), "Message"));
        assert!(all.iter().all(|dictation| dictation.prompt.is_none() && dictation.duration_ms == 0 && dictation.imported));
        // Nobody knows how long they took, so they would make the user faster
        assert_eq!(history::stats(&pool).await.unwrap(), history::Stats { words: 0, duration_ms: 0 });
        assert!(bring(&pool, dir.path().join("recordings/empty"), None).await.is_err());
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
        let own = time("2025-12-01T15:00:00", false).unwrap().to_rfc3339();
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
        assert_eq!(bring(&pool, file, None).await.unwrap(), count(4, 0, 0, 0));
        assert_eq!(history::stats(&pool).await.unwrap(), history::Stats { words: 2, duration_ms: 2000 });
        let report = history::report(&pool).await.unwrap();
        assert_eq!((report.days.len(), report.places.iter().map(|place| place.words).sum::<i64>()), (1, 2));
    }

    #[test]
    fn a_mark_for_a_picture_is_no_word() {
        let found = dictation(None, Utc::now(), Some("See [image 1] here"), None).unwrap();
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
        assert!(bring(&pool, dir.path().to_path_buf(), None).await.is_err());
    }

    #[tokio::test]
    async fn what_would_be_deleted_at_once_is_left_out() {
        let (pool, dir) = (pool().await, tempfile::tempdir().unwrap());
        let file = dir.path().join("old.jsonl");
        let recent = (Utc::now() - chrono::Duration::days(2)).to_rfc3339();
        let lines = [json!({ "time": "2020-01-01T00:00:00Z", "text": "Old" }), json!({ "time": recent, "text": "Recent" })];
        std::fs::write(&file, lines.map(|line| line.to_string()).join("\n")).unwrap();
        assert_eq!(bring(&pool, file, oldest_kept(Some(7))).await.unwrap(), count(1, 0, 1, 0));
    }

    #[test]
    fn a_time_without_a_zone_is_of_this_mac() {
        let naive = NaiveDateTime::parse_from_str("2026-06-01 09:30:00", "%Y-%m-%d %H:%M:%S").unwrap();
        let expected = Some(naive.and_local_timezone(Local).unwrap().with_timezone(&Utc));
        for text in ["2026-06-01T09:30:00", "2026-06-01 09:30:00", "2026-06-01T09:30:00.000", "2026-06-01 09:30"] {
            assert_eq!(time(text, false), expected, "{text}");
            assert_eq!(time(text, true), Some(naive.and_utc()), "{text}");
        }
        for text in ["2026-06-01T09:30:00Z", "2026-06-01 11:30:00.000 +02:00", "2026-06-01 09:30:00+0000", "2026-06-01T11:30:00.000+0200", "2026-06-01 09:30:00 UTC", "1780306200", "1780306200000", "1780306200.0"] {
            assert_eq!(time(text, false), Some(naive.and_utc()), "{text}");
        }
        // A day alone is one. The number of a row is not, and nobody knows which of two is the month.
        assert!(time("2026-06-01", false).is_some());
        for text in ["yesterday", "", "7", "20260601", "nan", "inf", "06/01/2026 09:30", "09:30"] {
            assert_eq!(time(text, false), None, "{text}");
        }
    }

    /// What is understood of a file with this content
    async fn understood(name: &str, content: &str) -> Result<Found> {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(name);
        std::fs::write(&file, content).unwrap();
        read(file).await
    }

    fn told(found: &Found) -> Vec<(&str, &str)> {
        found.columns.iter().map(|column| (column.part, column.name.as_str())).collect()
    }

    #[tokio::test]
    async fn the_columns_of_a_table_are_found_by_their_names() {
        let table = "\u{feff}Row;Raw Text;Formatted Text;Created At;App;Duration\r\n\
                     1;\"um, hello; \"\"you\"\"\";\"Hello,\r\n\"\"you\"\".\";2026-11-02 10:00:00 +01:00;Mail;2.5\r\n\
                     2;;Only one text;2026-11-03T10:00:00Z;;3\r\n;;;;;\r\n3;;No time;;;1\r\n";
        let found = understood("old.csv", table).await.unwrap();
        assert_eq!(told(&found), [("text", "Formatted Text"), ("spoken", "Raw Text"), ("time", "Created At"), ("program", "App"), ("length", "Duration")]);
        let [Some(first), Some(second), None] = found.dictations.as_slice() else { panic!("{found:?}") };
        assert_eq!((first.raw_text.as_str(), first.result.as_deref()), ("um, hello; \"you\"", Some("Hello,\n\"you\".")));
        assert_eq!((first.created_at.as_str(), first.app_name.as_deref(), first.app_id.as_deref(), first.duration_ms), ("2026-11-02T09:00:00+00:00", Some("Mail"), None, 2500));
        assert_eq!((second.raw_text.as_str(), second.result.as_ref(), second.app_name.as_ref()), ("Only one text", None, None));

        // The same with tabs, and in the lists that JSON can have
        let list = json!([{ "createdAt": 1_780_306_200_000_i64, "transcript": "Hello there", "duration": 1500 }]);
        for (name, content) in [
            ("old.tsv", "Date\tTime\tTranscript\tDuration (ms)\n2026-06-01\t09:30:00Z\tHello there\t1500".to_string()),
            ("old.json", serde_json::to_string_pretty(&list).unwrap()),
            ("old.json", json!({ "version": 1, "history": list }).to_string()),
            // One of Superwhisper, chosen as a file
            ("meta.json", json!({ "datetime": "2026-06-01T09:30:00Z", "llmResult": "Hello there", "result": "hello there", "duration": 1500 }).to_string()),
            // A single one, whose list is only a part of it
            ("old.jsonl", json!({ "time": "2026-06-01T09:30:00Z", "text": "Hello there", "duration_ms": 1500, "segments": [{ "text": "Hello" }, { "text": "there" }] }).to_string()),
        ] {
            let found = understood(name, &content).await.unwrap();
            let one = found.dictations[0].as_ref().unwrap();
            assert_eq!((one.raw_text.as_str(), one.created_at.as_str(), one.duration_ms, found.dictations.len()), ("Hello there", "2026-06-01T09:30:00+00:00", 1500, 1), "{content}");
        }
    }

    #[tokio::test]
    async fn a_file_without_names_is_not_guessed() {
        for content in ["hello,2026-06-01T09:30:00Z\nyou,2026-06-01T09:30:00Z", "text\nhello", "time,note\n2026-06-01,hello", "[1, 2]", "{}", "", "\"text,time\nhello"] {
            let error = understood("old.csv", content).await.unwrap_err().to_string();
            assert!(error.contains("no dictations"), "{content}: {error}");
        }
    }

    #[tokio::test]
    async fn a_file_can_be_too_large() {
        let error = understood("old.csv", &format!("text,time\n{}", "a,1\n".repeat(rows::MOST + 1))).await.unwrap_err().to_string();
        assert!(error.contains("more than 200000"), "{error}");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("old.csv");
        // It has a size, but takes no place
        std::fs::File::create(&file).unwrap().set_len(rows::LARGEST + 1).unwrap();
        assert!(read(file).await.unwrap_err().to_string().contains("too large"));
        // Small, but every one of its empty fields would need memory
        let error = understood("old.csv", &format!("text,time\n{}", ",".repeat(50 * rows::MOST + 1))).await.unwrap_err().to_string();
        assert!(error.contains("too large"), "{error}");
    }

    #[tokio::test]
    async fn the_unit_of_a_length_is_told_by_the_texts() {
        let lengths = |lines: &[(&str, &str)]| {
            let rows: Vec<String> = lines.iter().map(|(text, length)| format!("{text},2026-06-01T09:30:00Z,{length}")).collect();
            let content = format!("text,time,duration\n{}", rows.join("\n"));
            async move { understood("old.csv", &content).await.unwrap().dictations.iter().map(|one| one.as_ref().unwrap().duration_ms).collect::<Vec<_>>() }
        };
        assert_eq!(lengths(&[("one two three four", "2"), ("one two", "0.8"), ("one", "600")]).await, [2000, 800, 600_000]);
        assert_eq!(lengths(&[("one two three four", "2000"), ("one two", "800")]).await, [2000, 800]);
        // In minutes, or something else
        assert_eq!(lengths(&[("one two three four", "0.03"), ("one two", "0.01")]).await, [0, 0]);
        assert_eq!(lengths(&[("one two", "1:05"), ("one two", "0:01:05")]).await, [65_000, 65_000]);
    }

    /// The answer of https://aquavoice.com/docs/api to `GET /sessions?expand=transcript`
    #[tokio::test]
    async fn the_history_of_aqua_voice_is_read() {
        let session = json!({
            "object": "session", "id": "ses_00000000000000000000000000000001", "created_at": "2026-08-11T17:03:00Z", "updated_at": "2026-08-12T17:03:00Z",
            "status": "stopped", "title": "See you", "app": "Zoom", "duration_seconds": 1.5, "word_count": 3, "preview": "See you",
            "transcript": { "object": "transcript", "final_text": "See you there.", "raw_text": "um see you there" },
        });
        let found = understood("aqua.json", &json!({ "object": "list", "data": [session], "has_more": false, "next_cursor": null }).to_string()).await.unwrap();
        assert_eq!(told(&found)[..2], [("text", "transcript.final_text"), ("spoken", "transcript.raw_text")]);
        let one = found.dictations[0].as_ref().unwrap();
        assert_eq!((one.raw_text.as_str(), one.result.as_deref(), one.app_name.as_deref()), ("um see you there", Some("See you there."), Some("Zoom")));
        assert_eq!((one.created_at.as_str(), one.duration_ms), ("2026-08-11T17:03:00+00:00", 1500));
    }

    /// As the tools that `rows::read_flow` names describe it. `more` are further columns.
    async fn flow(path: &Path, more: &str) -> SqlitePool {
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(path).create_if_missing(true).journal_mode(sqlx::sqlite::SqliteJournalMode::Wal);
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
        let table = format!(
            "CREATE TABLE History (transcriptEntityId VARCHAR(36) PRIMARY KEY, asrText TEXT, formattedText TEXT, timestamp DATETIME, app VARCHAR(255),
             duration FLOAT, detectedLanguage TEXT, isArchived TINYINT(1), status VARCHAR(255), audio BLOB{more})"
        );
        sqlx::raw_sql(&table).execute(&pool).await.unwrap();
        pool
    }

    #[tokio::test]
    async fn the_database_of_wispr_flow_is_read_from_a_copy() {
        let (pool, dir) = (pool().await, tempfile::tempdir().unwrap());
        let file = dir.path().join("flow.sqlite");
        let theirs = flow(&file, ", \"a \"\"new\"\" column\" TEXT").await;
        let ids: Vec<String> = (1..=6).map(|number| format!("00000000-0000-4000-8000-{number:012}")).collect();
        let add = format!(
            "INSERT INTO History VALUES
             ('{}', 'um hello there', 'Hello there.', '2026-09-20 08:00:00.000 +00:00', 'org.example.editor', 1.5, 'en', 0, 'formatted', X'0102', 'x'),
             ('{}', 'only raw', '', '2026-09-21 09:30:00', NULL, 1.0, 'ru', NULL, 'raw_transcript', NULL, NULL),
             ('{}', NULL, 'Put away', '2026-09-22 10:00:00.000 +00:00', NULL, 1.0, 'en', 1, 'formatted', NULL, NULL),
             ('{}', NULL, 'Not wanted', '2026-09-22 10:00:00.000 +00:00', NULL, 1.0, 'en', 0, 'dismissed', NULL, NULL),
             ('{}', '', NULL, '2026-09-22 10:00:00.000 +00:00', NULL, 0, NULL, 0, 'empty', NULL, NULL),
             ('{}', X'FF', 'No time', 'soon', NULL, 'long', NULL, 0, NULL, NULL, NULL)",
            ids[0], ids[1], ids[2], ids[3], ids[4], ids[5]
        );
        sqlx::raw_sql(&add).execute(&theirs).await.unwrap();
        // It is still running, and has not yet written this into the file itself
        let files = || {
            let mut files: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|file| file.unwrap().path()).map(|path| (path.clone(), std::fs::read(path).unwrap())).collect();
            files.sort();
            files
        };
        let before = files();
        assert!(before.iter().any(|(path, content)| path.to_string_lossy().ends_with("-wal") && !content.is_empty()));
        let found = read(file.clone()).await.unwrap();
        assert!(files() == before, "its folder has changed");
        assert_eq!(told(&found), [("text", "formattedText"), ("spoken", "asrText"), ("time", "timestamp"), ("program", "app"), ("length", "duration")]);
        assert_eq!(import(&pool, &found, None).await.unwrap(), count(2, 0, 0, 2));
        let all = history::list(&pool, "", 10, 0).await.unwrap();
        assert_eq!((all[1].id.as_str(), all[1].raw_text.as_str(), all[1].result.as_deref(), all[1].duration_ms), (ids[0].as_str(), "um hello there", Some("Hello there."), 1500));
        let error = rows::read_flow(file.clone(), 600).await.err().unwrap().to_string();
        assert!(error.contains("too large") && rows::read_flow(file.clone(), 6000).await.is_ok(), "{error}");
        // Without a zone it is in UTC there
        assert_eq!((all[0].raw_text.as_str(), all[0].created_at.as_str()), ("only raw", "2026-09-21T09:30:00+00:00"));
        assert_eq!((all[1].app_id.as_deref(), all[1].app_name.as_deref()), (Some("org.example.editor"), Some("org.example.editor")));
        assert_eq!(bring(&pool, file, None).await.unwrap(), count(0, 2, 0, 2));
    }

    #[tokio::test]
    async fn another_database_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let empty = dir.path().join("empty.sqlite");
        flow(&empty, "").await.close().await;
        let other = dir.path().join("other.sqlite");
        let pool = SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&other).create_if_missing(true)).await.unwrap();
        // A view could do more than a table
        sqlx::raw_sql("CREATE TABLE Notes (text TEXT, time TEXT); INSERT INTO Notes VALUES ('A note', '2026-06-01'); CREATE VIEW History AS SELECT * FROM Notes").execute(&pool).await.unwrap();
        pool.close().await;
        let broken = dir.path().join("broken.sqlite");
        std::fs::write(&broken, "SQLite format 3\0 and nothing more").unwrap();
        for file in [empty, other, broken] {
            assert!(read(file.clone()).await.is_err(), "{file:?}");
        }
    }

    #[test]
    fn a_program_gets_its_name() {
        let row = |app: &str| json!({ "text": "Yes", "time": "2026-06-01T09:30:00Z", "app": app }).as_object().unwrap().clone();
        let mut found = understand(Rows { rows: vec![Some(row("com.example.notes")), Some(row("com.example.gone")), Some(row("My Notes"))], is_utc: false }).unwrap();
        name_programs(&mut found, &HashMap::from([("com.example.notes".to_string(), "Notes".to_string())]));
        let programs: Vec<_> = found.dictations.iter().flatten().map(|one| (one.app_id.as_deref(), one.app_name.as_deref().unwrap())).collect();
        assert_eq!(programs, [(Some("com.example.notes"), "Notes"), (Some("com.example.gone"), "com.example.gone"), (None, "My Notes")]);
        // A sound that was written down has its own name there, and is no program
        let mut own = row("talk.mp3");
        own.insert("app_id".into(), Value::Null);
        let found = understand(Rows { rows: vec![Some(own)], is_utc: false }).unwrap();
        assert_eq!(found.dictations[0].as_ref().unwrap().app_id, None);
    }

    #[tokio::test]
    async fn nothing_is_hidden_in_an_imported_text() {
        let line = json!({ "time": "2026-06-01T09:30:00Z", "text": "Yes\u{200b}\u{202e} \u{1b}[31mdone 👩‍💻\nmore", "raw_text": "\u{200b}", "program": "No\u{202e}tes\n2", "mode": "m".repeat(500), "app_id": "../x y" });
        let long = json!({ "time": "2026-06-01T09:30:00Z", "text": "a".repeat(rows::LONGEST + 1) });
        let found = understood("old.jsonl", &format!("{line}\n{long}")).await.unwrap();
        let [Some(one), None] = found.dictations.as_slice() else { panic!("{found:?}") };
        assert_eq!((one.result.as_deref(), one.raw_text.as_str()), (None, "Yes [31mdone 👩‍💻\nmore"));
        assert_eq!((one.app_name.as_deref(), one.app_id.as_deref(), one.mode_name.len()), (Some("Notes 2"), None, LONGEST_NAME));
    }

    #[tokio::test]
    async fn the_user_sees_what_would_come() {
        let pool = pool().await;
        let day = |days: i64| (Utc::now() - chrono::Duration::days(days)).to_rfc3339();
        let line = |days: i64, text: &str| json!({ "when": 1, "time": day(days), "text": text }).to_string();
        let content = [line(3, "Third"), line(1, "First\nof all"), line(1, "First\nof all"), line(2, "Known"), line(90, "Old"), "{".into()].join("\n");
        let found = understood("old.jsonl", &content).await.unwrap();
        let known = found.dictations[3].as_ref().unwrap();
        history::add(&pool, known).await.unwrap();
        let seen = preview(&pool, &found, oldest_kept(Some(30))).await.unwrap();
        // Two are the same
        assert_eq!(seen.count, count(2, 2, 1, 1));
        assert_eq!((&seen.first, &seen.last), (&Some(found.dictations[0].as_ref().unwrap().created_at.clone()), &Some(found.dictations[1].as_ref().unwrap().created_at.clone())));
        assert_eq!((seen.example.as_deref(), seen.columns.len()), (Some("First of all"), 2));
        assert_eq!(history::list(&pool, "", 10, 0).await.unwrap().len(), 1, "only looked at");
        assert_eq!(import(&pool, &found, oldest_kept(Some(30))).await.unwrap(), seen.count);
        let nothing = preview(&pool, &found, oldest_kept(Some(30))).await.unwrap();
        assert_eq!((nothing.count.added, nothing.first, nothing.example), (0, None, None));
    }
}
