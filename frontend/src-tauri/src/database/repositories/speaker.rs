//! Speakers of a meeting: `transcripts.speaker` keys and the names given to them.

use super::person::{is_person, PeopleRepository};
use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct MeetingSpeaker {
    pub key: String,
    /// `None` until the user names the speaker.
    pub name: Option<String>,
    /// Seconds of speech attributed to the speaker.
    pub seconds: f64,
    /// `None` without a name, for names like "You", and after the person was deleted. The list of meetings does not read it.
    pub person_id: Option<String>,
}

/// Who a speaker is, as the user says
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Who {
    /// Whoever has this name, or somebody new
    Name { name: String },
    Person { id: String },
    /// Somebody new, also if others have this name
    New { name: String },
    Nobody,
}

impl MeetingSpeaker {
    pub fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| default_label(&self.key))
    }
}

/// `spk_0` -> "Speaker 1".
fn default_label(key: &str) -> String {
    match key.strip_prefix("spk_").and_then(|index| index.parse::<usize>().ok()) {
        Some(index) => format!("Speaker {}", index + 1),
        None => key.to_string(),
    }
}

pub struct SpeakersRepository;

impl SpeakersRepository {
    /// Speakers in the order they first speak.
    pub async fn list(pool: &SqlitePool, meeting_id: &str) -> Result<Vec<MeetingSpeaker>, sqlx::Error> {
        sqlx::query_as(
            "SELECT t.speaker AS key, s.display_name AS name, COALESCE(SUM(t.duration), 0.0) AS seconds, s.person_id
             FROM transcripts t
             LEFT JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             WHERE t.meeting_id = ? AND t.speaker IS NOT NULL
             GROUP BY t.speaker
             ORDER BY MIN(t.audio_start_time)",
        )
        .bind(meeting_id)
        .fetch_all(pool)
        .await
    }

    /// Say who a speaker is; nobody and an empty name restore the default name. If this person is another speaker of
    /// the meeting already, both become that one, but not if the speaker was this person before, or if a name is the same as
    /// before without regard to capitals. Such a name can still make a person of a speaker who was none.
    pub async fn name(pool: &SqlitePool, meeting_id: &str, key: &str, who: &Who) -> Result<(), sqlx::Error> {
        let mut transaction = pool.begin().await?;
        // First, because a transaction that begins with reading fails if someone else writes before it does
        let before: Option<(String, Option<String>)> = sqlx::query_as(
            "DELETE FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ? RETURNING display_name, person_id",
        )
        .bind(meeting_id)
        .bind(key)
        .fetch_optional(&mut *transaction)
        .await?;
        let (name_before, person_before) = before.unwrap_or_default();
        let name = match who {
            Who::Name { name } | Who::New { name } => name.trim(),
            Who::Person { .. } | Who::Nobody => "",
        };
        // The field has the name in it already. Saving it, also with other capitals, does not say that it is somebody else
        let is_unchanged = matches!(who, Who::Name { .. }) && name.to_lowercase() == name_before.trim().to_lowercase();
        let others = Self::people_of(&mut transaction, meeting_id).await?;
        let person = match who {
            // `RowNotFound` if the person was deleted meanwhile, or put together with somebody
            Who::Person { id } => Some(sqlx::query_scalar("SELECT id FROM people WHERE id = ?").bind(id).fetch_one(&mut *transaction).await?),
            Who::Name { .. } if is_unchanged && person_before.is_some() => person_before.clone(),
            Who::Name { .. } => {
                let here: Vec<&str> = others.iter().map(|(_, id)| id.as_str()).collect();
                PeopleRepository::find_or_add_near(&mut transaction, name, &here).await?
            }
            Who::New { .. } if is_person(name) => Some(PeopleRepository::add(&mut transaction, name).await?),
            Who::New { .. } | Who::Nobody => None,
        };
        // Joining cannot be undone. Two speakers who were one person before stay two until the user puts them together
        let may_join = !is_unchanged && person != person_before;
        let same = others.iter().find(|(_, id)| may_join && Some(id) == person.as_ref());
        if let Some((same, _)) = same {
            Self::join(&mut transaction, meeting_id, key, same).await?;
        } else if person.is_some() || !name.is_empty() {
            Self::add_name(&mut transaction, meeting_id, key, name, person.as_deref()).await?;
        }
        transaction.commit().await
    }

