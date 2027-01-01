//! Tasks from meetings, and who somebody in a task is now.
//!
//! As long as the speakers of a meeting are the same, a task knows its people by their keys: whoever gets a name later has it
//! in the task too. Before a key can mean somebody else, `detach` writes down who it was.

use super::speaker::{default_label, USER_NAME};
use super::voice::IS_MARK;
use crate::claude::meetings::{parse_time, LINE_ORDER};
use crate::tasks::same::{likeness, Compared, Likeness};
use chrono::{Duration, NaiveDate, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::{SqliteConnection, SqlitePool};
use std::cmp::Ordering;

/// For so many days a task that is done is in the list of all meetings
const SHOWN_DAYS: i64 = 90;
const MOST_LETTERS: usize = 500;

/// Somebody in a task, as they are called now
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaskPerson {
    pub name: String,
    pub is_user: bool,
    pub person_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum State {
    Open,
    Done,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaskMeeting {
    pub id: String,
    pub title: String,
    /// RFC 3339 in local time
    pub started: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Task {
    pub id: String,
    pub text: String,
    pub owner: Option<TaskPerson>,
    pub for_whom: Option<TaskPerson>,
    /// "2027-01-08"
    pub due_on: Option<String>,
    /// As it was said
    pub due_words: Option<String>,
    pub state: State,
    pub done_at: Option<String>,
    pub created_at: String,
    pub is_in_reminders: bool,
    /// `None` if the user has written it without a meeting
    pub meeting: Option<TaskMeeting>,
    /// Seconds from the beginning of the meeting
    pub said_at: Option<f64>,
    /// The line that is there now
    pub line_id: Option<String>,
    /// The line as it was then
    pub quote: Option<String>,
}

/// Whose task it is, as the user says
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Whose {
    User,
    Person { id: String },
    Name { name: String },
}

/// What the user changes of a task: only what is given
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Change {
    pub id: String,
    /// See `text_of`
    pub text: Option<String>,
    #[serde(deserialize_with = "given")]
    pub owner: Option<Option<Whose>>,
    #[serde(deserialize_with = "given")]
    pub for_whom: Option<Option<Whose>>,
    #[serde(deserialize_with = "given")]
    pub due_on: Option<Option<NaiveDate>>,
}

/// null means nobody or no day, and not that nothing was given.
fn given<'de, T: Deserialize<'de>, D: Deserializer<'de>>(value: D) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(value).map(Some)
}

/// The text of a task in one line, or what is wrong with it, for the user
pub fn text_of(text: &str) -> Result<String, &'static str> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.chars().count() {
        0 => Err("Type what has to be done."),
        1..=MOST_LETTERS => Ok(text),
        _ => Err("This is too long for a task: it can have 500 characters."),
    }
}

/// A speaker of a meeting. `who.name` is how the transcript calls them.
#[derive(Debug, Clone, PartialEq)]
pub struct Speaker {
    pub key: String,
    pub who: TaskPerson,
}

#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Line {
    pub id: String,
    pub start: Option<f64>,
    /// The key of the speaker
    pub speaker: Option<String>,
    pub text: String,
}

/// What a model gets of a meeting. With this `put_together` knows whether the meeting still has this text, and whom a name
/// has meant.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub meeting_id: String,
    /// In the order they were said
    pub lines: Vec<Line>,
    pub speakers: Vec<Speaker>,
    /// What the user has written, changed, done, removed or put into Reminders, also what is removed
    pub kept: Vec<Task>,
}

impl Material {
    /// Whom a name in the answer of the model means
    pub fn who(&self, name: &str) -> Option<TaskPerson> {
        Link::meant(name, &self.speakers).map(|link| link.who)
    }

    /// The number of the line that a task leads to, from 1
    pub fn number(&self, task: &Task) -> Option<usize> {
        let id = task.line_id.as_ref()?;
        Some(self.lines.iter().position(|line| line.id == *id)? + 1)
    }
}

/// A task that a model has found
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Found {
    pub text: String,
    /// A name as the model writes it
    pub owner: Option<String>,
    pub for_whom: Option<String>,
    pub due_on: Option<NaiveDate>,
    pub due_words: Option<String>,
    /// The number of its line in the material, from 1
    pub line: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(rename_all = "lowercase")]
enum Role {
    Owner,
    For,
}

/// Whom a task means, as it is saved
#[derive(Debug, Clone, PartialEq)]
struct Link {
    key: Option<String>,
    who: TaskPerson,
}

impl Link {
    /// The user stays the user, also if that speaker gets another name.
    fn to(speaker: &Speaker) -> Self {
        Self { key: (!speaker.who.is_user).then(|| speaker.key.clone()), who: speaker.who.clone() }
    }

    fn to_user(speakers: &[Speaker]) -> Self {
        let you = TaskPerson { name: USER_NAME.to_string(), is_user: true, person_id: None };
        speakers.iter().find(|speaker| speaker.who.is_user).map_or(Self { key: None, who: you }, Self::to)
    }

    /// Whom a name means in a meeting with these speakers. Nobody if it is empty.
    fn meant(name: &str, speakers: &[Speaker]) -> Option<Self> {
        let name = name.trim();
        let small = name.to_lowercase();
        if small.is_empty() {
            return None;
        }
        if ["you", "me"].contains(&small.as_str()) {
            return Some(Self::to_user(speakers));
        }
        let text = TaskPerson { name: name.to_string(), is_user: false, person_id: None };
        let speaker = speakers.iter().find(|speaker| speaker.who.name.to_lowercase() == small);
        Some(speaker.map_or(Self { key: None, who: text }, Self::to))
    }

    /// The same, but the name is from `material`. `keys`: who speaks in each of its lines now
    fn meant_then(name: &str, material: &Material, keys: &[Option<String>], now: &[Speaker]) -> Option<Self> {
        let link = Self::meant(name, &material.speakers)?;
        if link.who.is_user {
            return Some(link);
        }
        let speaker = |key: &String| now.iter().find(|speaker| speaker.key == *key);
        // Put together with another speaker meanwhile
        let joined = |key: &String| {
            let first = material.lines.iter().position(|line| line.speaker.as_ref() == Some(key))?;
            speaker(keys.get(first)?.as_ref()?)
        };
        let found = link.key.as_ref().and_then(|key| speaker(key).or_else(|| joined(key)));
        found.map(Self::to).or_else(|| Self::meant(name, now))
    }
}

/// Somebody `w` in a task or in the meeting `t`, and what is known about them now
#[derive(sqlx::FromRow)]
struct Somebody {
    is_user: bool,
    speaker_key: Option<String>,
    /// As it is written in the task
    name: String,
    /// Of the speaker
    display_name: Option<String>,
    /// As in `speaker::Spoken`
    mark: Option<bool>,
    person_id: Option<String>,
    person_name: Option<String>,
}

const SOMEBODY: &str = "COALESCE(w.is_user, 0) AS is_user, w.speaker_key, COALESCE(w.name, '') AS name, s.display_name, a.is_user AS mark, p.id AS person_id, p.name AS person_name";

/// After `t` and `w`
fn about_somebody() -> String {
    format!(
        "LEFT JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = w.speaker_key
         LEFT JOIN voice_answers a ON {IS_MARK}
         LEFT JOIN people p ON p.id = iif(w.speaker_key IS NULL, w.person_id, s.person_id)"
    )
}

impl Somebody {
    fn now(self) -> TaskPerson {
        let is_you = self.display_name.as_deref() == Some(USER_NAME) && self.person_id.is_none();
        let speaker = self.speaker_key.map(|key| self.display_name.unwrap_or_else(|| default_label(&key)));
        TaskPerson {
            name: self.person_name.or(speaker).unwrap_or(self.name),
            is_user: self.is_user || is_you || self.mark == Some(true),
            person_id: self.person_id,
        }
    }
}

