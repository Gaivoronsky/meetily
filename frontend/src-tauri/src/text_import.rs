//! Meetings from other programs, as text: transcripts of Otter, Granola, Zoom and others, subtitles, and our own files.
//! There is no sound, so only times and speakers that are written in the file are known.

use crate::database::repositories::person::PeopleRepository;
use crate::database::repositories::speaker::SpeakersRepository;
use crate::state::AppState;
use anyhow::{bail, Context, Result};
use regex::Regex;
use serde::Serialize;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;
use tauri::{command, AppHandle, Runtime, State};

const LARGEST: u64 = 20 * 1024 * 1024;
const KINDS: [&str; 5] = ["txt", "md", "srt", "vtt", "text"];

#[derive(Debug, Default, Clone, PartialEq)]
struct Line {
    start: Option<f64>,
    end: Option<f64>,
    speaker: Option<String>,
    text: String,
}

const TIME: &str = r"(?:\d{1,3}:)?\d{1,3}:\d{2}(?:[.,]\d{1,3})?";
/// "00:00:01,000 --> 00:00:04,000"
static CUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"^({TIME})\s+-->\s+({TIME})")).unwrap());
/// "[00:12] Anna: text"
static TIMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"^[\[(]?({TIME})[\])]?\s*[-–]?\s*(\S.*)$")).unwrap());
/// "Anna  0:12", and the text in the next lines
static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"^(\p{{L}}[^:]{{0,39}}?)\s+[\[(]?({TIME})[\])]?$")).unwrap());
/// "Anna: text"
static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\p{L}[^:.!?]{0,39}):\s+(\S.*)$").unwrap());
/// "<v Anna>text</v>" of WebVTT
static VOICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^<v(?:\.[\w.]+)?\s+([^>]+)>").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"</?[a-z][^>]*>").unwrap());

fn seconds(time: &str) -> f64 {
    time.replace(',', ".").split(':').fold(0.0, |sum, part| sum * 60.0 + part.parse::<f64>().unwrap_or(0.0))
}

/// The title, if the text has one, and what was said
fn parse(text: &str) -> (Option<String>, Vec<Line>) {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let title = text.lines().find_map(|line| line.strip_prefix("# ")).map(|title| title.trim().to_string()).filter(|title| !title.is_empty());
    // Our own files have a summary before it
    let body = text.split_once("\n## Transcript\n").map_or(text.as_str(), |(_, rest)| rest.split("\n## ").next().unwrap_or(rest));
    let rows: Vec<String> = body.lines().map(|line| line.trim().replace("**", "")).collect();

    // A single "Note: ..." is no speaker
    let mut names: HashMap<&str, usize> = HashMap::new();
    for row in &rows {
        let rest = TIMED.captures(row).map_or(row.as_str(), |found| found.get(2).unwrap().as_str());
        if let Some(found) = NAMED.captures(rest) {
            *names.entry(found.get(1).unwrap().as_str()).or_default() += 1;
        }
    }
    let split = |text: &str| -> (Option<String>, String) {
        if let Some(voice) = VOICE.captures(text) {
            return (Some(voice[1].trim().to_string()), TAG.replace_all(&text[voice[0].len()..], "").trim().to_string());
        }
        let text = TAG.replace_all(text, "").trim().to_string();
        match NAMED.captures(&text) {
            Some(found) if names.get(&found[1]).is_some_and(|count| *count > 1) => (Some(found[1].trim().to_string()), found[2].to_string()),
            _ => (None, text),
        }
    };

    let mut lines: Vec<Line> = Vec::new();
    // The next rows belong to the last line
    let mut is_open = false;
    for (index, row) in rows.iter().enumerate() {
        let next = rows.get(index + 1).map_or("", String::as_str);
        if row.is_empty() {
            is_open = false;
        } else if row.starts_with('#') || row.starts_with("WEBVTT") || row.starts_with("NOTE ") || row.chars().all(|c| c.is_ascii_digit()) && CUE.is_match(next) {
        } else if let Some(cue) = CUE.captures(row) {
            lines.push(Line { start: Some(seconds(&cue[1])), end: Some(seconds(&cue[2])), ..Default::default() });
            is_open = true;
        } else if let Some(header) = HEADER.captures(row).filter(|_| !next.is_empty()) {
            lines.push(Line { start: Some(seconds(&header[2])), speaker: Some(header[1].trim().to_string()), ..Default::default() });
            is_open = true;
        } else if let Some(timed) = TIMED.captures(row) {
            let (speaker, text) = split(&timed[2]);
            lines.push(Line { start: Some(seconds(&timed[1])), speaker, text, ..Default::default() });
            is_open = true;
        } else {
            let (speaker, text) = split(row);
            match lines.last_mut().filter(|last| is_open && (speaker.is_none() || last.text.is_empty())) {
                Some(last) => {
                    last.speaker = last.speaker.take().or(speaker);
                    last.text = format!("{} {text}", last.text).trim().to_string();
                }
                None => {
                    // A new speaker in the same subtitle has its time too
                    let (start, end) = lines.last().filter(|_| is_open).map_or((None, None), |last| (last.start, last.end));
                    lines.push(Line { start, end, speaker, text });
                }
            }
        }
    }
    lines.retain(|line| !line.text.is_empty());
    for index in 1..lines.len() {
        let next = lines[index].start;
        let line = &mut lines[index - 1];
        line.end = line.end.or(next.filter(|next| Some(*next) >= line.start));
    }
    if let Some(last) = lines.last_mut() {
        last.end = last.end.or(last.start);
    }
    (title, lines)
}

