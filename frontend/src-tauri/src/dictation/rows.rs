//! The rows of a file from another program, by the names of their columns: JSON, a table as CSV, or the database of
//! Wispr Flow. Nobody knows who has written the file, so it has limits, and no path in it is followed. What the rows
//! mean for a dictation is in import.rs.

use anyhow::{bail, Context, Result};
use futures_util::TryStreamExt;
use serde_json::{Map, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{ConnectOptions, Connection, Row as _};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const LARGEST: u64 = 256 * 1024 * 1024;
/// It also has the sound of the last dictations
const LARGEST_DATABASE: u64 = 8 * 1024 * 1024 * 1024;
/// More than anybody dictates in ten years
pub const MOST: usize = 200_000;
/// Fields of a text file. They need more memory than the file itself, also if they are all empty.
const MOST_FIELDS: usize = 50 * MOST;
/// Nobody calls a column so. A name is there again in every row, so a long one would fill the memory.
const LONGEST_NAME: usize = 100;
/// What all rows together may take in the memory, with their names
const MOST_MEMORY: usize = 1024 * 1024 * 1024;
/// Letters of one text. Meetily also writes down files, but nobody speaks so much in ten hours.
pub const LONGEST: usize = 1_000_000;
const TOO_LARGE: &str = "The file is too large";

pub type Row = Map<String, Value>;

pub struct Rows {
    /// `None` for one that is not readable
    pub rows: Vec<Option<Row>>,
    /// What a time without a zone means. Otherwise it is of this Mac.
    pub is_utc: bool,
}

// The names of columns as `plain` writes them. The first one that is in the file and has something in it counts.

/// What was inserted. The names of a finished text go before those that can also be the spoken one.
pub const TEXT: &[&str] = &[
    "llmresult", "formattedtext", "finaltext", "transcriptfinaltext", "enhancedtext", "enhancedtranscript", "cleanedtext", "cleantext", "processedtext", "polishedtext",
    "correctedtext", "formattedtranscript", "finaltranscript", "text", "result", "output", "content", "transcript", "transcription", "transcripttext",
    "transcribedtext", "dictation", "dictatedtext",
];
/// The words before a language model has changed them
pub const SPOKEN: &[&str] = &[
    "rawtext", "transcriptrawtext", "asrtext", "rawtranscript", "rawtranscription", "rawresult", "raw", "originaltext", "originaltranscript", "original", "spokentext",
    "spoken", "text", "transcript", "transcription",
];
pub const TIME: &[&str] = &[
    "time", "timestamp", "createdat", "created", "datetime", "dateandtime", "startedat", "starttime", "started", "recordedat", "dictatedat", "creationdate", "date",
];
pub const PROGRAM: &[&str] = &["program", "appname", "app", "application", "applicationname", "programname"];
pub const PROGRAM_ID: &[&str] = &["appid", "bundleid", "appbundleid", "bundleidentifier"];
pub const MODE: &[&str] = &["mode", "modename"];
pub const ID: &[&str] = &["id", "uuid", "transcriptentityid"];
pub const SECONDS: &[&str] = &["seconds", "durationseconds", "durationsec", "durations", "durationinseconds", "audiodurationseconds"];
pub const MILLISECONDS: &[&str] = &["durationms", "durationmilliseconds", "durationinmilliseconds", "milliseconds", "audiodurationms"];
/// In a unit that the name does not tell
pub const LENGTH: &[&str] = &["duration", "audioduration", "recordingduration"];

/// Counts what the rows take. The size of the file does not tell it: an empty field needs memory too.
struct Room(usize);

impl Room {
    /// Adds a field, if its name can be one of a column
    fn put(&mut self, row: &mut Row, name: String, value: Value) -> Result<()> {
        /// Of a field in the map, about
        const PLACE: usize = 64;
        if name.len() > LONGEST_NAME {
            return Ok(());
        }
        let size = name.len() + value.as_str().map_or(0, str::len) + PLACE;
        self.0 = self.0.checked_sub(size).context(TOO_LARGE)?;
        row.insert(name, value);
        Ok(())
    }
}

/// "Created at", "createdAt" and "created_at" are the same.
pub fn plain(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Neither a link nor a folder
fn size(path: &Path) -> Result<u64> {
    let about = std::fs::symlink_metadata(path)?;
    if !about.is_file() {
        bail!("This is not a file");
    }
    Ok(about.len())
}

pub fn read_text(path: &Path) -> Result<String> {
    if size(path)? > LARGEST {
        bail!(TOO_LARGE);
    }
    let text = String::from_utf8(std::fs::read(path)?).ok().context("The file is not a text in UTF-8")?;
    if text.matches(['\n', ',', ';', '\t', '{', '[']).count() > MOST_FIELDS {
        bail!(TOO_LARGE);
    }
    Ok(text)
}

pub async fn read(path: PathBuf) -> Result<Rows> {
    let is_flow = is_database(&path)?;
    let rows = if is_flow { read_flow(path, MOST_MEMORY as u64).await? } else { tokio::task::spawn_blocking(move || rows_of(&read_text(&path)?, MOST_MEMORY)).await?? };
    if rows.len() > MOST {
        bail!("There are more than {MOST} dictations in it");
    }
    Ok(Rows { rows, is_utc: is_flow })
}

/// `memory`: see `MOST_MEMORY`
fn rows_of(text: &str, memory: usize) -> Result<Vec<Option<Row>>> {
    let room = &mut Room(memory);
    let text = text.trim_start_matches('\u{feff}').trim();
    if !text.starts_with(['{', '[']) {
        return table(text, room);
    }
    // One more than there may be, so that `read` notices it
    match serde_json::from_str(text) {
        Ok(Value::Array(list)) => list.into_iter().take(MOST + 1).map(|value| row(value, room)).collect(),
        Ok(Value::Object(mut whole)) => match list_in(&whole).and_then(|name| whole.remove(&name)) {
            Some(Value::Array(list)) => list.into_iter().take(MOST + 1).map(|value| row(value, room)).collect(),
            _ => Ok(vec![row(Value::Object(whole), room)?]),
        },
        _ => {
            let lines = text.lines().filter(|line| !line.trim().is_empty()).take(MOST + 1);
            lines.map(|line| serde_json::from_str(line).map_or(Ok(None), |value| row(value, room))).collect()
        }
    }
}

/// The name of the dictations in an answer such as `{"data": [...], "has_more": false}`. What has a time is one itself.
fn list_in(whole: &Row) -> Option<String> {
    if whole.keys().any(|name| TIME.contains(&plain(name).as_str())) {
        return None;
    }
    let lists = whole.iter().filter_map(|(name, value)| Some((name, value.as_array()?)));
    lists.filter(|(_, list)| list.iter().any(Value::is_object)).max_by_key(|(_, list)| list.len()).map(|(name, _)| name.clone())
}

/// With the fields of an object inside of it, such as `transcript.final_text`
fn row(value: Value, room: &mut Room) -> Result<Option<Row>> {
    let Value::Object(whole) = value else { return Ok(None) };
    let mut row = Row::new();
    for (name, value) in whole {
        match value {
            Value::Object(inner) if name.len() <= LONGEST_NAME => {
                inner.into_iter().try_for_each(|(field, value)| room.put(&mut row, format!("{name}.{field}"), value))?;
            }
            value => room.put(&mut row, name, value)?,
        }
    }
    Ok(Some(row))
}

/// The first line has the names of the columns.
fn table(text: &str, room: &mut Room) -> Result<Vec<Option<Row>>> {
    let text = text.replace("\r\n", "\n");
    let first = text.lines().next().unwrap_or_default();
    let separator = ['\t', ';', ','].into_iter().max_by_key(|separator| first.matches(*separator).count()).unwrap_or(',');
    let mut lines = fields(&text, separator).into_iter().filter(|line| line.iter().any(|field| !field.trim().is_empty()));
    let mut names = lines.next().unwrap_or_default();
    // A long one is not copied for every row, only to be left out there
    names.iter_mut().for_each(|name| *name = name.trim().chars().take(LONGEST_NAME + 1).collect());
    let mut row = |line: Vec<String>| {
        let mut row = Row::new();
        names.iter().zip(line).try_for_each(|(name, field)| room.put(&mut row, name.clone(), Value::String(field)))?;
        Ok(Some(row))
    };
    lines.take(MOST + 1).map(|line| row(line)).collect()
}

/// As in RFC 4180: a field in quotes can have separators, line breaks and doubled quotes in it.
/// https://www.rfc-editor.org/rfc/rfc4180
fn fields(text: &str, separator: char) -> Vec<Vec<String>> {
    let (mut lines, mut line, mut field) = (Vec::new(), Vec::new(), String::new());
    let mut is_quoted = false;
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '"' if is_quoted && letters.next_if_eq(&'"').is_some() => field.push('"'),
            '"' if is_quoted => is_quoted = false,
            _ if is_quoted => field.push(letter),
            '"' if field.trim().is_empty() => (field, is_quoted) = (String::new(), true),
            '\n' => {
                line.push(std::mem::take(&mut field));
                lines.push(std::mem::take(&mut line));
            }
            _ if letter == separator => line.push(std::mem::take(&mut field)),
            _ => field.push(letter),
        }
    }
    line.push(field);
    lines.push(line);
    lines
}