/// A task has a row for each of its people, and one without them
#[derive(sqlx::FromRow)]
struct Row {
    #[sqlx(flatten)]
    alone: Alone,
    role: Option<Role>,
    #[sqlx(flatten)]
    somebody: Somebody,
}

#[derive(sqlx::FromRow)]
struct Alone {
    id: String,
    text: String,
    found_text: Option<String>,
    due_on: Option<String>,
    due_words: Option<String>,
    said_at: Option<f64>,
    quote: Option<String>,
    state: State,
    is_kept: bool,
    is_in_reminders: bool,
    done_at: Option<String>,
    created_at: String,
    meeting_id: Option<String>,
    title: Option<String>,
    begun: Option<String>,
    line_id: Option<String>,
}

/// A task, and what only the next search has to know
struct Known {
    task: Task,
    is_kept: bool,
    found_text: Option<String>,
    /// See `Material::number`. Only `put_together` knows it
    line: Option<usize>,
}

impl From<Alone> for Known {
    fn from(row: Alone) -> Self {
        let meeting = row.meeting_id.zip(row.title).zip(row.begun).map(|((id, title), begun)| TaskMeeting {
            id,
            title,
            started: parse_time(&begun).map_or(begun, |time| time.to_rfc3339()),
        });
        let task = Task {
            id: row.id,
            text: row.text,
            owner: None,
            for_whom: None,
            due_on: row.due_on,
            due_words: row.due_words,
            state: row.state,
            done_at: row.done_at,
            created_at: row.created_at,
            is_in_reminders: row.is_in_reminders,
            meeting,
            said_at: row.said_at,
            line_id: row.line_id,
            quote: row.quote,
        };
        Self { task, is_kept: row.is_kept, found_text: row.found_text, line: None }
    }
}

impl Known {
    fn compared(&self) -> Compared<'_> {
        Compared { text: &self.task.text, owner: self.task.owner.as_ref(), line: self.line }
    }

    /// How much it is like a new task, as it is and as it was before the user has changed it. Whose it was then is not known.
    fn likeness(&self, new: Compared) -> Option<Likeness> {
        let now = self.compared();
        let then = self.found_text.as_ref().map(|text| Compared { text, owner: None, ..now });
        [Some(now), then].into_iter().flatten().filter_map(|task| likeness(task, new)).max_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal))
    }
}

/// The line at this time now. In texts without times it is the one with the same words. The order is worked out inside,
/// because this SQLite does not know `t` in an ORDER BY.
const LINE_NOW: &str = "SELECT id FROM (
    SELECT l.id, l.rowid AS place, ABS(l.audio_start_time - t.said_at) AS from_start, l.transcript IS NOT t.quote AS is_other,
           MAX(l.audio_start_time - t.said_at, t.said_at - COALESCE(l.audio_end_time, l.audio_start_time), 0) AS away
    FROM transcripts l
    WHERE l.meeting_id = t.meeting_id AND iif(t.said_at IS NULL, l.transcript = t.quote, l.audio_start_time IS NOT NULL)
    ) ORDER BY away, from_start, is_other, place LIMIT 1";

/// Those for which `which` is true, with this value as `?1`: the newest meeting first, and each in the order it was said. What
/// was written without a meeting stands at the time when it was written.
async fn read(connection: &mut SqliteConnection, which: &str, value: &str) -> Result<Vec<Known>, sqlx::Error> {
    // One query, so that nobody can change something between the tasks and their people
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "SELECT t.id, t.text, t.found_text, t.due_on, t.due_words, t.said_at, t.quote, t.state, t.is_kept, t.reminder_id IS NOT NULL AS is_in_reminders,
                t.done_at, t.created_at, m.id AS meeting_id, m.title, m.created_at AS begun, ({LINE_NOW}) AS line_id, w.role, {SOMEBODY}
         FROM tasks t
         LEFT JOIN meetings m ON m.id = t.meeting_id
         LEFT JOIN task_people w ON w.task_id = t.id
         {}
         WHERE {which}
         ORDER BY julianday(COALESCE(m.created_at, t.created_at)) DESC, t.meeting_id, t.said_at IS NULL, t.said_at, t.rowid",
        about_somebody()
    ))
    .bind(value)
    .fetch_all(connection)
    .await?;
    let mut tasks: Vec<Known> = Vec::new();
    for Row { alone, role, somebody } in rows {
        if tasks.last().map(|last| &last.task.id) != Some(&alone.id) {
            tasks.push(alone.into());
        }
        let Some(Known { task, .. }) = tasks.last_mut() else { continue };
        match role {
            Some(Role::Owner) => task.owner = Some(somebody.now()),
            Some(Role::For) => task.for_whom = Some(somebody.now()),
            None => {}
        }
    }
    Ok(tasks)
}

/// What is written of a task besides its people
struct Entry<'a> {
    text: String,
    due_on: Option<NaiveDate>,
    due_words: Option<&'a str>,
    line: Option<&'a Line>,
    is_kept: bool,
}

/// A new task, or what a new search has found in place of this one. Then the rest stays as it is.
async fn write(connection: &mut SqliteConnection, id: &str, meeting_id: Option<&str>, entry: &Entry<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO tasks (id, meeting_id, text, due_on, due_words, said_at, quote, is_kept, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
         ON CONFLICT (id) DO UPDATE SET text = excluded.text, due_on = excluded.due_on, due_words = excluded.due_words,
             said_at = excluded.said_at, quote = excluded.quote, updated_at = excluded.updated_at",
    )
    .bind(id)
    .bind(meeting_id)
    .bind(&entry.text)
    .bind(entry.due_on)
    .bind(entry.due_words)
    .bind(entry.line.and_then(|line| line.start))
    .bind(entry.line.map(|line| &line.text))
    .bind(entry.is_kept)
    .bind(Utc::now())
    .execute(connection)
    .await?;
    Ok(())
}