#[derive(Debug, Serialize)]
pub struct Imported {
    id: String,
    title: String,
    lines: usize,
}

async fn save(pool: &SqlitePool, title: &str, time: chrono::DateTime<chrono::Utc>, lines: &[Line]) -> Result<Imported> {
    let id = format!("meeting-{}", uuid::Uuid::new_v4());
    let mut transaction = pool.begin().await?;
    sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, ?, ?, ?)")
        .bind(&id).bind(title).bind(time).bind(chrono::Utc::now()).execute(&mut *transaction).await?;
    let mut keys: Vec<&str> = Vec::new();
    for line in lines {
        let speaker = line.speaker.as_deref().map(|name| {
            let index = keys.iter().position(|known| *known == name).unwrap_or_else(|| {
                keys.push(name);
                keys.len() - 1
            });
            format!("spk_{index}")
        });
        sqlx::query(
            "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, ?, ?, '', ?, ?, ?, ?)",
        )
        .bind(format!("transcript-{}", uuid::Uuid::new_v4())).bind(&id).bind(&line.text).bind(line.start).bind(line.end)
        .bind(line.start.zip(line.end).map(|(start, end)| end - start)).bind(speaker).execute(&mut *transaction).await?;
    }
    for (index, name) in keys.iter().enumerate().filter(|(index, name)| **name != format!("Speaker {}", index + 1)) {
        let person = PeopleRepository::find_or_add(&mut transaction, name).await?;
        SpeakersRepository::add_name(&mut transaction, &id, &format!("spk_{index}"), name, person.as_deref()).await?;
    }
    transaction.commit().await?;
    Ok(Imported { id, title: title.to_string(), lines: lines.len() })
}

async fn import(pool: &SqlitePool, path: &Path) -> Result<Imported> {
    let about = tokio::fs::metadata(path).await?;
    if about.len() > LARGEST {
        bail!("The file is too large for a transcript");
    }
    let bytes = tokio::fs::read(path).await?;
    let text = String::from_utf8(bytes).ok().context("The file is not a text in UTF-8")?;
    let (title, lines) = parse(&text);
    if lines.is_empty() {
        bail!("There is no text in the file");
    }
    let name = path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    // Nothing else tells when the meeting was
    let time = about.modified().map_or_else(|_| chrono::Utc::now(), Into::into);
    save(pool, &title.unwrap_or(name), time, &lines).await
}