fn is_database(path: &Path) -> Result<bool> {
    // https://www.sqlite.org/fileformat.html#magic_header_string
    const MAGIC: &[u8] = b"SQLite format 3\0";
    size(path)?;
    let mut begin = Vec::new();
    std::fs::File::open(path)?.take(MAGIC.len() as u64).read_to_end(&mut begin)?;
    Ok(begin == MAGIC)
}

/// The database of Wispr Flow, `flow.sqlite`. Its maker does not document it. These tools read it, and tell the names of
/// the columns: https://github.com/pedramamini/WisprMCP and https://github.com/iamnikolie/wispr-cli
/// `largest` is for all rows together, because the sound makes the file itself large.
pub async fn read_flow(path: PathBuf, largest: u64) -> Result<Vec<Option<Row>>> {
    // Wispr Flow may be running, and even a look at its own file would write next to it
    let folder = tempfile::tempdir()?;
    let copy = folder.path().join("copy.sqlite");
    let to = copy.clone();
    tokio::task::spawn_blocking(move || copy_database(&path, &to)).await??;
    let options = SqliteConnectOptions::new().filename(&copy).read_only(true);
    // A foreign file can have views and functions in it: https://www.sqlite.org/security.html
    let mut db = options.pragma("trusted_schema", "OFF").pragma("query_only", "ON").disable_statement_logging().connect().await?;
    let read = read_history(&mut db, largest).await;
    let _ = db.close().await;
    read.map_err(|e| if e.is::<sqlx::Error>() { e.context("The database cannot be read. Quit Wispr Flow and try it again") } else { e })
}