    /// Speakers who are a person, and that person, in the order they first speak
    async fn people_of(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Vec<(String, String)>, sqlx::Error> {
        sqlx::query_as(
            "SELECT t.speaker, s.person_id FROM transcripts t
             JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             WHERE t.meeting_id = ? AND s.person_id IS NOT NULL
             GROUP BY t.speaker
             ORDER BY MIN(t.audio_start_time), MIN(t.rowid)",
        )
        .bind(meeting_id)
        .fetch_all(connection)
        .await
    }

    /// For a speaker without a name. That of a person is written as this person has it.
    pub async fn add_name(connection: &mut SqliteConnection, meeting_id: &str, key: &str, name: &str, person_id: Option<&str>) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id)
             VALUES (?1, ?2, COALESCE((SELECT name FROM people WHERE id = ?4), ?3), ?4)",
        )
        .bind(meeting_id)
        .bind(key)
        .bind(name)
        .bind(person_id)
        .execute(connection)
        .await?;
        Ok(())
    }

    /// Give everything `from` said to `into`, when one person was taken for two.
    pub async fn merge(pool: &SqlitePool, meeting_id: &str, from: &str, into: &str) -> Result<(), sqlx::Error> {
        if from == into {
            return Ok(());
        }
        let mut transaction = pool.begin().await?;
        Self::join(&mut transaction, meeting_id, from, into).await?;
        transaction.commit().await
    }

    async fn join(connection: &mut SqliteConnection, meeting_id: &str, from: &str, into: &str) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE transcripts SET speaker = ? WHERE meeting_id = ? AND speaker = ?")
            .bind(into)
            .bind(meeting_id)
            .bind(from)
            .execute(&mut *connection)
            .await?;
        // Keep a name that only the merged speaker had.
        sqlx::query(
            "INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id)
             SELECT meeting_id, ?, display_name, person_id FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?
             ON CONFLICT(meeting_id, speaker_key) DO NOTHING",
        )
        .bind(into)
        .bind(meeting_id)
        .bind(from)
        .execute(&mut *connection)
        .await?;
        sqlx::query("DELETE FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?")
            .bind(meeting_id)
            .bind(from)
            .execute(connection)
            .await?;
        Ok(())
    }

    /// Who spoke when. For `carry_names`, in the same transaction and before the lines are replaced: a person can be deleted
    /// or get another name at any time.
    pub async fn spoken(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Vec<Spoken>, sqlx::Error> {
        sqlx::query_as(
            "SELECT t.speaker AS key, s.display_name AS name, s.person_id, t.audio_start_time AS start, t.audio_end_time AS end
             FROM transcripts t
             LEFT JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             WHERE t.meeting_id = ? AND t.speaker IS NOT NULL AND t.audio_start_time IS NOT NULL AND t.audio_end_time IS NOT NULL",
        )
        .bind(meeting_id)
        .fetch_all(connection)
        .await
    }

    /// After a new search for speakers the keys mean other people. Whoever spoke at the same times as before keeps the
    /// name and the person.
    pub async fn carry_names(
        connection: &mut SqliteConnection,
        meeting_id: &str,
        before: &[Spoken],
    ) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM meeting_speakers WHERE meeting_id = ?")
            .bind(meeting_id)
            .execute(&mut *connection)
            .await?;
        let now = Self::spoken(connection, meeting_id).await?;
        for (key, (name, person_id)) in names_for(before, &now) {
            Self::add_name(connection, meeting_id, key, name, person_id).await?;
        }
        Ok(())
    }

    /// Forget the names of those who have no line any more.
    pub async fn drop_unused(connection: &mut SqliteConnection, meeting_id: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "DELETE FROM meeting_speakers WHERE meeting_id = ?1
             AND speaker_key NOT IN (SELECT speaker FROM transcripts WHERE meeting_id = ?1 AND speaker IS NOT NULL)",
        )
        .bind(meeting_id)
        .execute(connection)
        .await?;
        Ok(())
    }

    /// As in the live transcript, if this speaker has no name yet.
    pub async fn name_user(connection: &mut SqliteConnection, meeting_id: &str, key: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES (?, ?, ?)
             ON CONFLICT(meeting_id, speaker_key) DO NOTHING",
        )
        .bind(meeting_id)
        .bind(key)
        .bind(USER_NAME)
        .execute(connection)
        .await?;
        Ok(())
    }

    /// Before `carry_names`, if several people were at the microphone: that name meant all of them.
    pub fn forget_user(before: &mut [Spoken]) {
        before.iter_mut().filter(|spoken| spoken.name.as_deref() == Some(USER_NAME)).for_each(|spoken| spoken.name = None);
    }
}