/// Asks for a file. Nothing, if the user has changed their mind.
#[command]
pub async fn import_text_meeting<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>) -> Result<Option<Imported>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (sender, chosen) = tokio::sync::oneshot::channel();
    app.dialog().file().add_filter("Transcripts", &KINDS).pick_file(move |path| {
        let _ = sender.send(path);
    });
    let Some(path) = chosen.await.ok().flatten() else { return Ok(None) };
    let path = path.into_path().map_err(|e| e.to_string())?;
    import(state.db_manager.pool(), &path).await.map(Some).map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start: Option<f64>, end: Option<f64>, speaker: Option<&str>, text: &str) -> Line {
        Line { start, end, speaker: speaker.map(str::to_string), text: text.to_string() }
    }

    #[test]
    fn subtitles_have_times() {
        let srt = "1\r\n00:00:01,500 --> 00:00:04,000\r\nGood morning,\r\neveryone.\r\n\r\n2\r\n00:01:05,000 --> 00:01:06,000\r\n2026\r\n";
        assert_eq!(parse(srt).1, [line(Some(1.5), Some(4.0), None, "Good morning, everyone."), line(Some(65.0), Some(66.0), None, "2026")]);
        let vtt = "WEBVTT\n\nNOTE made by a program\n\nfirst\n00:01.000 --> 00:02.000 align:start\n<v Anna Petrova>Hello <i>there</i></v>\n\n00:02.000 --> 00:03.000\nBoris: Yes.\n\n00:03.000 --> 00:04.000\nBoris: No.\n";
        let lines = parse(vtt).1;
        assert_eq!(lines[1..], [
            line(Some(1.0), Some(2.0), Some("Anna Petrova"), "Hello there"), line(Some(2.0), Some(3.0), Some("Boris"), "Yes."), line(Some(3.0), Some(4.0), Some("Boris"), "No."),
        ]);
    }

    #[test]
    fn names_can_stand_above_the_text() {
        let text = "Anna Petrova  0:03\nGood morning.\nWho starts?\n\nBoris  1:02:03\nMe.\n";
        assert_eq!(parse(text).1, [line(Some(3.0), Some(3723.0), Some("Anna Petrova"), "Good morning. Who starts?"), line(Some(3723.0), Some(3723.0), Some("Boris"), "Me.")]);
    }

    #[test]
    fn a_text_without_times_has_none() {
        let text = "Me: Shall we start?\nThem: Yes. One thing: the budget.\nMe: Go on.\n\nNote: this is no speaker\n\nThem: Done.";
        let lines = parse(text).1;
        assert_eq!(lines[0], line(None, None, Some("Me"), "Shall we start?"));
        assert_eq!(lines[1], line(None, None, Some("Them"), "Yes. One thing: the budget."));
        assert_eq!(lines[3], line(None, None, None, "Note: this is no speaker"));
        assert_eq!(lines.len(), 5);
    }

    #[test]
    fn our_own_file_comes_back() {
        let text = "# Plan\n\nDecember 28, 2026\n\n## Summary\n\n# Plan\n\nBudget: more\n\n## Transcript\n\n[00:11] Sarah: One\n\n[00:28] Sarah: Two\n\n[1:00:00] Speaker 2: Three\n\n[60:05] Speaker 2: Four\n";
        let (title, lines) = parse(text);
        assert_eq!(title.as_deref(), Some("Plan"));
        assert_eq!(lines, [
            line(Some(11.0), Some(28.0), Some("Sarah"), "One"), line(Some(28.0), Some(3600.0), Some("Sarah"), "Two"),
            line(Some(3600.0), Some(3605.0), Some("Speaker 2"), "Three"), line(Some(3605.0), Some(3605.0), Some("Speaker 2"), "Four"),
        ]);
    }

    #[tokio::test]
    async fn a_file_becomes_a_meeting() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Weekly call.txt");
        std::fs::write(&file, "Speaker 1: One\nAnna: Two\nSpeaker 1: Three\nAnna: Four\n").unwrap();
        let imported = import(&pool, &file).await.unwrap();
        assert_eq!((imported.title.as_str(), imported.lines), ("Weekly call", 4));
        let lines: Vec<(String, Option<f64>, String, Option<String>)> = sqlx::query_as(
            "SELECT t.transcript, t.audio_start_time, t.speaker, s.display_name FROM transcripts t
             LEFT JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker ORDER BY t.audio_start_time, t.rowid",
        ).fetch_all(&pool).await.unwrap();
        assert_eq!(lines[0], ("One".into(), None, "spk_0".into(), None));
        assert_eq!(lines[3], ("Four".into(), None, "spk_1".into(), Some("Anna".into())));
        // "Speaker 1" is nobody
        let people = || sqlx::query_scalar::<_, String>("SELECT name FROM people").fetch_all(&pool);
        assert_eq!(people().await.unwrap(), ["Anna"]);
        // The next file has the same person, and the two sides of a call, who are nobody
        std::fs::write(&file, "Me: One\nanna: Two\nThem: Three\nMe: Four\nanna: Five\nThem: Six\n").unwrap();
        let next = import(&pool, &file).await.unwrap();
        assert_eq!(people().await.unwrap(), ["Anna"]);
        let speakers = SpeakersRepository::list(&pool, &next.id).await.unwrap();
        let first = SpeakersRepository::list(&pool, &imported.id).await.unwrap();
        assert!(first[1].person_id.is_some());
        let known: Vec<_> = speakers.iter().map(|speaker| (speaker.name.as_deref(), &speaker.person_id)).collect();
        assert_eq!(known, [(Some("Me"), &None), (Some("Anna"), &first[1].person_id), (Some("Them"), &None)]);
        std::fs::write(&file, "\n\n").unwrap();
        assert!(import(&pool, &file).await.is_err());
        std::fs::write(&file, [0xff, 0xfe, 0x00]).unwrap();
        assert!(import(&pool, &file).await.is_err());
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM meetings").fetch_one(&pool).await.unwrap();
        assert_eq!(count, 2);
    }
}