async fn write_person(connection: &mut SqliteConnection, task_id: &str, role: Role, link: Option<&Link>) -> Result<(), sqlx::Error> {
    let Some(Link { key, who }) = link else {
        sqlx::query("DELETE FROM task_people WHERE task_id = ? AND role = ?").bind(task_id).bind(role).execute(connection).await?;
        return Ok(());
    };
    sqlx::query("INSERT OR REPLACE INTO task_people (task_id, role, is_user, speaker_key, person_id, name) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(task_id)
        .bind(role)
        .bind(who.is_user)
        .bind(key)
        // A speaker can be somebody else tomorrow
        .bind(who.person_id.as_ref().filter(|_| key.is_none()))
        .bind(&who.name)
        .execute(connection)
        .await?;
    Ok(())
}

fn new_id() -> String {
    format!("task-{}", uuid::Uuid::new_v4().simple())
}

pub struct TasksRepository;

impl TasksRepository {
    /// Of all meetings, without those that are removed or were done long ago
    pub async fn all(connection: &mut SqliteConnection) -> Result<Vec<Task>, sqlx::Error> {
        let since = (Utc::now() - Duration::days(SHOWN_DAYS)).to_rfc3339();
        Self::tasks(connection, "t.state = 'open' OR t.state = 'done' AND t.done_at >= ?1", &since).await
    }

    /// Without those that are removed
    pub async fn of_meeting(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Vec<Task>, sqlx::Error> {
        Self::tasks(connection, "t.meeting_id = ?1 AND t.state <> 'removed'", meeting_id).await
    }

    /// Also one that is removed
    pub async fn one(connection: &mut SqliteConnection, id: &str) -> Result<Option<Task>, sqlx::Error> {
        Ok(Self::tasks(connection, "t.id = ?1", id).await?.pop())
    }

    async fn tasks(connection: &mut SqliteConnection, which: &str, value: &str) -> Result<Vec<Task>, sqlx::Error> {
        Ok(read(connection, which, value).await?.into_iter().map(|known| known.task).collect())
    }

    /// The user writes one. For the text see `text_of`. `RowNotFound` if the person is not there any more.
    pub async fn add(pool: &SqlitePool, text: &str, meeting_id: Option<&str>, owner: Option<&Whose>, due_on: Option<NaiveDate>) -> Result<Task, sqlx::Error> {
        let id = new_id();
        let mut transaction = pool.begin().await?;
        write(&mut transaction, &id, meeting_id, &Entry { text: text.to_string(), due_on, due_words: None, line: None, is_kept: true }).await?;
        let owner = Self::link(&mut transaction, meeting_id, owner).await?;
        write_person(&mut transaction, &id, Role::Owner, owner.as_ref()).await?;
        let task = Self::one(&mut transaction, &id).await?.ok_or(sqlx::Error::RowNotFound)?;
        transaction.commit().await?;
        Ok(task)
    }

    /// Nothing if the task is not there any more. `RowNotFound` if the person is not.
    pub async fn change(pool: &SqlitePool, change: &Change) -> Result<Option<Task>, sqlx::Error> {
        let Change { id, text, owner, for_whom, due_on } = change;
        let mut transaction = pool.begin().await?;
        let meeting: Option<Option<String>> = sqlx::query_scalar("UPDATE tasks SET is_kept = 1, updated_at = ? WHERE id = ? RETURNING meeting_id")
            .bind(Utc::now())
            .bind(id)
            .fetch_optional(&mut *transaction)
            .await?;
        let Some(meeting) = meeting else { return Ok(None) };
        if text.is_some() || owner.is_some() {
            sqlx::query("UPDATE tasks SET found_text = COALESCE(found_text, text), text = COALESCE(?, text) WHERE id = ?").bind(text).bind(id).execute(&mut *transaction).await?;
        }
        if let Some(due_on) = due_on {
            // "by Friday" does not count any more
            sqlx::query("UPDATE tasks SET due_on = ?, due_words = NULL WHERE id = ?").bind(due_on).bind(id).execute(&mut *transaction).await?;
        }
        for (role, whose) in [(Role::Owner, owner), (Role::For, for_whom)] {
            if let Some(whose) = whose {
                let link = Self::link(&mut transaction, meeting.as_deref(), whose.as_ref()).await?;
                write_person(&mut transaction, id, role, link.as_ref()).await?;
            }
        }
        let task = Self::one(&mut transaction, id).await?;
        transaction.commit().await?;
        Ok(task)
    }

    /// Nothing if the task is not there any more. A task that was removed knows when it was done, for whoever wants it back.
    pub async fn set_state(pool: &SqlitePool, id: &str, state: State) -> Result<Option<Task>, sqlx::Error> {
        let mut transaction = pool.begin().await?;
        sqlx::query(
            "UPDATE tasks SET state = ?1, is_kept = 1, updated_at = ?2,
                 done_at = CASE ?1 WHEN 'open' THEN NULL WHEN 'done' THEN COALESCE(done_at, ?2) ELSE done_at END
             WHERE id = ?3",
        )
        .bind(state)
        .bind(Utc::now())
        .bind(id)
        .execute(&mut *transaction)
        .await?;
        let task = Self::one(&mut transaction, id).await?;
        transaction.commit().await?;
        Ok(task)
    }

    /// The task is in Reminders now, with this identifier. A new search leaves it as it is: in other words it would be a task
    /// that is not there, and get a second reminder. Nothing if the task is not there any more.
    pub async fn set_reminder(pool: &SqlitePool, id: &str, reminder_id: &str) -> Result<Option<Task>, sqlx::Error> {
        let mut transaction = pool.begin().await?;
        sqlx::query("UPDATE tasks SET reminder_id = ?, is_kept = 1, updated_at = ? WHERE id = ?").bind(reminder_id).bind(Utc::now()).bind(id).execute(&mut *transaction).await?;
        let task = Self::one(&mut transaction, id).await?;
        transaction.commit().await?;
        Ok(task)
    }

    /// At the start of the app, when nobody can undo it any more. What is removed stays because a search would find it again, but
    /// no search finds what was written without a meeting.
    pub async fn forget_removed(pool: &SqlitePool) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM tasks WHERE meeting_id IS NULL AND state = 'removed'").execute(pool).await?;
        Ok(())
    }

    /// Whom the user means. In a meeting a name can be that of a speaker, like "Speaker 2".
    async fn link(connection: &mut SqliteConnection, meeting_id: Option<&str>, whose: Option<&Whose>) -> Result<Option<Link>, sqlx::Error> {
        let Some(whose) = whose else { return Ok(None) };
        let speakers = match meeting_id {
            Some(id) => Self::speakers(connection, id).await?,
            None => Vec::new(),
        };
        Ok(match whose {
            Whose::User => Some(Link::to_user(&speakers)),
            Whose::Name { name } => Link::meant(name, &speakers),
            Whose::Person { id } => {
                let name = sqlx::query_scalar("SELECT name FROM people WHERE id = ?").bind(id).fetch_one(connection).await?;
                let is_user = speakers.iter().any(|speaker| speaker.who.is_user && speaker.who.person_id.as_ref() == Some(id));
                Some(Link { key: None, who: TaskPerson { name, is_user, person_id: Some(id.clone()) } })
            }
        })
    }

    async fn speakers(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Vec<Speaker>, sqlx::Error> {
        let speakers: Vec<Somebody> = sqlx::query_as(&format!(
            "SELECT {SOMEBODY} FROM (SELECT ?1 AS meeting_id) t
             JOIN (SELECT speaker AS speaker_key, 0 AS is_user, '' AS name, NULL AS person_id, MIN(audio_start_time) AS start
                   FROM transcripts WHERE meeting_id = ?1 AND speaker IS NOT NULL GROUP BY speaker) w
             {}
             ORDER BY w.start",
            about_somebody()
        ))
        .bind(meeting_id)
        .fetch_all(connection)
        .await?;
        Ok(speakers.into_iter().filter_map(|somebody| Some(Speaker { key: somebody.speaker_key.clone()?, who: somebody.now() })).collect())
    }

    /// For a search. Without lines if there is no such meeting.
    pub async fn material(pool: &SqlitePool, meeting_id: &str) -> Result<Material, sqlx::Error> {
        // All of the same moment
        let mut transaction = pool.begin().await?;
        let lines = sqlx::query_as(&format!("SELECT t.id, t.audio_start_time AS start, t.speaker, t.transcript AS text FROM transcripts t WHERE t.meeting_id = ? ORDER BY {LINE_ORDER}"))
            .bind(meeting_id)
            .fetch_all(&mut *transaction)
            .await?;
        let speakers = Self::speakers(&mut transaction, meeting_id).await?;
        let kept = Self::tasks(&mut transaction, "t.meeting_id = ?1 AND t.is_kept", meeting_id).await?;
        Ok(Material { meeting_id: meeting_id.to_string(), lines, speakers, kept })
    }

    /// After a search: what it has found takes the place of what the one before has found. What the user has written, changed,
    /// done, removed or put into Reminders stays, and is not added again. A task that is there already keeps its ID and its date.
    /// False if the meeting is deleted or has another text by now: then nothing has changed.
    pub async fn put_together(pool: &SqlitePool, material: &Material, found: &[Found]) -> Result<bool, sqlx::Error> {
        let meeting_id = material.meeting_id.as_str();
        let mut transaction = pool.begin().await?;
        // Changes nothing. A transaction that begins with reading fails if someone else writes before it does
        let meeting = sqlx::query("UPDATE meetings SET updated_at = updated_at WHERE id = ?").bind(meeting_id).execute(&mut *transaction).await?;
        // A line never gets another text. A new text has new lines
        let lines: Vec<(String, Option<String>)> =
            sqlx::query_as(&format!("SELECT t.id, t.speaker FROM transcripts t WHERE t.meeting_id = ? ORDER BY {LINE_ORDER}")).bind(meeting_id).fetch_all(&mut *transaction).await?;
        let (lines, keys): (Vec<_>, Vec<_>) = lines.into_iter().unzip();
        if meeting.rows_affected() == 0 || !lines.iter().eq(material.lines.iter().map(|line| &line.id)) {
            return Ok(false);
        }

        let speakers = Self::speakers(&mut transaction, meeting_id).await?;
        let mut known = read(&mut transaction, "t.meeting_id = ?1", meeting_id).await?;
        known.iter_mut().for_each(|known| known.line = material.number(&known.task));
        let new: Vec<New> = found.iter().filter_map(|found| New::of(found, material, &keys, &speakers)).collect();
        let places = places(&new, &known);
        // One that the user has touched is like this one, and a new one counts as the same as that. Which of the two the model has
        // found again is chance, and nobody would learn that the open one is gone.
        let can_be_found = |task: &Known| {
            let mut taken = places.iter().flatten().map(|&index| &known[index]);
            taken.any(|known| known.is_kept && known.likeness(task.compared()).is_some())
        };
        for (index, known) in known.iter().enumerate() {
            if !known.is_kept && !places.contains(&Some(index)) && !can_be_found(known) {
                sqlx::query("DELETE FROM tasks WHERE id = ?").bind(&known.task.id).execute(&mut *transaction).await?;
            }
        }
        for (new, place) in new.iter().zip(&places) {
            let id = match place.map(|index| &known[index]) {
                Some(Known { is_kept: true, .. }) => continue,
                Some(known) => known.task.id.clone(),
                None => new_id(),
            };
            write(&mut transaction, &id, Some(meeting_id), &new.entry).await?;
            write_person(&mut transaction, &id, Role::Owner, new.owner.as_ref()).await?;
            write_person(&mut transaction, &id, Role::For, new.for_whom.as_ref()).await?;
        }
        Self::search_ended(&mut transaction, meeting_id, None).await?;
        transaction.commit().await?;
        Ok(true)
    }

    /// `error` is for the user. Nothing happens if the meeting is deleted.
    pub async fn search_ended(connection: &mut SqliteConnection, meeting_id: &str, error: Option<&str>) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT OR REPLACE INTO task_searches (meeting_id, ended_at, error) SELECT id, ?, ? FROM meetings WHERE id = ?")
            .bind(Utc::now())
            .bind(error)
            .bind(meeting_id)
            .execute(connection)
            .await?;
        Ok(())
    }

    /// When the last search has ended, and with which error. Nothing if nobody has looked for tasks yet.
    pub async fn last_search(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Option<(String, Option<String>)>, sqlx::Error> {
        sqlx::query_as("SELECT ended_at, error FROM task_searches WHERE meeting_id = ?").bind(meeting_id).fetch_optional(connection).await
    }

    /// Before the keys of this meeting mean other people: its tasks keep whoever is meant now.
    pub async fn detach(connection: &mut SqliteConnection, meeting_id: &str) -> Result<(), sqlx::Error> {
        Self::write_down(connection, meeting_id, "").await
    }

    /// The same for speakers who have no line any more, before their names are forgotten
    pub async fn detach_unused(connection: &mut SqliteConnection, meeting_id: &str) -> Result<(), sqlx::Error> {
        Self::write_down(connection, meeting_id, "AND w.speaker_key NOT IN (SELECT speaker FROM transcripts WHERE meeting_id = ?1 AND speaker IS NOT NULL)").await
    }

    async fn write_down(connection: &mut SqliteConnection, meeting_id: &str, which: &str) -> Result<(), sqlx::Error> {
        #[derive(sqlx::FromRow)]
        struct InTask {
            task_id: String,
            role: Role,
            #[sqlx(flatten)]
            somebody: Somebody,
        }
        let people: Vec<InTask> = sqlx::query_as(&format!(
            "SELECT w.task_id, w.role, {SOMEBODY} FROM tasks t JOIN task_people w ON w.task_id = t.id {}
             WHERE t.meeting_id = ?1 AND w.speaker_key IS NOT NULL {which}",
            about_somebody()
        ))
        .bind(meeting_id)
        .fetch_all(&mut *connection)
        .await?;
        for InTask { task_id, role, somebody } in people {
            write_person(connection, &task_id, role, Some(&Link { key: None, who: somebody.now() })).await?;
        }
        Ok(())
    }

    /// This speaker of the meeting has another key from now on, or is the same as the one who has it.
    pub async fn move_key(connection: &mut SqliteConnection, meeting_id: &str, from: &str, into: &str) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE task_people SET speaker_key = ? WHERE speaker_key = ? AND task_id IN (SELECT id FROM tasks WHERE meeting_id = ?)")
            .bind(into)
            .bind(from)
            .bind(meeting_id)
            .execute(connection)
            .await?;
        Ok(())
    }

    /// When a meeting was continued: the added part begins at this second. After `move_key` for each of its speakers.
    pub async fn move_to_meeting(connection: &mut SqliteConnection, added: &str, meeting_id: &str, offset: f64) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE tasks SET meeting_id = ?, said_at = said_at + ? WHERE meeting_id = ?").bind(meeting_id).bind(offset).bind(added).execute(connection).await?;
        Ok(())
    }

    /// Both people are `into` from now on.
    pub async fn join_people(connection: &mut SqliteConnection, from: &str, into: &str) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE task_people SET person_id = ? WHERE person_id = ?").bind(into).bind(from).execute(connection).await?;
        Ok(())
    }

    /// Before a person is deleted: the name of now stays, as text.
    pub async fn keep_name(connection: &mut SqliteConnection, person_id: &str) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE task_people SET name = p.name FROM people p WHERE p.id = task_people.person_id AND p.id = ?").bind(person_id).execute(connection).await?;
        Ok(())
    }
}