/// Of the user, until there is a real one
const USER_NAME: &str = "You";

#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Spoken {
    key: String,
    name: Option<String>,
    person_id: Option<String>,
    start: f64,
    end: f64,
}

/// Part of what somebody said before that has to be found again
const ENOUGH: f64 = 0.3;

/// A name goes on to the one speaker who took over most of its time, and only if nobody else took more of that speaker.
/// One wrong name is worse than a missing one: someone new can have a second of an old remark.
fn names_for<'a>(before: &'a [Spoken], now: &'a [Spoken]) -> BTreeMap<&'a str, (&'a str, Option<&'a str>)> {
    let mut shared: BTreeMap<(&str, &str), f64> = BTreeMap::new();
    for new in now {
        for old in before {
            let seconds = new.end.min(old.end) - new.start.max(old.start);
            if seconds > 0.0 {
                *shared.entry((&old.key, &new.key)).or_default() += seconds;
            }
        }
    }
    let longest = |matches: &dyn Fn(&(&str, &str)) -> bool| {
        shared.iter().filter(|(pair, _)| matches(pair)).max_by(|a, b| a.1.total_cmp(b.1)).map(|(pair, _)| *pair)
    };
    let mut names = BTreeMap::new();
    for (pair @ (old, new), seconds) in &shared {
        let said: f64 = before.iter().filter(|spoken| spoken.key == *old).map(|spoken| spoken.end - spoken.start).sum();
        let is_match = longest(&|(known, _)| known == old) == Some(*pair) && longest(&|(_, known)| known == new) == Some(*pair);
        let known = before.iter().find(|spoken| spoken.key == *old).and_then(|spoken| Some((spoken.name.as_deref()?, spoken.person_id.as_deref())));
        if let (true, Some(known)) = (is_match && *seconds >= said * ENOUGH, known) {
            names.insert(*new, known);
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn meeting() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('m', 'Test', '', '')")
            .execute(&pool)
            .await
            .unwrap();
        for (i, (speaker, seconds)) in
            [(Some("spk_0"), 5.0), (Some("spk_1"), 3.0), (Some("spk_0"), 2.0), (None, 1.0), (Some("spk_2"), 4.0)]
                .into_iter()
                .enumerate()
        {
            sqlx::query(
                "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, duration, speaker)
                 VALUES (?, 'm', 'text', '', ?, ?, ?)",
            )
            .bind(i.to_string())
            .bind(i as f64 * 10.0)
            .bind(seconds)
            .bind(speaker)
            .execute(&pool)
            .await
            .unwrap();
        }
        pool
    }

    /// As the user types it
    async fn name(pool: &SqlitePool, meeting: &str, key: &str, name: &str) {
        SpeakersRepository::name(pool, meeting, key, &Who::Name { name: name.into() }).await.unwrap();
    }

    async fn name_new(pool: &SqlitePool, meeting: &str, key: &str, name: &str) {
        SpeakersRepository::name(pool, meeting, key, &Who::New { name: name.into() }).await.unwrap();
    }

    /// With one line each of spk_0, spk_1 and spk_2
    async fn add_meeting(pool: &SqlitePool, id: &str, begun: &str) {
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, 'Test', ?, '')").bind(id).bind(begun).execute(pool).await.unwrap();
        for index in 0..3 {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, duration, speaker) VALUES (?, ?, 'text', '', ?, 1, ?)")
                .bind(format!("{id}-{index}")).bind(id).bind(index).bind(format!("spk_{index}")).execute(pool).await.unwrap();
        }
    }

    async fn person_of(pool: &SqlitePool, meeting: &str, key: &str) -> Option<String> {
        SpeakersRepository::list(pool, meeting).await.unwrap().into_iter().find(|speaker| speaker.key == key).unwrap().person_id
    }

    async fn name_of(pool: &SqlitePool, meeting: &str, key: &str) -> Option<String> {
        SpeakersRepository::list(pool, meeting).await.unwrap().into_iter().find(|speaker| speaker.key == key).unwrap().name
    }

    /// Of the lines of a meeting, in their order
    async fn keys_of(pool: &SqlitePool, meeting: &str) -> Vec<Option<String>> {
        sqlx::query_scalar("SELECT speaker FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time").bind(meeting).fetch_all(pool).await.unwrap()
    }

    async fn people(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_scalar("SELECT name FROM people ORDER BY name").fetch_all(pool).await.unwrap()
    }

    async fn labels(pool: &SqlitePool) -> Vec<(String, f64)> {
        let speakers = SpeakersRepository::list(pool, "m").await.unwrap();
        speakers.iter().map(|speaker| (speaker.label(), speaker.seconds)).collect()
    }

    fn named(values: &[(&str, f64)]) -> Vec<(String, f64)> {
        values.iter().map(|(label, seconds)| (label.to_string(), *seconds)).collect()
    }

    #[tokio::test]
    async fn speakers_are_listed_in_order_with_default_names() {
        let pool = meeting().await;
        assert_eq!(labels(&pool).await, named(&[("Speaker 1", 7.0), ("Speaker 2", 3.0), ("Speaker 3", 4.0)]));
        assert!(SpeakersRepository::list(&pool, "other").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_speaker_can_be_named_renamed_and_reset() {
        let pool = meeting().await;
        name(&pool, "m", "spk_1", " Anna ").await;
        assert_eq!(labels(&pool).await[1].0, "Anna");
        name(&pool, "m", "spk_1", "Maria").await;
        assert_eq!(labels(&pool).await[1].0, "Maria");
        name(&pool, "m", "spk_1", " ").await;
        assert_eq!(labels(&pool).await[1].0, "Speaker 2");
    }

    #[tokio::test]
    async fn a_name_links_to_the_person_who_has_it() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        name(&pool, "m", "spk_0", "Anna").await;
        name(&pool, "m", "spk_1", "Анна").await;
        name(&pool, "n", "spk_0", " anna ").await;
        name(&pool, "n", "spk_1", "анна").await;
        assert!(person_of(&pool, "m", "spk_0").await.is_some());
        assert_eq!(person_of(&pool, "n", "spk_0").await, person_of(&pool, "m", "spk_0").await);
        assert_eq!(person_of(&pool, "n", "spk_1").await, person_of(&pool, "m", "spk_1").await);
        // The name is written as that person has it
        assert_eq!(name_of(&pool, "n", "spk_0").await.as_deref(), Some("Anna"));
        assert_eq!(name_of(&pool, "n", "spk_1").await.as_deref(), Some("Анна"));
        assert_eq!(people(&pool).await, ["Anna", "Анна"]);

        // Whoever has exactly this name comes first, also if the other one was seen later
        add_meeting(&pool, "later", "2026-12-21T09:00:00Z").await;
        name_new(&pool, "later", "spk_0", "ANNA").await;
        name(&pool, "m", "spk_2", "ANNA").await;
        assert_eq!(person_of(&pool, "m", "spk_2").await, person_of(&pool, "later", "spk_0").await);
        name(&pool, "later", "spk_1", "Anna").await;
        assert_eq!(person_of(&pool, "later", "spk_1").await, person_of(&pool, "m", "spk_0").await);
    }

    #[tokio::test]
    async fn of_two_people_with_one_name_the_last_seen_is_taken() {
        let pool = meeting().await;
        // Older versions wrote the time in another way: as text the first one would be the later one
        add_meeting(&pool, "morning", "2026-12-20T09:00:00Z").await;
        add_meeting(&pool, "noon", "2026-12-20 12:00:00").await;
        add_meeting(&pool, "now", "2026-12-28T09:00:00Z").await;
        name(&pool, "morning", "spk_0", "Anna").await;
        name_new(&pool, "noon", "spk_0", "Anna").await;
        // Nobody has ever met her, and her ID is the first and her entry the newest one
        sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES ('', 'Anna', '9999', '9999')").execute(&pool).await.unwrap();
        name(&pool, "now", "spk_0", "Anna").await;
        assert_eq!(person_of(&pool, "now", "spk_0").await, person_of(&pool, "noon", "spk_0").await);

        // The other one, as soon as she was seen later
        add_meeting(&pool, "evening", "2026-12-29 18:00:00").await;
        add_meeting(&pool, "last", "2026-12-30T09:00:00Z").await;
        let first = person_of(&pool, "morning", "spk_0").await;
        SpeakersRepository::name(&pool, "evening", "spk_0", &Who::Person { id: first.clone().unwrap() }).await.unwrap();
        name(&pool, "last", "spk_0", "anna").await;
        assert_eq!(person_of(&pool, "last", "spk_0").await, first);
    }

    #[tokio::test]
    async fn somebody_new_can_have_a_known_name() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        name(&pool, "m", "spk_0", "Anna").await;
        let first = person_of(&pool, "m", "spk_0").await;
        name_new(&pool, "n", "spk_0", " Anna ").await;
        assert_eq!(people(&pool).await, ["Anna", "Anna"]);
        assert_eq!(person_of(&pool, "m", "spk_0").await, first);
        let second = person_of(&pool, "n", "spk_0").await;
        assert!(second.is_some() && second != first);

        // Both in one meeting stay two speakers, also if a name is saved again as it was
        name_new(&pool, "n", "spk_1", "Anna").await;
        let third = person_of(&pool, "n", "spk_1").await;
        for key in ["spk_0", "spk_1", "spk_0"] {
            name(&pool, "n", key, "Anna").await;
        }
        assert_eq!((person_of(&pool, "n", "spk_0").await, person_of(&pool, "n", "spk_1").await), (second, third));
    }

    #[tokio::test]
    async fn the_second_speaker_with_a_person_of_the_meeting_joins_the_first() {
        let pool = meeting().await;
        name(&pool, "m", "spk_0", "Anna").await;
        name(&pool, "m", "spk_2", "Boris").await;
        name(&pool, "m", "spk_2", "anna").await;
        let key = |key: &str| Some(key.to_string());
        assert_eq!(keys_of(&pool, "m").await, [key("spk_0"), key("spk_1"), key("spk_0"), None, key("spk_0")]);
        assert_eq!(labels(&pool).await, named(&[("Anna", 11.0), ("Speaker 2", 3.0)]));
        let anna = person_of(&pool, "m", "spk_0").await;
        // Chosen from the people it is the same
        SpeakersRepository::name(&pool, "m", "spk_1", &Who::Person { id: anna.clone().unwrap() }).await.unwrap();
        assert_eq!(labels(&pool).await, named(&[("Anna", 14.0)]));
        assert_eq!(person_of(&pool, "m", "spk_0").await, anna);
        let rows: Vec<String> = sqlx::query_scalar("SELECT speaker_key FROM meeting_speakers").fetch_all(&pool).await.unwrap();
        assert_eq!(rows, ["spk_0"]);
    }

    #[tokio::test]
    async fn two_speakers_who_are_one_person_already_stay_two() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        name(&pool, "m", "spk_0", "Anna").await;
        let anna = person_of(&pool, "m", "spk_0").await.unwrap();
        // As in a meeting that was continued
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id) VALUES ('n', 'spk_1', 'Anna', ?1), ('n', 'spk_2', 'Anna', ?1)")
            .bind(&anna).execute(&pool).await.unwrap();
        name(&pool, "n", "spk_2", "Anna").await;
        SpeakersRepository::name(&pool, "n", "spk_1", &Who::Person { id: anna.clone() }).await.unwrap();
        assert_eq!(SpeakersRepository::list(&pool, "n").await.unwrap().len(), 3);
        // A third one joins whoever spoke first
        name(&pool, "n", "spk_0", "Anna").await;
        let key = |key: &str| Some(key.to_string());
        assert_eq!(keys_of(&pool, "n").await, [key("spk_1"), key("spk_1"), key("spk_2")]);
    }

    /// Speakers and their people as they are in the database, without a name that was given here
    async fn add_people(pool: &SqlitePool, meeting: &str, people: &[(&str, &str)]) {
        for (key, person) in people {
            sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES (?, 'Anna', '', '')").bind(person).execute(pool).await.unwrap();
            sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id) VALUES (?, ?, 'Anna', ?)")
                .bind(meeting).bind(key).bind(person).execute(pool).await.unwrap();
        }
    }

    #[tokio::test]
    async fn a_name_that_was_not_changed_joins_nobody() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        let before = keys_of(&pool, "n").await;
        add_people(&pool, "n", &[("spk_0", "a")]).await;
        // As after a person was deleted
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES ('n', 'spk_1', 'Anna'), ('n', 'spk_2', ' Anna')").execute(&pool).await.unwrap();
        name(&pool, "n", "spk_1", "Anna").await;
        name(&pool, "n", "spk_2", "ANNA ").await;
        assert_eq!(keys_of(&pool, "n").await, before);
        for key in ["spk_0", "spk_1", "spk_2"] {
            assert_eq!((name_of(&pool, "n", key).await.as_deref(), person_of(&pool, "n", key).await.as_deref()), (Some("Anna"), Some("a")));
        }
    }

    #[tokio::test]
    async fn other_capitals_do_not_make_somebody_else_of_a_speaker() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        let before = keys_of(&pool, "n").await;
        // Two people, and neither was in another meeting
        add_people(&pool, "n", &[("spk_0", "a"), ("spk_1", "b")]).await;
        name(&pool, "n", "spk_0", "anna").await;
        name(&pool, "n", "spk_1", "ANNA").await;
        assert_eq!(keys_of(&pool, "n").await, before);
        assert_eq!(person_of(&pool, "n", "spk_0").await.as_deref(), Some("a"));
        assert_eq!(person_of(&pool, "n", "spk_1").await.as_deref(), Some("b"));
    }

    #[tokio::test]
    async fn whoever_is_in_the_meeting_comes_before_the_last_seen() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        add_meeting(&pool, "newer", "2026-12-28T09:00:00Z").await;
        // The IDs are in another order than the first words. Nobody speaks as spk_9
        add_people(&pool, "n", &[("spk_0", "c"), ("spk_1", "b"), ("spk_9", "a")]).await;
        add_people(&pool, "newer", &[("spk_0", "d")]).await;
        name(&pool, "n", "spk_2", "anna").await;
        let key = |key: &str| Some(key.to_string());
        assert_eq!(keys_of(&pool, "n").await, [key("spk_0"), key("spk_1"), key("spk_0")]);
        assert_eq!(person_of(&pool, "n", "spk_0").await.as_deref(), Some("c"));
        // In a meeting without an Anna it is still the last seen
        name(&pool, "m", "spk_0", "anna").await;
        assert_eq!(person_of(&pool, "m", "spk_0").await.as_deref(), Some("d"));
    }

    #[tokio::test]
    async fn nobody_and_service_names_have_no_person() {
        let pool = meeting().await;
        name(&pool, "m", "spk_0", "Anna").await;
        name(&pool, "m", "spk_2", "Boris").await;
        SpeakersRepository::name(&pool, "m", "spk_2", &Who::Nobody).await.unwrap();
        let rows: Vec<String> = sqlx::query_scalar("SELECT speaker_key FROM meeting_speakers").fetch_all(&pool).await.unwrap();
        assert_eq!(rows, ["spk_0"]);

        name(&pool, "m", "spk_0", "You").await;
        name_new(&pool, "m", "spk_2", " Speaker 7 ").await;
        let speakers = SpeakersRepository::list(&pool, "m").await.unwrap();
        let known: Vec<_> = speakers.iter().map(|speaker| (speaker.name.as_deref(), speaker.person_id.as_deref())).collect();
        assert_eq!(known, [(Some("You"), None), (None, None), (Some("Speaker 7"), None)]);
        // Whoever had a name is still known
        assert_eq!(people(&pool).await, ["Anna", "Boris"]);
    }

    #[tokio::test]
    async fn a_name_stays_if_the_chosen_person_is_gone() {
        let pool = meeting().await;
        name(&pool, "m", "spk_0", "Anna").await;
        let before = SpeakersRepository::list(&pool, "m").await.unwrap();
        assert!(matches!(SpeakersRepository::name(&pool, "m", "spk_0", &Who::Person { id: "gone".into() }).await, Err(sqlx::Error::RowNotFound)));
        assert_eq!(SpeakersRepository::list(&pool, "m").await.unwrap(), before);
    }

    #[test]
    fn the_interface_can_say_who_it_is() {
        let who = |json: &str| serde_json::from_str::<Who>(json).unwrap();
        assert_eq!(who(r#"{"kind":"name","name":"Anna"}"#), Who::Name { name: "Anna".into() });
        assert_eq!(who(r#"{"kind":"person","id":"a"}"#), Who::Person { id: "a".into() });
        assert_eq!(who(r#"{"kind":"new","name":"Anna"}"#), Who::New { name: "Anna".into() });
        assert_eq!(who(r#"{"kind":"nobody"}"#), Who::Nobody);
    }

    #[tokio::test]
    async fn merging_moves_the_text_and_keeps_a_name() {
        let pool = meeting().await;
        name(&pool, "m", "spk_2", "Anna").await;
        let anna = person_of(&pool, "m", "spk_2").await;
        SpeakersRepository::merge(&pool, "m", "spk_2", "spk_0").await.unwrap();
        assert_eq!(labels(&pool).await, named(&[("Anna", 11.0), ("Speaker 2", 3.0)]));
        assert!(anna.is_some() && person_of(&pool, "m", "spk_0").await == anna);

        name(&pool, "m", "spk_1", "Boris").await;
        SpeakersRepository::merge(&pool, "m", "spk_1", "spk_0").await.unwrap();
        assert_eq!(labels(&pool).await, named(&[("Anna", 14.0)]));
        assert_eq!(person_of(&pool, "m", "spk_0").await, anna);
        SpeakersRepository::merge(&pool, "m", "spk_0", "spk_0").await.unwrap();
        assert_eq!(labels(&pool).await.len(), 1);
    }

    #[tokio::test]
    async fn a_new_transcription_keeps_the_names_of_those_who_speak_at_the_same_times() {
        let pool = meeting().await;
        sqlx::query("UPDATE transcripts SET audio_end_time = audio_start_time + duration").execute(&pool).await.unwrap();
        // At 0-5 and 20-22, and at 40-44. The one at 10-13 has no name.
        name(&pool, "m", "spk_0", "Anna").await;
        name(&pool, "m", "spk_2", "Boris").await;
        let people = [person_of(&pool, "m", "spk_0").await, None, person_of(&pool, "m", "spk_2").await, None];
        let mut connection = pool.acquire().await.unwrap();
        let before = SpeakersRepository::spoken(&mut connection, "m").await.unwrap();
        sqlx::query("DELETE FROM transcripts").execute(&mut *connection).await.unwrap();
        // The keys are in another order, the borders are a little different, and there is someone new at the end
        for (i, (speaker, start, end)) in
            [("spk_1", 0.2, 5.3), ("spk_0", 9.8, 13.0), ("spk_1", 20.0, 21.5), ("spk_2", 21.5, 22.0), ("spk_2", 40.0, 44.0), ("spk_3", 50.0, 90.0)]
                .into_iter()
                .enumerate()
        {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, 'm', 'text', '', ?, ?, 1, ?)")
                .bind(i.to_string()).bind(start).bind(end).bind(speaker).execute(&mut *connection).await.unwrap();
        }
        SpeakersRepository::carry_names(&mut connection, "m", &before).await.unwrap();
        drop(connection);
        let names: Vec<String> = labels(&pool).await.into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["Anna", "Speaker 1", "Boris", "Speaker 4"]);
        let people_now: Vec<_> = SpeakersRepository::list(&pool, "m").await.unwrap().into_iter().map(|speaker| speaker.person_id).collect();
        assert!(people[0].is_some() && people[2].is_some());
        assert_eq!(people_now, people);
    }

    #[tokio::test]
    async fn the_user_is_called_you_until_there_is_a_name() {
        let pool = meeting().await;
        name(&pool, "m", "spk_1", "Anna").await;
        let mut connection = pool.acquire().await.unwrap();
        for key in ["spk_0", "spk_1"] {
            SpeakersRepository::name_user(&mut connection, "m", key).await.unwrap();
        }
        drop(connection);
        assert_eq!(labels(&pool).await, named(&[("You", 7.0), ("Anna", 3.0), ("Speaker 3", 4.0)]));
        assert_eq!(person_of(&pool, "m", "spk_0").await, None);
    }

    #[tokio::test]
    async fn several_people_at_one_microphone_are_not_the_user() {
        let pool = meeting().await;
        sqlx::query("UPDATE transcripts SET audio_end_time = audio_start_time + duration").execute(&pool).await.unwrap();
        name(&pool, "m", "spk_1", "Anna").await;
        let mut connection = pool.acquire().await.unwrap();
        SpeakersRepository::name_user(&mut connection, "m", "spk_0").await.unwrap();
        let mut before = SpeakersRepository::spoken(&mut connection, "m").await.unwrap();
        // The next time all voices are compared
        SpeakersRepository::carry_names(&mut connection, "m", &before).await.unwrap();
        let names = |connection: sqlx::pool::PoolConnection<sqlx::Sqlite>| { drop(connection); labels(&pool) };
        assert_eq!(names(connection).await, named(&[("You", 7.0), ("Anna", 3.0), ("Speaker 3", 4.0)]));
        SpeakersRepository::forget_user(&mut before);
        let mut connection = pool.acquire().await.unwrap();
        SpeakersRepository::carry_names(&mut connection, "m", &before).await.unwrap();
        assert_eq!(names(connection).await, named(&[("Speaker 1", 7.0), ("Anna", 3.0), ("Speaker 3", 4.0)]));
    }

    #[test]
    fn someone_new_does_not_get_a_name() {
        let spoken = |key: &str, name: Option<&str>, start: f64, end: f64| Spoken { key: key.into(), name: name.map(str::to_string), person_id: None, start, end };
        let before = [spoken("spk_0", Some("Anna"), 0.0, 60.0), spoken("spk_1", Some("Boris"), 60.0, 90.0), spoken("spk_2", None, 90.0, 95.0)];
        // The new one speaks after the end of the old part, but also got a moment of Anna
        let now = [
            spoken("spk_0", None, 0.0, 30.0), spoken("spk_1", None, 30.0, 30.6), spoken("spk_0", None, 30.6, 60.0),
            spoken("spk_2", None, 60.0, 90.0), spoken("spk_1", None, 100.0, 1300.0),
        ];
        assert_eq!(names_for(&before, &now), BTreeMap::from([("spk_0", ("Anna", None)), ("spk_2", ("Boris", None))]));
        // Of Anna only a little is left, and the rest is somebody without a name
        let now = [spoken("spk_0", None, 0.0, 10.0)];
        assert!(names_for(&before, &now).is_empty());
        // Both are one now: the one who said more
        let now = [spoken("spk_0", None, 0.0, 90.0)];
        assert_eq!(names_for(&before, &now), BTreeMap::from([("spk_0", ("Anna", None))]));
    }

    #[tokio::test]
    async fn names_disappear_with_the_meeting() {
        let pool = meeting().await;
        name(&pool, "m", "spk_0", "Anna").await;
        crate::database::repositories::meeting::MeetingsRepository::delete_meeting(&pool, "m").await.unwrap();
        let left: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM meeting_speakers").fetch_one(&pool).await.unwrap();
        assert_eq!(left.0, 0);
    }
}
