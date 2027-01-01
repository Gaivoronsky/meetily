//! People: a speaker of a meeting who has a name leads to a person, who can be in many meetings.

use super::task::TasksRepository;
use super::voice::{AnswersRepository, State, VoicesRepository};
use crate::claude::meetings::{parse_time, LINE_ORDER};
use crate::claude::search::Query;
use crate::voices::Gone;
use futures_util::TryStreamExt;
use serde::Serialize;
use sqlx::{SqliteConnection, SqlitePool};
use std::cmp::Reverse;

#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// Those in which the person said something
    pub meetings: i64,
    /// Seconds of speech in all of them
    pub seconds: f64,
    /// When the newest of them began: RFC 3339 in local time, or `None` if the database has no readable date
    pub last: Option<String>,
}

/// A line of a transcript
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Remark {
    pub id: String,
    pub text: String,
    /// Seconds from the beginning of the meeting. Imported texts can be without times.
    pub start: Option<f64>,
}

/// A meeting in which a person said something
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PersonMeeting {
    pub id: String,
    pub title: String,
    /// Like `Person::last`
    pub started: Option<String>,
    /// Seconds of speech of the person there, also of remarks that a search has not found
    pub seconds: f64,
    pub remarks: Vec<Remark>,
}

/// Names of the two sides of a call
const SIDES: [&str; 4] = ["you", "me", "them", "others"];

/// Whether a speaker with this name is somebody, without regard to capitals. The migration that adds people has the same
/// rule for older names, and so has `isPerson` in people.ts.
pub fn is_person(name: &str) -> bool {
    let name = name.trim().to_ascii_lowercase();
    let is_numbered = name.strip_prefix("speaker ").is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()));
    !name.is_empty() && !SIDES.contains(&name.as_str()) && !is_numbered
}

pub struct PeopleRepository;

impl PeopleRepository {
    /// Whoever was in the newest meeting comes first, people without meetings are at the end.
    pub async fn list(pool: &SqlitePool) -> Result<Vec<Person>, sqlx::Error> {
        // As dates, because older versions wrote them in another way. `last` is of the row with the MAX, SQLite promises that.
        let mut people: Vec<Person> = sqlx::query_as(
            "SELECT p.id, p.name, COUNT(DISTINCT t.meeting_id) AS meetings, COALESCE(SUM(t.duration), 0.0) AS seconds,
                    m.created_at AS last, MAX(julianday(m.created_at)) AS day
             FROM people p
             LEFT JOIN meeting_speakers s ON s.person_id = p.id
             LEFT JOIN transcripts t ON t.meeting_id = s.meeting_id AND t.speaker = s.speaker_key
             LEFT JOIN meetings m ON m.id = t.meeting_id
             GROUP BY p.id
             ORDER BY day DESC, p.name, p.id",
        )
        .fetch_all(pool)
        .await?;
        for person in &mut people {
            person.last = person.last.as_deref().and_then(parse_time).map(|time| time.to_rfc3339());
        }
        Ok(people)
    }

    /// `None` if there is nobody with this ID any more
    pub async fn name_of(pool: &SqlitePool, id: &str) -> Result<Option<String>, sqlx::Error> {
        sqlx::query_scalar("SELECT name FROM people WHERE id = ?").bind(id).fetch_optional(pool).await
    }

    /// What a person said, the newest meeting first and those without a date last. Only remarks with all words of the
    /// query, and only meetings that have some. Empty if the person does not exist.
    pub async fn meetings(pool: &SqlitePool, id: &str, query: &Query) -> Result<Vec<PersonMeeting>, sqlx::Error> {
        let sql = format!(
            "SELECT m.id, m.title, m.created_at, COALESCE(t.duration, 0.0), t.id, t.transcript, t.audio_start_time
             FROM meeting_speakers s
             JOIN transcripts t ON t.meeting_id = s.meeting_id AND t.speaker = s.speaker_key
             JOIN meetings m ON m.id = s.meeting_id
             WHERE s.person_id = ?
             ORDER BY m.id, {LINE_ORDER}"
        );
        let mut lines = sqlx::query_as::<_, (String, String, String, f64, String, String, Option<f64>)>(&sql).bind(id).fetch(pool);
        let mut meetings: Vec<PersonMeeting> = Vec::new();
        while let Some((meeting_id, title, created_at, seconds, id, text, start)) = lines.try_next().await? {
            if meetings.last().map(|last| &last.id) != Some(&meeting_id) {
                let started = parse_time(&created_at).map(|time| time.to_rfc3339());
                meetings.push(PersonMeeting { id: meeting_id, title, started, seconds: 0.0, remarks: Vec::new() });
            }
            let Some(meeting) = meetings.last_mut() else { continue };
            meeting.seconds += seconds;
            let text = text.trim();
            if !text.is_empty() && query.matches_all(text) {
                meeting.remarks.push(Remark { id, text: text.to_string(), start });
            }
        }
        meetings.retain(|meeting| !meeting.remarks.is_empty());
        meetings.sort_by_cached_key(|meeting| Reverse(meeting.started.as_deref().and_then(parse_time)));
        Ok(meetings)
    }