/// What was found, as it is saved
struct New<'a> {
    entry: Entry<'a>,
    /// The number of its line
    line: Option<usize>,
    owner: Option<Link>,
    for_whom: Option<Link>,
}

impl<'a> New<'a> {
    /// Nothing without a usable text. For the rest see `Link::meant_then`
    fn of(found: &'a Found, material: &'a Material, keys: &[Option<String>], now: &[Speaker]) -> Option<Self> {
        let person = |name: &Option<String>| Link::meant_then(name.as_deref()?, material, keys, now);
        let line = found.line.and_then(|number| material.lines.get(number.checked_sub(1)?));
        let entry = Entry { text: text_of(&found.text).ok()?, due_on: found.due_on, due_words: found.due_words.as_deref(), line, is_kept: false };
        Some(Self { entry, line: line.and(found.line), owner: person(&found.owner), for_whom: person(&found.for_whom) })
    }

    fn compared(&self) -> Compared<'_> {
        Compared { text: &self.entry.text, owner: self.owner.as_ref().map(|owner| &owner.who), line: self.line }
    }
}

/// For each new task the one that is there already, if it is the same: the best matches first. Several new ones can be the same
/// as one that the user has touched, and then none of them is added. Any other can be taken only once.
fn places(new: &[New], known: &[Known]) -> Vec<Option<usize>> {
    let pairs = new.iter().enumerate().flat_map(|(new, task)| {
        known.iter().enumerate().filter_map(move |(index, known)| Some((known.likeness(task.compared())?, !known.is_kept, new, index)))
    });
    let mut pairs: Vec<_> = pairs.collect();
    // Of equal ones an open one: the user has removed the other one because it was there twice
    pairs.sort_by(|a, b| (b.0, b.1).partial_cmp(&(a.0, a.1)).unwrap_or(Ordering::Equal));
    let mut places = vec![None; new.len()];
    for (_, is_open, new, index) in pairs {
        if places[new].is_none() && !(is_open && places.contains(&Some(index))) {
            places[new] = Some(index);
        }
    }
    places
}

