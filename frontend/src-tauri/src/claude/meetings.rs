//! Read-only access to the meetings for the MCP server.

use crate::database::repositories::speaker::{MeetingSpeaker, USER_NAME};
use crate::database::repositories::task::{State, Task, TaskPerson, TasksRepository};
use crate::summary::times::with_times_as;
use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::ConnectOptions;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

/// Lines of a meeting in the order they were said; the search relies on the same order.
pub const LINE_ORDER: &str = "t.audio_start_time, t.rowid";

pub struct Meeting {
    pub id: String,
    pub title: String,
    pub started: Option<DateTime<Local>>,
    pub seconds: f64,
    pub speakers: Vec<MeetingSpeaker>,
}

#[derive(sqlx::FromRow)]
pub struct Line {
    pub text: String,
    pub start: Option<f64>,
    pub speaker: Option<String>,
}

/// Days in local time, both included.
#[derive(Default, Clone, Copy)]
pub struct Period {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}

impl Period {
    pub fn parse(from: Option<&str>, to: Option<&str>) -> Result<Self> {
        let day = |value: Option<&str>| {
            value
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| {
                    NaiveDate::parse_from_str(value, "%Y-%m-%d")
                        .map_err(|_| anyhow!("\"{}\" is not a date like 2026-12-31", value))
                })
                .transpose()
        };
        Ok(Self { from: day(from)?, to: day(to)? })
    }

    pub fn contains(&self, time: Option<DateTime<Local>>) -> bool {
        if self.from.is_none() && self.to.is_none() {
            return true;
        }
        time.is_some_and(|time| {
            let day = time.date_naive();
            self.from.map_or(true, |from| day >= from) && self.to.map_or(true, |to| day <= to)
        })
    }
}

/// Opened for every request, so that the app can replace or close its database at any time.
/// Not opened with SQLite's read-only mode: that fails while the app is closed, because the
/// database uses a write-ahead log. `query_only` makes SQLite refuse every change instead.
pub async fn open(data_dir: &Path) -> Result<SqliteConnection> {
    crate::data_place::check(data_dir)?;
    let file = data_dir.join("meeting_minutes.sqlite");
    if !file.exists() {
        return Err(anyhow!("There are no meetings in Tandem yet."));
    }
    SqliteConnectOptions::new()
        .filename(file)
        .create_if_missing(false)
        .busy_timeout(Duration::from_secs(5))
        .pragma("query_only", "ON")
        .connect()
        .await
        .context("Could not open the Tandem database")
}

/// The database has times in two forms.
pub(crate) fn parse_time(value: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(value)
        .map(|time| time.with_timezone(&Local))
        .or_else(|_| {
            NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S%.f")
                .map(|time| time.and_utc().with_timezone(&Local))
        })
        .ok()
}

/// Meetings of a period, newest first.
pub async fn list(connection: &mut SqliteConnection, period: Period) -> Result<Vec<Meeting>> {
    let rows: Vec<(String, String, String, f64)> = sqlx::query_as(
        "SELECT m.id, m.title, m.created_at,
                COALESCE(MAX(COALESCE(t.audio_end_time, t.audio_start_time)), 0.0)
         FROM meetings m LEFT JOIN transcripts t ON t.meeting_id = m.id
         GROUP BY m.id",
    )
    .fetch_all(&mut *connection)
    .await?;
    let speaker_rows: Vec<(String, String, Option<String>, f64)> = sqlx::query_as(
        "SELECT t.meeting_id, t.speaker, s.display_name, COALESCE(SUM(t.duration), 0.0)
         FROM transcripts t
         LEFT JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
         WHERE t.speaker IS NOT NULL
         GROUP BY t.meeting_id, t.speaker
         ORDER BY MIN(t.audio_start_time)",
    )
    .fetch_all(&mut *connection)
    .await?;
    let mut speakers: HashMap<String, Vec<MeetingSpeaker>> = HashMap::new();
    for (meeting_id, key, name, seconds) in speaker_rows {
        // Not read: Claude needs only the name, and may ask before the app has opened an older database and added the people
        speakers.entry(meeting_id).or_default().push(MeetingSpeaker { key, name, seconds, person_id: None });
    }

    let mut meetings: Vec<Meeting> = rows
        .into_iter()
        .map(|(id, title, created_at, seconds)| Meeting {
            started: parse_time(&created_at),
            speakers: speakers.remove(&id).unwrap_or_default(),
            id,
            title,
            seconds,
        })
        .filter(|meeting| period.contains(meeting.started))
        .collect();
    meetings.sort_by(|a, b| b.started.cmp(&a.started));
    Ok(meetings)
}