    /// Whoever has this name, or somebody new. `None` for names like "You". Of several people with the same name it is
    /// the one who was in a meeting last.
    pub async fn find_or_add(connection: &mut SqliteConnection, name: &str) -> Result<Option<String>, sqlx::Error> {
        Self::find_or_add_near(connection, name, &[], &[]).await
    }

    /// Like `find_or_add`, but for a speaker of a meeting. `here` are the people of the meeting, and `said` is what is said
    /// about the voice of the speaker. Of several people with this name whoever Tandem asks about comes first, and whoever
    /// the user has refused comes last, both without regard to capitals. Of the others those with exactly this name come
    /// first, then those in `here`, in this order.
    pub async fn find_or_add_near(connection: &mut SqliteConnection, name: &str, here: &[&str], said: &[(String, State)]) -> Result<Option<String>, sqlx::Error> {
        let name = name.trim();
        if !is_person(name) {
            return Ok(None);
        }
        let mut people: Vec<(String, String)> = sqlx::query_as(
            "SELECT p.id, p.name FROM people p
             LEFT JOIN meeting_speakers s ON s.person_id = p.id
             LEFT JOIN meetings m ON m.id = s.meeting_id
             GROUP BY p.id
             ORDER BY MAX(julianday(m.created_at)) DESC, p.id",
        )
        .fetch_all(&mut *connection)
        .await?;
        // Not in SQLite, which knows small and capital letters only in ASCII
        let small = name.to_lowercase();
        people.retain(|(_, known)| known.to_lowercase() == small);
        let by_voice = |id: &String| match said.iter().find(|(person, _)| person == id) {
            Some((_, State::Named | State::Ask)) => 0,
            None => 1,
            Some((_, State::Refused)) => 2,
        };
        let place = |id: &String| here.iter().position(|known| known == id).unwrap_or(here.len());
        // Of equal ones the first
        match people.into_iter().min_by_key(|(id, known)| (by_voice(id), known != name, place(id))) {
            Some((id, _)) => Ok(Some(id)),
            None => Self::add(connection, name).await.map(Some),
        }
    }

    /// Somebody new, also if others have this name. The name has to be one of a person, see `is_person`.
    pub async fn add(connection: &mut SqliteConnection, name: &str) -> Result<String, sqlx::Error> {
        let (id, now) = (format!("person-{}", uuid::Uuid::new_v4().simple()), chrono::Utc::now());
        sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES (?, ?, ?, ?)")
            .bind(&id)
            .bind(name.trim())
            .bind(now)
            .bind(now)
            .execute(connection)
            .await?;
        Ok(id)
    }

    /// Gives the meetings whose text is another one now. The name has to be one of a person, see `is_person`. Others can
    /// have it too: they stay other people.
    pub async fn rename(pool: &SqlitePool, id: &str, name: &str) -> Result<Vec<String>, sqlx::Error> {
        let name = name.trim();
        if !is_person(name) {
            return Err(sqlx::Error::Protocol("This is not the name of a person".to_string()));
        }
        let mut transaction = pool.begin().await?;
        // First, because a transaction that begins with reading fails if someone else writes before it does
        let renamed = sqlx::query("UPDATE people SET name = ?1, updated_at = ?2 WHERE id = ?3 AND name <> ?1")
            .bind(name)
            .bind(chrono::Utc::now())
            .bind(id)
            .execute(&mut *transaction)
            .await?;
        if renamed.rows_affected() == 0 {
            // It is the same name, or nobody
            sqlx::query("SELECT id FROM people WHERE id = ?").bind(id).fetch_one(&mut *transaction).await?;
            return Ok(Vec::new());
        }
        let meetings = Self::write_name(&mut transaction, id, name).await?;
        transaction.commit().await?;
        Ok(meetings)
    }