/// What tests of several modules need
#[cfg(test)]
pub(crate) mod made_up {
    use super::*;
    use crate::database::repositories::voice::made_up::{add_meeting, add_people};

    /// With Anna and Boris, and the meeting `m`, in which spk_0, spk_1 and spk_2 say one line each
    pub async fn database() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        add_people(&pool, &["anna", "boris"]).await;
        add_meeting(&pool, "m").await;
        for (index, text) in ["I will send the draft.", "And I call the client.", "Good."].iter().enumerate() {
            add_line(&pool, "m", &format!("line-{index}"), text, index as f64 * 10.0, &format!("spk_{index}")).await;
        }
        pool
    }

    /// Takes 5 seconds
    pub async fn add_line(pool: &SqlitePool, meeting: &str, id: &str, text: &str, start: f64, speaker: &str) {
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, ?, ?, '', ?, ?, 5, ?)")
            .bind(id).bind(meeting).bind(text).bind(start).bind(start + 5.0).bind(speaker).execute(pool).await.unwrap();
    }

    /// As a search leaves it. The owner has another name in it than any speaker.
    pub async fn put_task(pool: &SqlitePool, id: &str, meeting: &str, owner: &str) {
        sqlx::query("INSERT INTO tasks (id, meeting_id, text, created_at, updated_at) VALUES (?1, ?2, 'Task ' || ?1, ?3, '')").bind(id).bind(meeting).bind(Utc::now()).execute(pool).await.unwrap();
        sqlx::query("INSERT INTO task_people (task_id, role, speaker_key, name) VALUES (?, 'owner', ?, 'Former')").bind(id).bind(owner).execute(pool).await.unwrap();
    }

    /// Of each task who has to do it: the key if there is one, the name, and the person. "a spk_0 Anna (anna)", "b You (user)"
    pub async fn owners(pool: &SqlitePool) -> Vec<String> {
        let mut connection = pool.acquire().await.unwrap();
        let mut owners = Vec::new();
        for task in read(&mut connection, "?1 = ''", "").await.unwrap() {
            let key: Option<String> = sqlx::query_scalar("SELECT speaker_key FROM task_people WHERE task_id = ? AND role = 'owner'").bind(&task.task.id).fetch_optional(&mut *connection).await.unwrap().flatten();
            let TaskPerson { name, is_user, person_id } = task.task.owner.unwrap();
            let words = [Some(task.task.id), key, Some(name), person_id.map(|id| format!("({id})")), is_user.then(|| "(user)".to_string())];
            owners.push(words.into_iter().flatten().collect::<Vec<_>>().join(" "));
        }
        owners.sort();
        owners
    }
}

#[cfg(test)]
mod tests {
    use super::made_up::*;
    use super::*;
    use crate::database::manager::MIGRATIONS;
    use crate::database::repositories::meeting::MeetingsRepository;
    use crate::database::repositories::speaker::Who;
    use crate::database::repositories::voice::made_up::{add_answers, add_meeting, add_names, say_who};
    use sqlx::migrate::Migrator;

    async fn all(pool: &SqlitePool) -> Vec<Task> {
        TasksRepository::all(&mut *pool.acquire().await.unwrap()).await.unwrap()
    }

    async fn of_meeting(pool: &SqlitePool) -> Vec<Task> {
        TasksRepository::of_meeting(&mut *pool.acquire().await.unwrap(), "m").await.unwrap()
    }

    /// The text and the owner
    fn told(tasks: &[Task]) -> Vec<(&str, Option<&str>)> {
        tasks.iter().map(|task| (task.text.as_str(), task.owner.as_ref().map(|owner| owner.name.as_str()))).collect()
    }

    /// A model has said this about the meeting `m`
    async fn find(pool: &SqlitePool, found: &[Found]) {
        let material = TasksRepository::material(pool, "m").await.unwrap();
        assert!(TasksRepository::put_together(pool, &material, found).await.unwrap());
    }

    fn found(text: &str, owner: &str, line: usize) -> Found {
        Found { text: text.into(), owner: Some(owner.into()), line: Some(line), ..Default::default() }
    }

    fn name(name: &str) -> Whose {
        Whose::Name { name: name.into() }
    }

    fn day(text: &str) -> Option<NaiveDate> {
        Some(text.parse().unwrap())
    }

    async fn change(pool: &SqlitePool, id: &str, change: Change) -> Task {
        TasksRepository::change(pool, &Change { id: id.into(), ..change }).await.unwrap().unwrap()
    }

    #[tokio::test]
    async fn a_database_from_before_loses_nothing() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        let known = MIGRATIONS.iter().filter(|migration| migration.version < 20270702000000);
        Migrator { migrations: known.cloned().collect(), ..Migrator::DEFAULT }.run(&pool).await.unwrap();
        crate::database::repositories::voice::made_up::add_people(&pool, &["anna"]).await;
        add_meeting(&pool, "m").await;
        add_line(&pool, "m", "a", "Hello", 1.0, "spk_0").await;
        add_names(&pool, "m", &[("spk_0", "anna")]).await;
        MIGRATIONS.run(&pool).await.unwrap();