fn copy_database(path: &Path, copy: &Path) -> Result<()> {
    let beside = |path: &Path| {
        let mut name = path.as_os_str().to_os_string();
        name.push("-wal");
        PathBuf::from(name)
    };
    if size(path)? > LARGEST_DATABASE {
        bail!(TOO_LARGE);
    }
    std::fs::copy(path, copy)?;
    // What was dictated last can still be there: https://www.sqlite.org/wal.html
    if size(&beside(path)).is_ok_and(|size| size <= LARGEST_DATABASE) {
        std::fs::copy(beside(path), beside(copy))?;
    }
    Ok(())
}

async fn read_history(db: &mut SqliteConnection, largest: u64) -> Result<Vec<Option<Row>>> {
    let has_history: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'History'").fetch_one(&mut *db).await?;
    if has_history == 0 {
        return Ok(Vec::new());
    }
    // The table can have other columns in every version. The sound and the pictures are never read.
    let names: Vec<String> = sqlx::query_scalar("SELECT name FROM pragma_table_info('History')").fetch_all(&mut *db).await?;
    let quoted = |name: &str| format!("\"{}\"", name.replace('"', "\"\""));
    let known = |name: &&String| name.len() <= LONGEST_NAME && [TEXT, SPOKEN, TIME, PROGRAM, ID, SECONDS, MILLISECONDS, LENGTH].iter().any(|names| names.contains(&plain(name).as_str()));
    let wanted: Vec<&String> = names.iter().filter(known).collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let columns: Vec<String> = wanted.iter().map(|name| format!("substr(CAST({} AS TEXT), 1, {})", quoted(name), LONGEST + 1)).collect();
    // What the user has put away there does not come back here
    let kept: Vec<String> = names.iter().filter_map(|name| match plain(name).as_str() {
        "isarchived" | "isdeleted" => Some(format!("COALESCE({}, 0) = 0", quoted(name))),
        "status" => Some(format!("COALESCE({}, '') <> 'dismissed'", quoted(name))),
        _ => None,
    }).chain(["1".to_string()]).collect();
    let query = format!("SELECT {} FROM History WHERE {} LIMIT {}", columns.join(", "), kept.join(" AND "), MOST + 1);
    let (mut rows, mut room) = (Vec::new(), Room(largest as usize));
    let mut found = sqlx::query(&query).fetch(db);
    while let Some(found) = found.try_next().await? {
        let mut row = Row::new();
        for (index, name) in wanted.iter().enumerate() {
            let text: Option<String> = found.try_get(index).ok().flatten();
            room.put(&mut row, name.to_string(), text.map_or(Value::Null, Value::String))?;
        }
        rows.push(Some(row));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_name_is_not_copied_for_every_row_until_the_memory_is_full() {
        let long = "n".repeat(LONGEST_NAME + 1);
        // Each of these files is small, and has its long name only once
        let table = format!("text,{long}\n{}", "a,b\n".repeat(1000));
        let nested = json!([{ "text": "a", long.as_str(): { "one": 1, "two": 2 } }]).to_string();
        for (content, count) in [(table, 1000), (nested, 1)] {
            let rows = rows_of(&content, 1000 * (4 + 1 + 64)).unwrap();
            assert_eq!(rows.len(), count);
            assert!(rows.iter().flatten().all(|row| row.len() == 1 && row["text"] == "a"), "{:?}", rows[0]);
        }
    }

    #[test]
    fn fields_without_a_text_count_too() {
        let table = format!("text,time\n{}", ",\na,\n".repeat(100));
        let list = format!("[{}]", vec![r#"{"text":null,"time":null}"#; 100].join(","));
        let lines = [r#"{"text":"","time":""}"#; 100].join("\n");
        for content in [table, list, lines] {
            assert!(rows_of(&content, 100 * 2 * 70).is_ok());
            assert!(rows_of(&content, 100 * 2 * 60).unwrap_err().to_string().contains("too large"));
        }
    }
}