    /// Both are `into` from now on. Their speakers are not joined: a meeting with both keeps two. Gives the meetings whose
    /// text is another one now, and the samples of their voices that are too many for one person.
    pub async fn merge(pool: &SqlitePool, from: &str, into: &str) -> Result<(Vec<String>, Gone), sqlx::Error> {
        if from == into {
            return Ok((Vec::new(), Gone::default()));
        }
        let mut transaction = pool.begin().await?;
        // First, for the same reason as in `rename`
        let name: String = sqlx::query_scalar("UPDATE people SET updated_at = ? WHERE id = ? RETURNING name")
            .bind(chrono::Utc::now())
            .bind(into)
            .fetch_one(&mut *transaction)
            .await?;
        let meetings = Self::write_name(&mut transaction, from, &name).await?;
        AnswersRepository::join_people(&mut transaction, from, into).await?;
        sqlx::query("UPDATE meeting_speakers SET person_id = ? WHERE person_id = ?").bind(into).bind(from).execute(&mut *transaction).await?;
        TasksRepository::join_people(&mut transaction, from, into).await?;
        let samples = VoicesRepository::join_people(&mut transaction, from, into).await?;
        let gone = sqlx::query("DELETE FROM people WHERE id = ?").bind(from).execute(&mut *transaction).await?;
        if gone.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }
        transaction.commit().await?;
        Ok((meetings, samples))
    }

    /// The names in the meetings and in the tasks stay, as text. Whoever is gone already is no error. Gives the samples of
    /// the voice.
    pub async fn delete(pool: &SqlitePool, id: &str) -> Result<Gone, sqlx::Error> {
        let mut transaction = pool.begin().await?;
        let samples = VoicesRepository::delete_of_person(&mut transaction, id).await?;
        TasksRepository::keep_name(&mut transaction, id).await?;
        sqlx::query("DELETE FROM people WHERE id = ?").bind(id).execute(&mut *transaction).await?;
        transaction.commit().await?;
        Ok(samples)
    }

    /// Into all meetings of this person. Gives those that had another name.
    async fn write_name(connection: &mut SqliteConnection, id: &str, name: &str) -> Result<Vec<String>, sqlx::Error> {
        let mut meetings: Vec<String> = sqlx::query_scalar(
            "UPDATE meeting_speakers SET display_name = ?1 WHERE person_id = ?2 AND display_name <> ?1 RETURNING meeting_id",
        )
        .bind(name)
        .bind(id)
        .fetch_all(connection)
        .await?;
        // Several speakers of a meeting can be this person
        meetings.sort();
        meetings.dedup();
        Ok(meetings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::manager::MIGRATIONS;
    use crate::database::repositories::voice::made_up;
    use sqlx::migrate::Migrator;

    /// A database from before there were people
    async fn earlier() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        let known = MIGRATIONS.iter().filter(|migration| migration.version < 20270502000000);
        Migrator { migrations: known.cloned().collect(), ..Migrator::DEFAULT }.run(&pool).await.unwrap();
        pool
    }

    /// The speakers are spk_0, spk_1 and so on, and each of them says one line of 5 seconds
    async fn add_meeting(pool: &SqlitePool, id: &str, begun: &str, names: &[&str]) {
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, 'Test', ?, '')").bind(id).bind(begun).execute(pool).await.unwrap();
        for (index, name) in names.iter().enumerate() {
            let key = format!("spk_{index}");
            sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES (?, ?, ?)").bind(id).bind(&key).bind(name).execute(pool).await.unwrap();
            add_line(pool, id, &key).await;
        }
    }

    async fn add_line(pool: &SqlitePool, meeting: &str, key: &str) {
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, duration, speaker) VALUES (lower(hex(randomblob(16))), ?, 'text', '', 5, ?)")
            .bind(meeting).bind(key).execute(pool).await.unwrap();
    }

    async fn keys_of(pool: &SqlitePool, meeting: &str) -> Vec<String> {
        sqlx::query_scalar("SELECT speaker FROM transcripts WHERE meeting_id = ? ORDER BY speaker").bind(meeting).fetch_all(pool).await.unwrap()
    }

    async fn display_name(pool: &SqlitePool, meeting: &str, key: &str) -> String {
        sqlx::query_scalar("SELECT display_name FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?").bind(meeting).bind(key).fetch_one(pool).await.unwrap()
    }

    /// Meeting, speaker and the name of the person
    async fn links(pool: &SqlitePool) -> Vec<(String, String, Option<String>)> {
        sqlx::query_as("SELECT s.meeting_id, s.speaker_key, p.name FROM meeting_speakers s LEFT JOIN people p ON p.id = s.person_id ORDER BY 1, 2").fetch_all(pool).await.unwrap()
    }

    #[tokio::test]
    async fn names_that_were_given_become_people() {
        let pool = earlier().await;
        add_meeting(&pool, "a", "2026-11-02T09:00:00Z", &["Anna", "Anna", "You"]).await;
        add_meeting(&pool, "b", "2026-12-20T09:00:00Z", &[" Anna ", "Boris", "Speaker 12", "Them"]).await;
        MIGRATIONS.run(&pool).await.unwrap();

        let people = PeopleRepository::list(&pool).await.unwrap();
        assert_eq!(people.iter().map(|p| (p.name.as_str(), p.meetings)).collect::<Vec<_>>(), [("Anna", 2), ("Boris", 1)]);
        let link = |meeting: &str, key: &str, name: Option<&str>| (meeting.to_string(), key.to_string(), name.map(str::to_string));
        let expected = [
            link("a", "spk_0", Some("Anna")), link("a", "spk_1", Some("Anna")), link("a", "spk_2", None),
            link("b", "spk_0", Some("Anna")), link("b", "spk_1", Some("Boris")), link("b", "spk_2", None), link("b", "spk_3", None),
        ];
        assert_eq!(links(&pool).await, expected);
        // Nothing was put together or rewritten
        assert_eq!(keys_of(&pool, "a").await, ["spk_0", "spk_1", "spk_2"]);
        assert_eq!(display_name(&pool, "b", "spk_0").await, " Anna ");
        // Names do not depend on people
        sqlx::query("DELETE FROM people").execute(&pool).await.unwrap();
        assert!(links(&pool).await.iter().all(|(_, _, person)| person.is_none()));
        assert_eq!(display_name(&pool, "b", "spk_1").await, "Boris");
    }

    // The test of `isPerson` in speakers.test.tsx has the same names: a new one belongs there too
    const SOMEBODY: [&str; 14] = [
        "Anna", "Анна", "anna", "Boris", "Boris\u{a0}", "\u{202f}Vera", "Meg", "Them all", "Speaker", "Speaker2", "Speaker Anna", "Speaker 2 Anna",
        "Speaker 2 (Anna)", "speaker two",
    ];
    const NOBODY: [&str; 20] = [
        "You", "Me", "Them", "Others", "you", "ME", "tHEM", "others", "Speaker 1", "Speaker 12", "speaker 2", "SPEAKER 3", " You ", "You\t", "you\u{202f}",
        " Speaker 2 ", "Speaker 3\r\n", "", "  ", "\t",
    ];

    #[tokio::test]
    async fn the_update_and_the_app_agree_on_who_is_a_person() {
        assert_eq!(SOMEBODY.map(is_person), [true; 14]);
        assert_eq!(NOBODY.map(is_person), [false; 20]);

        let pool = earlier().await;
        add_meeting(&pool, "a", "2026-12-20T09:00:00Z", &[&SOMEBODY[..], &NOBODY[..]].concat()).await;
        MIGRATIONS.run(&pool).await.unwrap();
        let mut names: Vec<_> = PeopleRepository::list(&pool).await.unwrap().into_iter().map(|person| person.name).collect();
        names.sort();
        let mut expected = SOMEBODY.map(str::trim).to_vec();
        expected.sort();
        expected.dedup();
        assert_eq!(names, expected);
        assert_eq!(links(&pool).await.iter().filter(|(_, _, person)| person.is_some()).count(), SOMEBODY.len());
        // The text in the meeting stays as it is
        let key = format!("spk_{}", SOMEBODY.len() + 5);
        assert_eq!(display_name(&pool, "a", &key).await, "ME");
    }

    #[tokio::test]
    async fn the_update_leaves_out_the_same_white_space_as_the_app() {
        let spaces: Vec<char> = (char::MIN..=char::MAX).filter(|letter| letter.is_whitespace()).collect();
        let around = |name: &str| spaces.iter().map(|space| format!("{space}{name}{space}")).collect::<Vec<_>>();
        let (known, nobody) = (around("Anna"), around("You"));
        let pool = earlier().await;
        add_meeting(&pool, "a", "2026-12-20T09:00:00Z", &known.iter().chain(&nobody).map(String::as_str).collect::<Vec<_>>()).await;
        MIGRATIONS.run(&pool).await.unwrap();
        assert_eq!(PeopleRepository::list(&pool).await.unwrap().iter().map(|person| person.name.as_str()).collect::<Vec<_>>(), ["Anna"]);
        assert_eq!(links(&pool).await.iter().filter(|(_, _, person)| person.is_some()).count(), spaces.len());
    }

    #[tokio::test]
    async fn a_database_that_has_such_an_index_already_is_updated() {
        let pool = earlier().await;
        add_meeting(&pool, "a", "2026-12-20T09:00:00Z", &["Anna"]).await;
        for index in ["idx_transcripts_meeting_id ON transcripts(meeting_id)", "idx_meeting_speakers_person_id ON meeting_speakers(display_name)"] {
            sqlx::query(&format!("CREATE INDEX {index}")).execute(&pool).await.unwrap();
        }
        MIGRATIONS.run(&pool).await.unwrap();
        assert_eq!(PeopleRepository::list(&pool).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn people_of_the_newest_meeting_come_first() {
        let pool = earlier().await;
        // Older versions wrote the time in another way
        add_meeting(&pool, "morning", "2026-12-20T09:00:00.5+00:00", &["Anna", "Boris", "Boris"]).await;
        add_meeting(&pool, "noon", "2026-12-20 12:00:00", &["Maria", "Boris"]).await;
        add_meeting(&pool, "old", "2026-11-02T09:00:00Z", &["Anna", "Vera"]).await;
        add_line(&pool, "old", "spk_0").await;
        // Her line went to another speaker
        sqlx::query("DELETE FROM transcripts WHERE meeting_id = 'old' AND speaker = 'spk_1'").execute(&pool).await.unwrap();
        MIGRATIONS.run(&pool).await.unwrap();
        sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES ('new', 'Oleg', '', '')").execute(&pool).await.unwrap();

        let people = PeopleRepository::list(&pool).await.unwrap();
        // All in one form, and in local time
        let local = |time: &str| Some(chrono::DateTime::parse_from_rfc3339(time).unwrap().with_timezone(&chrono::Local).to_rfc3339());
        let (morning, noon) = (local("2026-12-20T09:00:00.5Z"), local("2026-12-20T12:00:00Z"));
        assert_eq!(
            people.into_iter().map(|p| (p.name, p.meetings, p.seconds, p.last)).collect::<Vec<_>>(),
            [("Boris", 2, 15.0, noon.clone()), ("Maria", 1, 5.0, noon), ("Anna", 2, 15.0, morning), ("Oleg", 0, 0.0, None), ("Vera", 0, 0.0, None)]
                .map(|(name, meetings, seconds, last)| (name.to_string(), meetings, seconds, last))
        );
        // A date that nobody can read is none
        sqlx::query("UPDATE meetings SET created_at = 'yesterday'").execute(&pool).await.unwrap();
        assert!(PeopleRepository::list(&pool).await.unwrap().iter().all(|person| person.last.is_none()));
    }

    /// With these meetings, and with a person for each name
    async fn with_people(meetings: &[(&str, &[&str])]) -> SqlitePool {
        let pool = earlier().await;
        for (id, names) in meetings {
            add_meeting(&pool, id, "2026-12-20T09:00:00Z", names).await;
        }
        MIGRATIONS.run(&pool).await.unwrap();
        pool
    }

    async fn id_of(pool: &SqlitePool, name: &str) -> String {
        sqlx::query_scalar("SELECT id FROM people WHERE name = ?").bind(name).fetch_one(pool).await.unwrap()
    }

    /// Meeting, speaker, the name there and the person
    async fn speakers(pool: &SqlitePool) -> Vec<(String, String, String, Option<String>)> {
        sqlx::query_as("SELECT meeting_id, speaker_key, display_name, person_id FROM meeting_speakers ORDER BY 1, 2").fetch_all(pool).await.unwrap()
    }

    /// The names in all meetings
    async fn names(pool: &SqlitePool) -> Vec<String> {
        speakers(pool).await.into_iter().map(|(_, _, name, _)| name).collect()
    }

    /// Everything that is written about people
    async fn entries(pool: &SqlitePool) -> Vec<(String, String, String, String)> {
        sqlx::query_as("SELECT id, name, created_at, updated_at FROM people ORDER BY id").fetch_all(pool).await.unwrap()
    }

    #[tokio::test]
    async fn a_new_name_is_in_all_meetings() {
        let pool = with_people(&[("a", &["Ana", "Boris", "Ana"]), ("b", &["You", "Ana"]), ("c", &["Boris"])]).await;
        let (anna, boris) = (id_of(&pool, "Ana").await, id_of(&pool, "Boris").await);
        // Each meeting once, also if two of its speakers are this person
        assert_eq!(PeopleRepository::rename(&pool, &anna, " Anna ").await.unwrap(), ["a", "b"]);
        assert_eq!(names(&pool).await, ["Anna", "Boris", "Anna", "You", "Anna", "Boris"]);
        assert_eq!((id_of(&pool, "Anna").await, id_of(&pool, "Boris").await), (anna.clone(), boris.clone()));

        let before = (entries(&pool).await, speakers(&pool).await);
        for name in ["", " ", "You", " Them ", "Speaker 2"] {
            assert!(PeopleRepository::rename(&pool, &anna, name).await.is_err(), "{name}");
        }
        assert!(matches!(PeopleRepository::rename(&pool, "gone", "Maria").await, Err(sqlx::Error::RowNotFound)));
        // The same name is no change
        assert!(PeopleRepository::rename(&pool, &anna, " Anna").await.unwrap().is_empty());
        assert_eq!((entries(&pool).await, speakers(&pool).await), before);

        // Other capitals are one, and somebody else can have the name
        assert_eq!(PeopleRepository::rename(&pool, &anna, "ANNA").await.unwrap(), ["a", "b"]);
        assert_eq!(PeopleRepository::rename(&pool, &boris, "ANNA").await.unwrap(), ["a", "c"]);
        assert_eq!(names(&pool).await, ["ANNA", "ANNA", "ANNA", "You", "ANNA", "ANNA"]);
        assert_eq!(entries(&pool).await.len(), 2);
    }

    #[tokio::test]
    async fn two_people_become_one() {
        let pool = with_people(&[("a", &["Anna", "Boris"]), ("b", &["Boris", "Maria", "Boris"]), ("c", &["Anna"])]).await;
        let (anna, boris, maria) = (id_of(&pool, "Anna").await, id_of(&pool, "Boris").await, id_of(&pool, "Maria").await);
        let before = (entries(&pool).await, speakers(&pool).await);
        for (from, into) in [(&*boris, "gone"), ("gone", &*anna)] {
            assert!(matches!(PeopleRepository::merge(&pool, from, into).await, Err(sqlx::Error::RowNotFound)));
        }
        assert_eq!(PeopleRepository::merge(&pool, &anna, &anna).await.unwrap(), (Vec::new(), Gone::default()));
        assert_eq!((entries(&pool).await, speakers(&pool).await), before);

        assert_eq!(PeopleRepository::merge(&pool, &boris, &anna).await.unwrap().0, ["a", "b"]);
        // The meeting with both still has two speakers
        let speaker = |meeting: &str, key: &str, name: &str, person: &str| (meeting.to_string(), key.to_string(), name.to_string(), Some(person.to_string()));
        let expected = [
            speaker("a", "spk_0", "Anna", &anna), speaker("a", "spk_1", "Anna", &anna),
            speaker("b", "spk_0", "Anna", &anna), speaker("b", "spk_1", "Maria", &maria), speaker("b", "spk_2", "Anna", &anna),
            speaker("c", "spk_0", "Anna", &anna),
        ];
        assert_eq!(speakers(&pool).await, expected);
        assert_eq!(keys_of(&pool, "a").await, ["spk_0", "spk_1"]);
        let people = PeopleRepository::list(&pool).await.unwrap();
        let mut people: Vec<_> = people.iter().map(|person| (person.name.as_str(), person.meetings, person.seconds)).collect();
        people.sort_by_key(|(name, ..)| *name);
        assert_eq!(people, [("Anna", 3, 25.0), ("Maria", 1, 5.0)]);
    }

    #[tokio::test]
    async fn tasks_follow_their_people() {
        use crate::database::repositories::task::made_up::{database, owners, put_task};
        use crate::database::repositories::task::{Change, TasksRepository, Whose};
        let pool = database().await;
        made_up::add_people(&pool, &["carol"]).await;
        made_up::add_names(&pool, "m", &[("spk_0", "boris")]).await;
        put_task(&pool, "a", "m", "spk_0").await;
        for (id, person) in [("b", "anna"), ("c", "boris"), ("d", "carol")] {
            put_task(&pool, id, "m", "").await;
            let owner = Some(Some(Whose::Person { id: person.into() }));
            TasksRepository::change(&pool, &Change { id: id.into(), owner, ..Default::default() }).await.unwrap().unwrap();
        }
        PeopleRepository::rename(&pool, "anna", "Maria").await.unwrap();
        assert_eq!(owners(&pool).await, ["a spk_0 Boris (boris)", "b Maria (anna)", "c Boris (boris)", "d Carol (carol)"]);
        PeopleRepository::merge(&pool, "boris", "anna").await.unwrap();
        assert_eq!(owners(&pool).await, ["a spk_0 Maria (anna)", "b Maria (anna)", "c Maria (anna)", "d Carol (carol)"]);
        // The name stays as it is now, and not as it was when the task was written
        let _ = PeopleRepository::delete(&pool, "anna").await.unwrap();
        assert_eq!(owners(&pool).await, ["a spk_0 Maria", "b Maria", "c Maria", "d Carol (carol)"]);
    }

    #[tokio::test]
    async fn people_with_one_name_become_one_without_new_text() {
        let pool = with_people(&[("a", &["Anna"]), ("b", &["Ana"])]).await;
        let (first, second) = (id_of(&pool, "Anna").await, id_of(&pool, "Ana").await);
        PeopleRepository::rename(&pool, &second, "Anna").await.unwrap();
        assert!(PeopleRepository::merge(&pool, &second, &first).await.unwrap().0.is_empty());
        let people: Vec<_> = PeopleRepository::list(&pool).await.unwrap().into_iter().map(|person| (person.id, person.meetings)).collect();
        assert_eq!(people, [(first, 2)]);
    }

    #[tokio::test]
    async fn names_stay_when_a_person_is_deleted() {
        let pool = with_people(&[("a", &["Anna", "Boris"]), ("b", &["Anna"])]).await;
        let anna = id_of(&pool, "Anna").await;
        let _ = PeopleRepository::delete(&pool, &anna).await.unwrap();
        let left: Vec<_> = speakers(&pool).await.into_iter().map(|(_, _, name, person)| (name, person.is_some())).collect();
        assert_eq!(left, [("Anna", false), ("Boris", true), ("Anna", false)].map(|(name, is_known)| (name.to_string(), is_known)));
        assert_eq!(PeopleRepository::list(&pool).await.unwrap().iter().map(|person| person.name.as_str()).collect::<Vec<_>>(), ["Boris"]);
        // Whoever is gone already is no error
        let _ = PeopleRepository::delete(&pool, &anna).await.unwrap();
        assert_eq!(entries(&pool).await.len(), 1);
    }

    /// Anna and Boris with these IDs, who are speakers in the meetings `m`, `n` and so on
    async fn with_voices(names: &[(&str, &[(&str, &str)])]) -> SqlitePool {
        let pool = earlier().await;
        MIGRATIONS.run(&pool).await.unwrap();
        made_up::add_people(&pool, &["anna", "boris"]).await;
        for (meeting, names) in names {
            made_up::add_meeting(&pool, meeting).await;
            made_up::add_names(&pool, meeting, names).await;
        }
        pool
    }

    #[tokio::test]
    async fn two_people_who_become_one_keep_the_ten_newest_samples() {
        let pool = with_voices(&[("m", &[])]).await;
        // The oldest are one of each
        for day in 1..=12 {
            made_up::add_sample(&pool, &format!("s{day:02}"), if [1, 5, 9].contains(&day) { "boris" } else { "anna" }, "m", day).await;
        }
        let before = made_up::samples(&pool).await;
        assert!(PeopleRepository::merge(&pool, "boris", "gone").await.is_err() && PeopleRepository::merge(&pool, "gone", "anna").await.is_err());
        assert_eq!(made_up::samples(&pool).await, before);
        let (_, mut gone) = PeopleRepository::merge(&pool, "boris", "anna").await.unwrap();
        gone.0.sort();
        assert_eq!(gone, Gone(vec!["s01".to_string(), "s02".to_string()]));
        assert_eq!(made_up::samples(&pool).await, (3..=12).map(|day| format!("anna: s{day:02}")).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn two_people_who_become_one_keep_one_answer_for_each_speaker() {
        // Who the speaker is, answers before, and what is left when Boris becomes Anna
        let cases: [(&[(&str, &str)], &[&str], &[&str]); 11] = [
            (&[], &["m spk_0 refused boris"], &["m spk_0 refused anna"]),
            (&[], &["m spk_0 ask boris", "m spk_0 ask anna"], &["m spk_0 ask anna"]),
            (&[], &["m spk_0 refused boris", "m spk_0 ask anna"], &["m spk_0 refused anna"]),
            (&[], &["m spk_0 ask boris", "m spk_0 refused anna"], &["m spk_0 refused anna"]),
            (&[("spk_0", "boris")], &["m spk_0 named boris user"], &["m spk_0 named anna user"]),
            (&[("spk_0", "boris")], &["m spk_0 named boris user", "m spk_0 refused anna"], &["m spk_0 named anna user"]),
            (&[("spk_0", "anna")], &["m spk_0 named anna user", "m spk_0 refused boris"], &["m spk_0 named anna user"]),
            // The user has given one of the names
            (&[("spk_0", "boris")], &["m spk_0 refused anna"], &[]),
            (&[("spk_0", "anna")], &["m spk_0 refused boris"], &[]),
            (&[("spk_0", "anna")], &["m spk_0 ask boris"], &[]),
            // Nothing about others changes
            (&[("spk_0", "vera"), ("spk_1", "boris")], &["m spk_0 refused boris", "m spk_1 refused vera"], &["m spk_0 refused anna", "m spk_1 refused vera"]),
        ];
        for (names, before, after) in cases {
            let pool = with_voices(&[("m", &[]), ("n", &[])]).await;
            made_up::add_people(&pool, &["vera"]).await;
            made_up::add_names(&pool, "m", names).await;
            made_up::add_answers(&pool, before).await;
            made_up::add_answers(&pool, &["n spk_0 ask boris"]).await;
            let _ = PeopleRepository::merge(&pool, "boris", "anna").await.unwrap();
            assert_eq!(made_up::answers(&pool).await, [after, &["n spk_0 ask anna"]].concat(), "{names:?} {before:?}");
        }
    }

    #[tokio::test]
    async fn a_new_name_is_no_answer_about_a_voice() {
        let all = ["m spk_1 named anna", "m spk_2 ask anna", "m spk_2 refused boris", "n spk_0 named boris user"];
        // Also if somebody else has that name
        for name in ["Maria", "ANNA", "Boris"] {
            let pool = with_voices(&[("m", &[("spk_0", "anna"), ("spk_1", "anna"), ("spk_3", "boris")]), ("n", &[("spk_0", "boris")])]).await;
            made_up::add_answers(&pool, &all).await;
            assert_eq!(PeopleRepository::rename(&pool, "anna", name).await.unwrap(), ["m"]);
            let speaker = |meeting: &str, key: &str, name: &str, person: &str| (meeting.to_string(), key.to_string(), name.to_string(), Some(person.to_string()));
            let expected = [speaker("m", "spk_0", name, "anna"), speaker("m", "spk_1", name, "anna"), speaker("m", "spk_3", "Boris", "boris"), speaker("n", "spk_0", "Boris", "boris")];
            assert_eq!(speakers(&pool).await, expected);
            assert_eq!(made_up::answers(&pool).await, all, "{name}");
        }
    }

    #[tokio::test]
    async fn the_voice_of_a_deleted_person_goes_too() {
        let pool = with_voices(&[("m", &[("spk_0", "anna"), ("spk_1", "boris")])]).await;
        for (id, person) in [("a", "anna"), ("b", "anna"), ("c", "boris")] {
            made_up::add_sample(&pool, id, person, "m", 1).await;
        }
        made_up::add_answers(&pool, &["m spk_0 named anna", "m spk_1 refused anna", "m spk_1 named boris"]).await;
        let mut gone = PeopleRepository::delete(&pool, "anna").await.unwrap();
        gone.0.sort();
        assert_eq!(gone, Gone(vec!["a".to_string(), "b".to_string()]));
        assert_eq!(made_up::samples(&pool).await, ["boris: c"]);
        assert_eq!(made_up::answers(&pool).await, ["m spk_1 named boris"]);
        assert_eq!(names(&pool).await, ["Anna", "Boris"]);
        assert_eq!(PeopleRepository::delete(&pool, "anna").await.unwrap(), Gone::default());
    }

    /// A remark of 5 seconds, or one without a time
    async fn say(pool: &SqlitePool, meeting: &str, key: &str, id: &str, start: Option<f64>, text: &str) {
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, duration, speaker) VALUES (?, ?, ?, '', ?, ?, ?)")
            .bind(id).bind(meeting).bind(text).bind(start).bind(start.map(|_| 5.0)).bind(key).execute(pool).await.unwrap();
    }

    /// Each meeting has a person for each name, and nobody has said anything yet
    async fn silent(meetings: &[(&str, &str, &[&str])]) -> SqlitePool {
        let pool = earlier().await;
        for (id, begun, names) in meetings {
            add_meeting(&pool, id, begun, names).await;
        }
        sqlx::query("DELETE FROM transcripts").execute(&pool).await.unwrap();
        MIGRATIONS.run(&pool).await.unwrap();
        pool
    }

    /// Meetings, the seconds of the person there, and the IDs of the remarks
    async fn said(pool: &SqlitePool, person: &str, query: &str) -> Vec<(String, f64, Vec<String>)> {
        let meetings = PeopleRepository::meetings(pool, person, &Query::new(query)).await.unwrap();
        meetings.into_iter().map(|meeting| (meeting.id, meeting.seconds, meeting.remarks.into_iter().map(|remark| remark.id).collect())).collect()
    }

    fn expected(meetings: &[(&str, f64, &[&str])]) -> Vec<(String, f64, Vec<String>)> {
        meetings.iter().map(|(id, seconds, remarks)| (id.to_string(), *seconds, remarks.iter().map(|id| id.to_string()).collect())).collect()
    }

    #[tokio::test]
    async fn what_somebody_said() {
        let pool = silent(&[("old", "2026-11-02T09:00:00Z", &["Anna", "Boris"]), ("new", "2026-12-20T09:00:00Z", &["Boris", "Anna"])]).await;
        say(&pool, "old", "spk_0", "a", Some(1.0), "Обсудим сроки релиза.").await;
        say(&pool, "old", "spk_1", "b", Some(6.0), "Сроки релиза известны.").await;
        say(&pool, "old", "spk_0", "c", Some(12.5), " We ship on Monday. ").await;
        say(&pool, "new", "spk_1", "d", Some(3.0), "The budget is too high.").await;
        let anna = id_of(&pool, "Anna").await;

        let all = expected(&[("new", 5.0, &["d"]), ("old", 10.0, &["a", "c"])]);
        // Without a word it is no search
        for query in ["", "  ", "?!"] {
            assert_eq!(said(&pool, &anna, query).await, all, "{query}");
        }
        // The seconds are those of the whole meeting
        for (query, found) in [("СРОКОВ", "a"), ("релиз срок", "a"), ("Ship", "c")] {
            assert_eq!(said(&pool, &anna, query).await, expected(&[("old", 10.0, &[found])]), "{query}");
        }
        // All words have to be in one remark
        for query in ["сроки monday", "holiday"] {
            assert!(said(&pool, &anna, query).await.is_empty(), "{query}");
        }
        let meeting = PeopleRepository::meetings(&pool, &anna, &Query::new("monday")).await.unwrap().remove(0);
        assert_eq!(meeting.title, "Test");
        assert_eq!(meeting.remarks, [Remark { id: "c".to_string(), text: "We ship on Monday.".to_string(), start: Some(12.5) }]);
        // Whoever is gone has said nothing
        let _ = PeopleRepository::delete(&pool, &anna).await.unwrap();
        assert!(said(&pool, &anna, "").await.is_empty());
    }

    #[tokio::test]
    async fn two_speakers_who_are_one_person_are_in_one_meeting() {
        let pool = silent(&[("a", "2026-12-20T09:00:00Z", &["Anna", "Boris", "Anna"]), ("b", "2026-12-20T09:00:00Z", &["Anna"])]).await;
        // Not written in the order of the meeting
        for (id, key, start) in [("late", "spk_0", 30.0), ("early", "spk_2", 10.0), ("other", "spk_1", 15.0), ("middle", "spk_0", 20.0)] {
            say(&pool, "a", key, id, Some(start), "Hello").await;
        }
        // A key of another meeting is somebody else
        say(&pool, "b", "spk_2", "stranger", Some(1.0), "Hello").await;
        assert_eq!(said(&pool, &id_of(&pool, "Anna").await, "").await, expected(&[("a", 15.0, &["early", "middle", "late"])]));
    }

    #[tokio::test]
    async fn remarks_without_a_time_or_a_text() {
        let pool = silent(&[("imported", "2026-12-20T09:00:00Z", &["Anna"]), ("noise", "2026-12-21T09:00:00Z", &["Anna"])]).await;
        for id in ["second", "first"] {
            say(&pool, "imported", "spk_0", id, None, "Hello").await;
        }
        say(&pool, "imported", "spk_0", "empty", None, "").await;
        say(&pool, "noise", "spk_0", "blank", Some(1.0), " \n").await;
        assert_eq!(said(&pool, &id_of(&pool, "Anna").await, "").await, expected(&[("imported", 0.0, &["second", "first"])]));
    }

    #[tokio::test]
    async fn the_newest_meeting_comes_first() {
        // Two forms of a time, and two that the app cannot read
        let begun = [("unknown", "yesterday"), ("old", "2026-11-02T09:00:00Z"), ("noon", "2026-12-20 12:00:00"), ("day", "2027-01-01"), ("morning", "2026-12-20T09:00:00.5+00:00")];
        let pool = silent(&begun.map(|(id, begun)| (id, begun, &["Anna"][..]))).await;
        for (id, _) in begun {
            say(&pool, id, "spk_0", id, Some(1.0), "Hello").await;
        }
        let meetings = PeopleRepository::meetings(&pool, &id_of(&pool, "Anna").await, &Query::new("")).await.unwrap();
        let local = |time: &str| Some(chrono::DateTime::parse_from_rfc3339(time).unwrap().with_timezone(&chrono::Local).to_rfc3339());
        assert_eq!(
            meetings.into_iter().map(|meeting| (meeting.id, meeting.started)).collect::<Vec<_>>(),
            [("noon", local("2026-12-20T12:00:00Z")), ("morning", local("2026-12-20T09:00:00.5Z")), ("old", local("2026-11-02T09:00:00Z")), ("day", None), ("unknown", None)]
                .map(|(id, started)| (id.to_string(), started))
        );
    }

    #[tokio::test]
    async fn a_person_stays_when_the_meetings_are_deleted() {
        let pool = with_people(&[("a", &["Anna"]), ("b", &["Anna"])]).await;
        for id in ["a", "b"] {
            crate::database::repositories::meeting::MeetingsRepository::delete_meeting(&pool, id).await.unwrap();
        }
        let people: Vec<_> = PeopleRepository::list(&pool).await.unwrap().into_iter().map(|person| (person.name, person.meetings, person.last)).collect();
        assert_eq!(people, [("Anna".to_string(), 0, None)]);
    }
}