        assert!(all(&pool).await.is_empty());
        let material = TasksRepository::material(&pool, "m").await.unwrap();
        assert_eq!((material.lines.len(), material.lines[0].text.as_str(), material.speakers[0].who.name.as_str()), (1, "Hello", "Anna"));
        // What a deleted meeting or person leaves behind depends on this
        assert_eq!(sqlx::query_scalar::<_, i64>("PRAGMA foreign_keys").fetch_one(&pool).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn a_task_knows_who_its_people_are_now() {
        let pool = database().await;
        for (id, key) in [("a", "spk_0"), ("b", "spk_1"), ("c", "spk_2")] {
            put_task(&pool, id, "m", key).await;
        }
        assert_eq!(owners(&pool).await, ["a spk_0 Speaker 1", "b spk_1 Speaker 2", "c spk_2 Speaker 3"]);
        // A name of the user, "You", and one of Tandem in its place
        let person = |id: &str| Who::Person { id: id.into() };
        let _ = say_who(&pool, "m", "spk_0", &person("anna")).await.unwrap();
        let _ = say_who(&pool, "m", "spk_1", &Who::Name { name: "You".into() }).await.unwrap();
        add_names(&pool, "m", &[("spk_2", "boris")]).await;
        add_answers(&pool, &["m spk_2 named boris user"]).await;
        assert_eq!(owners(&pool).await, ["a spk_0 Anna (anna)", "b spk_1 You (user)", "c spk_2 Boris (boris) (user)"]);
        // The user has confirmed the name, so nobody says any more that it is that of the user
        let _ = say_who(&pool, "m", "spk_2", &person("boris")).await.unwrap();
        // It was not her. Then it must not be her task either
        let _ = say_who(&pool, "m", "spk_0", &Who::Nobody).await.unwrap();
        assert_eq!(owners(&pool).await, ["a spk_0 Speaker 1", "b spk_1 You (user)", "c spk_2 Boris (boris)"]);
    }

    #[tokio::test]
    async fn a_name_means_a_speaker_or_the_user_or_is_only_a_name() {
        let pool = database().await;
        add_names(&pool, "m", &[("spk_0", "anna"), ("spk_1", "boris")]).await;
        add_answers(&pool, &["m spk_1 named boris user"]).await;
        let speakers = TasksRepository::material(&pool, "m").await.unwrap().speakers;
        let meant = |name: &str| Link::meant(name, &speakers).map(|link| (link.key.unwrap_or_default(), link.who.name, link.who.is_user));
        let expected = |key: &str, name: &str, is_user: bool| Some((key.to_string(), name.to_string(), is_user));
        assert_eq!(meant(" ANNA "), expected("spk_0", "Anna", false));
        assert_eq!(meant("speaker 3"), expected("spk_2", "Speaker 3", false));
        // The user has no key: whatever this speaker is called later, it is still their task
        for name in ["Boris", "you", "Me"] {
            assert_eq!(meant(name), expected("", "Boris", true), "{name}");
        }
        assert_eq!(meant("Anna (Sales)"), expected("", "Anna (Sales)", false));
        assert_eq!(meant(" "), None);
        // Nobody has found the user there
        assert_eq!(Link::meant("You", &speakers[..1]).unwrap().who, TaskPerson { name: "You".into(), is_user: true, person_id: None });
    }

    #[tokio::test]
    async fn before_the_speakers_change_a_task_keeps_its_people() {
        let pool = database().await;
        add_names(&pool, "m", &[("spk_0", "anna"), ("spk_1", "boris")]).await;
        add_answers(&pool, &["m spk_1 named boris user"]).await;
        add_meeting(&pool, "n").await;
        for (id, meeting, key) in [("a", "m", "spk_0"), ("b", "m", "spk_1"), ("c", "m", "spk_2"), ("d", "n", "spk_0")] {
            put_task(&pool, id, meeting, key).await;
        }
        TasksRepository::detach(&mut *pool.acquire().await.unwrap(), "m").await.unwrap();
        // The same keys mean other people
        sqlx::query("DELETE FROM meeting_speakers").execute(&pool).await.unwrap();
        add_names(&pool, "m", &[("spk_0", "boris"), ("spk_2", "anna")]).await;
        assert_eq!(owners(&pool).await, ["a Anna (anna)", "b Boris (boris) (user)", "c Speaker 3", "d spk_0 Speaker 1"]);
    }

    #[tokio::test]
    async fn the_user_writes_a_task() {
        let pool = database().await;
        add_names(&pool, "m", &[("spk_0", "anna")]).await;
        let add = |text: &'static str, meeting: Option<&'static str>, owner: Option<Whose>| {
            let pool = pool.clone();
            async move { TasksRepository::add(&pool, text, meeting, owner.as_ref(), day("2027-01-08")).await }
        };
        let own = add("Buy coffee", None, Some(Whose::User)).await.unwrap();
        assert_eq!((own.meeting.as_ref(), own.due_on.as_deref(), own.state, own.owner.as_ref().unwrap().is_user), (None, Some("2027-01-08"), State::Open, true));
        let of_anna = add("Call the client", Some("m"), Some(name("anna"))).await.unwrap();
        assert_eq!((of_anna.meeting.unwrap().title.as_str(), of_anna.owner.unwrap().person_id.as_deref()), ("About m", Some("anna")));
        add("Book a room", Some("m"), Some(Whose::Person { id: "boris".into() })).await.unwrap();
        assert_eq!(add("Ask", Some("m"), None).await.unwrap().owner, None);

        assert!(matches!(add("Ask", Some("m"), Some(Whose::Person { id: "gone".into() })).await, Err(sqlx::Error::RowNotFound)));
        assert!(add("Ask", Some("gone"), None).await.is_err());
        assert_eq!(all(&pool).await.len(), 4);
    }

    #[tokio::test]
    async fn only_what_is_given_changes() {
        let pool = database().await;
        find(&pool, &[Found { for_whom: Some("Boris".into()), due_on: day("2027-01-08"), due_words: Some("by Friday".into()), ..found("Send the draft", "Speaker 1", 1) }]).await;
        let before = all(&pool).await.remove(0);
        let id = before.id.as_str();
        assert_eq!(change(&pool, id, Change::default()).await, before);

        let text = change(&pool, id, Change { text: Some("Send it".into()), ..Default::default() }).await;
        assert_eq!(text, Task { text: "Send it".into(), ..before.clone() });
        let owner = change(&pool, id, Change { owner: Some(Some(name("Speaker 2"))), for_whom: Some(None), ..Default::default() }).await;
        assert_eq!((owner.owner.as_ref().unwrap().name.as_str(), owner.for_whom.as_ref()), ("Speaker 2", None));
        // It is that speaker, and not only these words
        add_names(&pool, "m", &[("spk_1", "anna")]).await;
        assert_eq!(all(&pool).await[0].owner.as_ref().unwrap().name, "Anna");
        assert_eq!(change(&pool, id, Change { owner: Some(None), ..Default::default() }).await.owner, None);

        // Whoever chooses a day, or none, does not want to read "by Friday" any more
        let day = change(&pool, id, Change { due_on: Some(day("2027-01-11")), ..Default::default() }).await;
        assert_eq!((day.due_on.as_deref(), day.due_words), (Some("2027-01-11"), None));
        assert_eq!(change(&pool, id, Change { due_on: Some(None), ..Default::default() }).await.due_on, None);

        let gone = |owner| Change { id: id.into(), text: Some("Other".into()), owner: Some(Some(owner)), ..Default::default() };
        assert!(matches!(TasksRepository::change(&pool, &gone(Whose::Person { id: "gone".into() })).await, Err(sqlx::Error::RowNotFound)));
        assert_eq!(all(&pool).await[0].text, "Send it");
        assert_eq!(TasksRepository::change(&pool, &Change { id: "gone".into(), ..Default::default() }).await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_task_is_done_removed_and_comes_back() {
        let pool = database().await;
        put_task(&pool, "a", "m", "spk_0").await;
        let set = |state| {
            let pool = pool.clone();
            async move { TasksRepository::set_state(&pool, "a", state).await.unwrap().unwrap() }
        };
        let done = set(State::Done).await;
        assert!(done.done_at.is_some());
        assert_eq!(set(State::Removed).await.done_at, done.done_at);
        assert!(all(&pool).await.is_empty() && of_meeting(&pool).await.is_empty());
        assert_eq!(set(State::Done).await, done);
        let open = set(State::Open).await;
        assert_eq!((open.state, open.done_at), (State::Open, None));
        assert_eq!(TasksRepository::set_state(&pool, "gone", State::Done).await.unwrap(), None);

        let reminded = TasksRepository::set_reminder(&pool, "a", "x-1").await.unwrap().unwrap();
        assert!(reminded.is_in_reminders && !open.is_in_reminders);
    }

    #[tokio::test]
    async fn the_newest_meeting_comes_first_and_old_ones_that_are_done_are_left_out() {
        let pool = database().await;
        add_meeting(&pool, "n").await;
        // Older versions wrote the time in another way
        sqlx::query("UPDATE meetings SET created_at = '2026-12-20 12:00:00' WHERE id = 'n'").execute(&pool).await.unwrap();
        for (id, meeting, said_at, created) in [
            ("first", "m", Some(5.0), "2027-01-01"), ("last", "m", Some(20.0), "2027-01-01"), ("by hand", "m", None, "2026-12-20"), ("newer", "n", Some(9.0), "2026-12-20"),
        ] {
            put_task(&pool, id, meeting, "spk_0").await;
            sqlx::query("UPDATE tasks SET said_at = ?, created_at = ? WHERE id = ?").bind(said_at).bind(created).bind(id).execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO tasks (id, text, created_at, updated_at) VALUES ('newest', '', '2026-12-21T09:00:00+00:00', ''), ('oldest', '', '2026-12-01T09:00:00+00:00', '')").execute(&pool).await.unwrap();
        let ids = |tasks: Vec<Task>| tasks.into_iter().map(|task| task.id).collect::<Vec<_>>();
        assert_eq!(ids(all(&pool).await), ["newest", "newer", "first", "last", "by hand", "oldest"]);

        for (id, days) in [("first", 89), ("last", 91)] {
            sqlx::query("UPDATE tasks SET state = 'done', done_at = ? WHERE id = ?").bind(Utc::now() - Duration::days(days)).bind(id).execute(&pool).await.unwrap();
        }
        assert_eq!(ids(all(&pool).await), ["newest", "newer", "first", "by hand", "oldest"]);
        // The page of the meeting has all of them
        assert_eq!(ids(of_meeting(&pool).await), ["first", "last", "by hand"]);
    }

    #[tokio::test]
    async fn a_task_leads_to_the_line_that_is_there_now() {
        let pool = database().await;
        find(&pool, &[found("Call the client", "Speaker 2", 2)]).await;
        let task = all(&pool).await.remove(0);
        assert_eq!((task.said_at, task.quote.as_deref(), task.line_id.as_deref()), (Some(10.0), Some("And I call the client."), Some("line-1")));
        // Each of these is the whole text: the ID of a line, when it begins and ends, and what is said. First the line that is meant
        for lines in [
            // The model was a little later
            &[("x", 10.3, Some(15.0), ""), ("a", 0.0, Some(9.0), ""), ("b", 20.0, Some(25.0), "")][..],
            // Everything is one line now, and the next one is nearer
            &[("x", 0.0, Some(30.0), ""), ("a", 12.0, Some(13.0), "")],
            // Somebody says "Yes" in the middle of a long line
            &[("x", 10.0, Some(11.0), ""), ("a", 0.0, Some(30.0), "")],
            // Two speakers in one subtitle
            &[("x", 10.0, None, "And I call the client."), ("a", 10.0, None, "Fine.")],
        ] {
            sqlx::query("DELETE FROM transcripts").execute(&pool).await.unwrap();
            for (id, start, end, text) in lines.iter().rev() {
                sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time) VALUES (?, 'm', ?, '', ?, ?)")
                    .bind(id).bind(text).bind(start).bind(end).execute(&pool).await.unwrap();
            }
            assert_eq!(all(&pool).await[0].line_id.as_deref(), Some("x"), "{lines:?}");
        }
        // An imported text without times
        sqlx::query("UPDATE transcripts SET audio_start_time = NULL").execute(&pool).await.unwrap();
        assert_eq!(all(&pool).await[0].line_id, None);
        sqlx::query("UPDATE tasks SET said_at = NULL").execute(&pool).await.unwrap();
        assert_eq!(all(&pool).await[0].line_id.as_deref(), Some("x"));
        // Written by hand
        sqlx::query("UPDATE tasks SET quote = NULL").execute(&pool).await.unwrap();
        assert_eq!(all(&pool).await[0].line_id, None);
    }

    #[tokio::test]
    async fn a_new_search_keeps_what_the_user_has_touched() {
        let pool = database().await;
        add_names(&pool, "m", &[("spk_0", "anna")]).await;
        find(&pool, &[
            found("Send the draft", "Anna", 1), found("Call the client", "Speaker 2", 2), found("Good idea about lunch", "Speaker 3", 3),
            found("Write the invoice", "Anna", 1), found("Water the flowers", "Anna", 1), found("Order new chairs", "Speaker 3", 3),
        ]).await;
        let ids: Vec<String> = all(&pool).await.into_iter().map(|task| task.id).collect();
        let id = |text: &str, tasks: &[Task]| tasks.iter().find(|task| task.text == text).map(|task| task.id.clone());
        let tasks = all(&pool).await;
        TasksRepository::set_state(&pool, &id("Call the client", &tasks).unwrap(), State::Done).await.unwrap();
        TasksRepository::set_state(&pool, &id("Good idea about lunch", &tasks).unwrap(), State::Removed).await.unwrap();
        TasksRepository::set_reminder(&pool, &id("Send the draft", &tasks).unwrap(), "x-1").await.unwrap();
        // In words that no model would find, and for somebody whom it does not mean
        change(&pool, &id("Write the invoice", &tasks).unwrap(), Change { text: Some("Money!".into()), ..Default::default() }).await;
        change(&pool, &id("Water the flowers", &tasks).unwrap(), Change { owner: Some(Some(Whose::User)), ..Default::default() }).await;
        TasksRepository::add(&pool, "Buy coffee", Some("m"), Some(&Whose::User), None).await.unwrap();
        let material = TasksRepository::material(&pool, "m").await.unwrap();
        let mut kept: Vec<_> = material.kept.iter().map(|task| task.text.as_str()).collect();
        kept.sort();
        assert_eq!(kept, ["Buy coffee", "Call the client", "Good idea about lunch", "Money!", "Send the draft", "Water the flowers"]);

        // The lines are a little other ones, as a model finds them
        find(&pool, &[
            found("Send the draft of the contract", "Anna", 2), found("Call our client", "Speaker 2", 3), found("An idea about lunch", "Speaker 3", 2),
            found("Write an invoice", "Anna", 2), found("Water flowers", "Anna", 2), found("Buy some coffee", "you", 3), found("Invite Carol", "Carol", 99),
        ]).await;
        let now = all(&pool).await;
        let expected = [
            ("Send the draft", Some("Anna")), ("Call the client", Some("Speaker 2")), ("Money!", Some("Anna")),
            ("Water the flowers", Some("You")), ("Buy coffee", Some("You")), ("Invite Carol", Some("Carol")),
        ];
        let mut told = told(&now);
        told.sort();
        let mut sorted = expected.to_vec();
        sorted.sort();
        assert_eq!(told, sorted);
        assert!(now.iter().find(|task| task.text == "Send the draft").unwrap().is_in_reminders);
        // What was not found again is gone
        assert!(!ids.contains(&id("Invite Carol", &now).unwrap()));
        assert_eq!(now.iter().find(|task| task.text == "Invite Carol").unwrap().line_id, None);
        // Nobody has touched this one. It is the same task as before, in the words and at the line of now
        find(&pool, &[found("Invite Carol to lunch", "Carol", 2)]).await;
        let before = now.iter().find(|task| task.text == "Invite Carol").unwrap();
        let invite = all(&pool).await.into_iter().find(|task| task.text == "Invite Carol to lunch").unwrap();
        assert_eq!((&invite.id, &invite.created_at, invite.line_id.as_deref()), (&before.id, &before.created_at, Some("line-1")));
    }

    /// Nobody would learn that a task is missing
    #[tokio::test]
    async fn a_task_that_is_only_alike_is_not_left_out() {
        let pool = database().await;
        add_line(&pool, "m", "line-3", "And the other invoice too.", 30.0, "spk_0").await;
        let (anna, boris) = (found("Send the invoice to Anna", "You", 1), found("Send the invoice to Boris", "You", 1));
        find(&pool, std::slice::from_ref(&anna)).await;
        let id = all(&pool).await.remove(0).id;
        TasksRepository::set_state(&pool, &id, State::Done).await.unwrap();
        // The model finds the second one only now
        find(&pool, &[anna, boris.clone()]).await;
        let texts = |tasks: &[Task]| tasks.iter().map(|task| (task.text.clone(), task.is_in_reminders)).collect::<Vec<_>>();
        assert_eq!(texts(&all(&pool).await), [("Send the invoice to Anna".into(), false), ("Send the invoice to Boris".into(), false)]);

        // And what is in Reminders does not give its place to it
        let pool = database().await;
        find(&pool, &[boris]).await;
        TasksRepository::set_reminder(&pool, &all(&pool).await[0].id, "x-1").await.unwrap();
        find(&pool, &[found("Send the invoice to Carol", "You", 2)]).await;
        assert_eq!(texts(&all(&pool).await), [("Send the invoice to Boris".into(), true), ("Send the invoice to Carol".into(), false)]);
    }

    #[tokio::test]
    async fn the_one_that_stays_of_two_does_not_go_with_the_other_one() {
        for [open, removed, new] in [
            ["Отправить черновик договора клиенту", "Отправить Борису черновик договора", "Отправить Борису черновик договора"],
            ["Send the draft to Boris Petrov", "Send Boris the draft of the contract", "Send the contract draft to Boris"],
        ] {
            let pool = database().await;
            find(&pool, &[found(open, "You", 1), found(removed, "You", 1)]).await;
            let before = all(&pool).await;
            let copy = before.iter().find(|task| task.text == removed).unwrap();
            TasksRepository::set_state(&pool, &copy.id, State::Removed).await.unwrap();
            // In the words of the one that is removed
            find(&pool, &[found(new, "You", 1)]).await;
            let now = all(&pool).await;
            assert_eq!(told(&now), [(open, Some("You"))]);
            assert!(before.iter().any(|task| task.id == now[0].id));
        }

        // The same if the other one is done: its person is the better match for the new one
        let pool = database().await;
        find(&pool, &[found("Call Anna about the invoice", "You", 1), found("Send the invoice to Anna", "", 2)]).await;
        let tasks = all(&pool).await;
        TasksRepository::set_state(&pool, &tasks.iter().find(|task| task.text.starts_with("Call")).unwrap().id, State::Done).await.unwrap();
        find(&pool, &[found("Send the invoice to Anna", "You", 2)]).await;
        assert!(all(&pool).await.iter().any(|task| task.text == "Send the invoice to Anna" && task.state == State::Open));

        // These were never the same. So the one that is removed stays away, and the other one goes if it is not found again
        let pool = database().await;
        let both = [found("Send the invoice to Anna", "You", 1), found("Send the invoice to Boris", "You", 1)];
        find(&pool, &both).await;
        let tasks = all(&pool).await;
        TasksRepository::set_state(&pool, &tasks.iter().find(|task| task.text.ends_with("Boris")).unwrap().id, State::Removed).await.unwrap();
        find(&pool, &both).await;
        assert_eq!(told(&all(&pool).await), [("Send the invoice to Anna", Some("You"))]);
        find(&pool, &both[1..]).await;
        assert!(all(&pool).await.is_empty());
    }

    #[tokio::test]
    async fn tasks_that_are_alike_do_not_take_the_place_of_each_other() {
        let pool = database().await;
        let both = [found("Send the report to Anna", "You", 1), found("Send the report to Boris", "You", 1)];
        find(&pool, &both).await;
        let tasks = all(&pool).await;
        let anna = &tasks.iter().find(|task| task.text.ends_with("Anna")).unwrap().id;
        TasksRepository::set_state(&pool, anna, State::Done).await.unwrap();
        // Also if the model obeys and does not repeat the one that is done
        for found in [&both[..], &both[1..]] {
            find(&pool, found).await;
            let now = all(&pool).await;
            assert_eq!(now.iter().map(|task| (&task.id, &task.text)).collect::<Vec<_>>(), tasks.iter().map(|task| (&task.id, &task.text)).collect::<Vec<_>>());
        }

        // The same work of two people
        let pool = database().await;
        let both = [found("Send the report", "Speaker 1", 1), found("Send the report", "Speaker 2", 1)];
        find(&pool, &both).await;
        let first = all(&pool).await.into_iter().find(|task| task.owner.as_ref().unwrap().name == "Speaker 1").unwrap();
        TasksRepository::set_state(&pool, &first.id, State::Removed).await.unwrap();
        find(&pool, &both).await;
        assert_eq!(told(&all(&pool).await), [("Send the report", Some("Speaker 2"))]);

        // One of two was removed, because it was there twice. The other one stays
        let pool = database().await;
        let twice = [found("Send the report", "Speaker 1", 1), found("Send the report", "Speaker 1", 1)];
        find(&pool, &twice).await;
        TasksRepository::set_state(&pool, &all(&pool).await[0].id, State::Removed).await.unwrap();
        find(&pool, &twice).await;
        assert_eq!(all(&pool).await.len(), 1);
    }

    #[tokio::test]
    async fn a_speaker_who_got_a_name_during_the_search_has_it_in_the_task() {
        let pool = database().await;
        let material = TasksRepository::material(&pool, "m").await.unwrap();
        let _ = say_who(&pool, "m", "spk_0", &Who::Person { id: "anna".into() }).await.unwrap();
        // And this one was the same as another one
        sqlx::query("UPDATE transcripts SET speaker = 'spk_0' WHERE speaker = 'spk_2'").execute(&pool).await.unwrap();
        let found = [found("Send the draft", "Speaker 1", 1), found("Call the client", "Anna", 2), found("Order chairs", "Speaker 3", 3)];
        assert!(TasksRepository::put_together(&pool, &material, &found).await.unwrap());
        assert_eq!(told(&all(&pool).await), [("Send the draft", Some("Anna")), ("Call the client", Some("Anna")), ("Order chairs", Some("Anna"))]);
        // It is that speaker, and not only the name
        assert!(owners(&pool).await.iter().all(|owner| owner.ends_with(" spk_0 Anna (anna)")));
        // Nobody was called so
        assert!(Link::meant_then("Carol", &material, &[None, None, None], &[]).unwrap().key.is_none());
    }

    #[tokio::test]
    async fn a_result_for_another_text_is_thrown_away() {
        let pool = database().await;
        find(&pool, &[found("Send the draft", "Speaker 1", 1)]).await;
        let material = TasksRepository::material(&pool, "m").await.unwrap();
        let other = [found("Order chairs", "Speaker 3", 3)];
        let put = || TasksRepository::put_together(&pool, &material, &other);
        // The meeting goes on
        add_line(&pool, "m", "line-3", "One more thing.", 30.0, "spk_0").await;
        assert!(!put().await.unwrap());
        // It was transcribed again: as many lines, and the same words
        sqlx::query("DELETE FROM transcripts WHERE id = 'line-3'").execute(&pool).await.unwrap();
        sqlx::query("UPDATE transcripts SET id = 'new' WHERE id = 'line-2'").execute(&pool).await.unwrap();
        assert!(!put().await.unwrap());
        assert_eq!(told(&all(&pool).await), [("Send the draft", Some("Speaker 1"))]);
        sqlx::query("UPDATE transcripts SET id = 'line-2' WHERE id = 'new'").execute(&pool).await.unwrap();
        assert!(put().await.unwrap());
        assert_eq!(told(&all(&pool).await), [("Order chairs", Some("Speaker 3"))]);

        assert!(MeetingsRepository::delete_meeting(&pool, "m").await.unwrap());
        assert!(!put().await.unwrap());
        let mut connection = pool.acquire().await.unwrap();
        TasksRepository::search_ended(&mut connection, "m", Some("Too long")).await.unwrap();
        assert_eq!(TasksRepository::last_search(&mut connection, "m").await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_text_without_times_has_its_tasks_too() {
        let pool = database().await;
        sqlx::query("UPDATE transcripts SET audio_start_time = NULL, audio_end_time = NULL").execute(&pool).await.unwrap();
        find(&pool, &[found("Call the client", "Speaker 2", 2)]).await;
        let task = all(&pool).await.remove(0);
        assert_eq!((task.said_at, task.line_id.as_deref()), (None, Some("line-1")));
    }

    #[test]
    fn a_text_is_one_line() {
        assert_eq!(text_of(" Call\n  Anna\t").unwrap(), "Call Anna");
        assert!(text_of(&"я".repeat(500)).is_ok() && text_of(&"я".repeat(501)).is_err() && text_of(" \n").is_err());
    }
}