pub async fn lines(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Vec<Line>> {
    Ok(sqlx::query_as(&format!(
        "SELECT t.transcript AS text, t.audio_start_time AS start, t.speaker
         FROM transcripts t WHERE t.meeting_id = ? ORDER BY {}",
        LINE_ORDER
    ))
    .bind(meeting_id)
    .fetch_all(connection)
    .await?)
}

/// As it is shown now, in Markdown. The formats of old versions have none.
pub async fn summary(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Option<String>> {
    let result: Option<Option<String>> = sqlx::query_scalar("SELECT result FROM summary_processes WHERE meeting_id = ?").bind(meeting_id).fetch_optional(connection).await?;
    let result: Option<serde_json::Value> = result.flatten().and_then(|result| serde_json::from_str(&result).ok());
    Ok(result.and_then(|result| Some(result["markdown"].as_str()?.trim().to_string())).filter(|text| !text.is_empty()))
}

/// Without those that are removed. Nothing if the app has not opened the database since there are tasks.
pub async fn tasks(connection: &mut SqliteConnection) -> Result<Option<Vec<Task>>> {
    if_there_are_any(TasksRepository::all(connection).await)
}

fn if_there_are_any(tasks: sqlx::Result<Vec<Task>>) -> Result<Option<Vec<Task>>> {
    match tasks {
        Err(sqlx::Error::Database(e)) if e.message().starts_with("no such table") => Ok(None),
        tasks => Ok(Some(tasks?)),
    }
}

/// The summary and the open tasks of a meeting, each below its heading and with an empty line before it. Empty without both.
/// First come the tasks of the user and then the others, both by day, as on the page of the meeting. A text that can be passed on
/// (`is_for_others`) has only those that were said there: the others are from the notes, or the user has typed them.
pub async fn outcome(connection: &mut SqliteConnection, meeting_id: &str, is_for_others: bool) -> Result<String> {
    let mut text = String::new();
    if let Some(summary) = summary(connection, meeting_id).await? {
        // As the lines of the transcript have them here
        text += &format!("\n## Summary\n\n{}\n", with_times_as(&summary, format_time));
    }
    let mut tasks = if_there_are_any(TasksRepository::of_meeting(connection, meeting_id).await)?.unwrap_or_default();
    tasks.retain(|task| task.state == State::Open && (task.quote.is_some() || !is_for_others));
    if !tasks.is_empty() {
        tasks.sort_by_key(|task| (!is_users(task), task.due_on.is_none(), task.due_on.clone()));
        text += &format!("\n## Open tasks\n\n{}\n", tasks.iter().map(task_line).collect::<Vec<_>>().join("\n"));
    }
    Ok(text)
}

fn is_users(task: &Task) -> bool {
    task.owner.as_ref().is_some_and(|owner| owner.is_user)
}

/// "- [ ] Anna: Send the contract (2027-01-08)", with the words that were said if there is no day, and without a name if it is
/// the user's. The page writes them into files and copies in the same form.
pub fn task_line(task: &Task) -> String {
    let owner = task.owner.as_ref().filter(|owner| !owner.is_user).map_or(String::new(), |owner| format!("{}: ", owner.name));
    let due = task.due_on.as_ref().or(task.due_words.as_ref()).map_or(String::new(), |due| format!(" ({due})"));
    format!("- [ ] {owner}{}{due}", task.text)
}

/// "2027-01-08 | Anna | Send the draft | for Boris | "Weekly" 2026-12-30 [05:12] | meeting id: ..."
pub fn describe_task(task: &Task) -> String {
    // The user can have a name in a meeting, and Claude does not know whose it is
    let name = |who: &TaskPerson| if who.is_user { USER_NAME.to_string() } else { who.name.clone() };
    let day = |time: &str| parse_time(time).map_or("unknown date".to_string(), |time| time.format("%Y-%m-%d").to_string());
    let words = task.due_words.as_ref().map(|words| format!("\"{}\"", words));
    let mut parts = vec![
        task.due_on.clone().or(words).unwrap_or("no day".to_string()),
        task.owner.as_ref().map_or("nobody yet".to_string(), name),
        task.text.clone(),
    ];
    parts.extend(task.for_whom.as_ref().map(|who| format!("for {}", name(who))));
    parts.extend(task.done_at.as_ref().map(|time| format!("done {}", day(time))));
    match &task.meeting {
        Some(meeting) => {
            let said = task.said_at.map_or(String::new(), |start| format!(" [{}]", format_time(start)));
            parts.push(format!("\"{}\" {}{}", meeting.title.trim(), day(&meeting.started), said));
            parts.push(format!("meeting id: {}", meeting.id));
        }
        None => parts.push("written without a meeting".to_string()),
    }
    parts.join(" | ")
}

impl Meeting {
    pub fn speaker_label(&self, key: Option<&str>) -> Option<String> {
        self.speakers.iter().find(|speaker| Some(speaker.key.as_str()) == key).map(MeetingSpeaker::label)
    }

    /// "2026-12-28 14:00 | Planning | 17 min | Anna, Speaker 2 | id: ..."
    pub fn describe(&self) -> String {
        let mut parts = vec![
            self.started.map_or("unknown date".to_string(), |time| time.format("%Y-%m-%d %H:%M").to_string()),
            self.title.trim().to_string(),
            format!("{} min", (self.seconds / 60.0).ceil() as u64),
        ];
        if !self.speakers.is_empty() {
            parts.push(self.speakers.iter().map(MeetingSpeaker::label).collect::<Vec<_>>().join(", "));
        }
        parts.push(format!("id: {}", self.id));
        parts.join(" | ")
    }

    /// "[05:12] Anna: text"
    pub fn format_line(&self, line: &Line) -> String {
        let time = line.start.map_or(String::new(), |start| format!("[{}] ", format_time(start)));
        match self.speaker_label(line.speaker.as_deref()) {
            Some(label) => format!("{}{}: {}", time, label, line.text.trim()),
            None => format!("{}{}", time, line.text.trim()),
        }
    }
}

pub(crate) fn format_time(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{}:{:02}:{:02}", hours, minutes, seconds)
    } else {
        format!("{:02}:{:02}", minutes, seconds)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A database with two meetings, as the app creates it.
    pub async fn sample() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let mut db = SqliteConnectOptions::new()
            .filename(dir.path().join("meeting_minutes.sqlite"))
            .create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
            .connect()
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&mut db).await.unwrap();
        for (id, title, created_at) in [
            ("old", "Планирование релиза", "2026-11-02T09:00:00Z"),
            ("new", "Budget review", "2026-12-20 12:00:00"),
        ] {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, ?, ?, '')")
                .bind(id).bind(title).bind(created_at).execute(&mut db).await.unwrap();
        }
        for (i, (meeting, start, speaker, text)) in [
            ("old", 5.0, Some("spk_0"), "Давайте обсудим сроки релиза."),
            ("old", 65.0, Some("spk_1"), "Я думаю, что мы не успеем к пятнице."),
            ("old", 70.0, Some("spk_0"), "Тогда переносим релиз на понедельник, это решение."),
            ("old", 3700.0, None, "Всем спасибо, и ещё про отпуска поговорим потом."),
            ("new", 3.0, Some("spk_0"), "The marketing budget is too high."),
            ("new", 9.0, Some("spk_0"), "We decided to cut it by 20 percent."),
        ].into_iter().enumerate() {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, ?, ?, '', ?, ?, 5, ?)")
                .bind(i.to_string()).bind(meeting).bind(text).bind(start).bind(start + 5.0).bind(speaker)
                .execute(&mut db).await.unwrap();
        }
        sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES ('person-a', 'Анна', '', '')").execute(&mut db).await.unwrap();
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id) VALUES ('old', 'spk_0', 'Анна', 'person-a')").execute(&mut db).await.unwrap();
        sqlx::query("UPDATE meetings SET app_id = 'us.zoom.xos', app_name = 'Zoom' WHERE id = 'old'").execute(&mut db).await.unwrap();
        dir
    }

    #[tokio::test]
    async fn meetings_are_described_newest_first_with_speaker_names() {
        let dir = sample().await;
        let mut db = open(dir.path()).await.unwrap();
        let meetings = list(&mut db, Period::default()).await.unwrap();
        assert_eq!(meetings.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["new", "old"]);
        // Without the program
        assert!(meetings[1].describe().contains("| Планирование релиза | 62 min | Анна, Speaker 2 | id: old"));

        let lines = lines(&mut db, "old").await.unwrap();
        assert_eq!(meetings[1].format_line(&lines[1]), "[01:05] Speaker 2: Я думаю, что мы не успеем к пятнице.");
        assert_eq!(meetings[1].format_line(&lines[3]), "[1:01:40] Всем спасибо, и ещё про отпуска поговорим потом.");
    }

    #[tokio::test]
    async fn periods_include_both_days() {
        let dir = sample().await;
        let mut db = open(dir.path()).await.unwrap();
        let day = parse_time("2026-11-02T09:00:00Z").unwrap().format("%Y-%m-%d").to_string();
        let found = list(&mut db, Period::parse(Some(&day), Some(&day)).unwrap()).await.unwrap();
        assert_eq!(found.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["old"]);
        assert_eq!(list(&mut db, Period::parse(Some("2026-12-01"), None).unwrap()).await.unwrap().len(), 1);
        assert!(Period::parse(Some("last week"), None).is_err());
    }

    #[tokio::test]
    async fn nothing_can_be_changed() {
        let dir = sample().await;
        let mut db = open(dir.path()).await.unwrap();
        for change in ["DELETE FROM meetings", "UPDATE transcripts SET transcript = ''", "DROP TABLE transcripts"] {
            let error = sqlx::query(change).execute(&mut db).await.unwrap_err().to_string();
            assert!(error.contains("readonly"), "{}: {}", change, error);
        }
        assert!(open(&dir.path().join("missing")).await.is_err());
    }
}
