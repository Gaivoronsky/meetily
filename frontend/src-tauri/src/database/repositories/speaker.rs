//! Speakers of a meeting: `transcripts.speaker` keys and the names given to them.

use serde::Serialize;
use sqlx::{SqliteConnection, SqlitePool};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct MeetingSpeaker {
    pub key: String,
    /// `None` until the user names the speaker.
    pub name: Option<String>,
    /// Seconds of speech attributed to the speaker.
    pub seconds: f64,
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
            "SELECT t.speaker AS key, s.display_name AS name, COALESCE(SUM(t.duration), 0.0) AS seconds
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

    /// Name a speaker; an empty name restores the default one.
    pub async fn rename(pool: &SqlitePool, meeting_id: &str, key: &str, name: &str) -> Result<(), sqlx::Error> {
        let name = name.trim();
        if name.is_empty() {
            sqlx::query("DELETE FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?")
                .bind(meeting_id)
                .bind(key)
                .execute(pool)
                .await?;
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES (?, ?, ?)
             ON CONFLICT(meeting_id, speaker_key) DO UPDATE SET display_name = excluded.display_name",
        )
        .bind(meeting_id)
        .bind(key)
        .bind(name)
        .execute(pool)
        .await?;
        Ok(())
    }

    /// Give everything `from` said to `into`, when one person was taken for two.
    pub async fn merge(pool: &SqlitePool, meeting_id: &str, from: &str, into: &str) -> Result<(), sqlx::Error> {
        if from == into {
            return Ok(());
        }
        let mut transaction = pool.begin().await?;
        sqlx::query("UPDATE transcripts SET speaker = ? WHERE meeting_id = ? AND speaker = ?")
            .bind(into)
            .bind(meeting_id)
            .bind(from)
            .execute(&mut *transaction)
            .await?;
        // Keep a name that only the merged speaker had.
        sqlx::query(
            "INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name)
             SELECT meeting_id, ?, display_name FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?
             ON CONFLICT(meeting_id, speaker_key) DO NOTHING",
        )
        .bind(into)
        .bind(meeting_id)
        .bind(from)
        .execute(&mut *transaction)
        .await?;
        sqlx::query("DELETE FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?")
            .bind(meeting_id)
            .bind(from)
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await
    }

    /// Who spoke when. To be read before a new transcription, for `carry_names`.
    pub async fn spoken(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Vec<Spoken>, sqlx::Error> {
        sqlx::query_as(
            "SELECT t.speaker AS key, s.display_name AS name, t.audio_start_time AS start, t.audio_end_time AS end
             FROM transcripts t
             LEFT JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             WHERE t.meeting_id = ? AND t.speaker IS NOT NULL AND t.audio_start_time IS NOT NULL AND t.audio_end_time IS NOT NULL",
        )
        .bind(meeting_id)
        .fetch_all(connection)
        .await
    }

    /// After a new transcription the keys mean other people. Whoever spoke at the same times as before keeps the name.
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
        for (key, name) in names_for(before, &now) {
            sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES (?, ?, ?)")
                .bind(meeting_id)
                .bind(key)
                .bind(name)
                .execute(&mut *connection)
                .await?;
        }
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
    start: f64,
    end: f64,
}

/// Part of what somebody said before that has to be found again
const ENOUGH: f64 = 0.3;

/// A name goes on to the one speaker who took over most of its time, and only if nobody else took more of that speaker.
/// One wrong name is worse than a missing one: someone new can have a second of an old remark.
fn names_for<'a>(before: &'a [Spoken], now: &'a [Spoken]) -> BTreeMap<&'a str, &'a str> {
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
        let name = before.iter().find(|spoken| spoken.key == *old).and_then(|spoken| spoken.name.as_deref());
        if let (true, Some(name)) = (is_match && *seconds >= said * ENOUGH, name) {
            names.insert(*new, name);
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
        SpeakersRepository::rename(&pool, "m", "spk_1", " Anna ").await.unwrap();
        assert_eq!(labels(&pool).await[1].0, "Anna");
        SpeakersRepository::rename(&pool, "m", "spk_1", "Maria").await.unwrap();
        assert_eq!(labels(&pool).await[1].0, "Maria");
        SpeakersRepository::rename(&pool, "m", "spk_1", " ").await.unwrap();
        assert_eq!(labels(&pool).await[1].0, "Speaker 2");
    }

    #[tokio::test]
    async fn merging_moves_the_text_and_keeps_a_name() {
        let pool = meeting().await;
        SpeakersRepository::rename(&pool, "m", "spk_2", "Anna").await.unwrap();
        SpeakersRepository::merge(&pool, "m", "spk_2", "spk_0").await.unwrap();
        assert_eq!(labels(&pool).await, named(&[("Anna", 11.0), ("Speaker 2", 3.0)]));

        SpeakersRepository::rename(&pool, "m", "spk_1", "Boris").await.unwrap();
        SpeakersRepository::merge(&pool, "m", "spk_1", "spk_0").await.unwrap();
        assert_eq!(labels(&pool).await, named(&[("Anna", 14.0)]));
        SpeakersRepository::merge(&pool, "m", "spk_0", "spk_0").await.unwrap();
        assert_eq!(labels(&pool).await.len(), 1);
    }

    #[tokio::test]
    async fn a_new_transcription_keeps_the_names_of_those_who_speak_at_the_same_times() {
        let pool = meeting().await;
        sqlx::query("UPDATE transcripts SET audio_end_time = audio_start_time + duration").execute(&pool).await.unwrap();
        // At 0-5 and 20-22, and at 40-44. The one at 10-13 has no name.
        SpeakersRepository::rename(&pool, "m", "spk_0", "Anna").await.unwrap();
        SpeakersRepository::rename(&pool, "m", "spk_2", "Boris").await.unwrap();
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
    }

    #[tokio::test]
    async fn the_user_is_called_you_until_there_is_a_name() {
        let pool = meeting().await;
        SpeakersRepository::rename(&pool, "m", "spk_1", "Anna").await.unwrap();
        let mut connection = pool.acquire().await.unwrap();
        for key in ["spk_0", "spk_1"] {
            SpeakersRepository::name_user(&mut connection, "m", key).await.unwrap();
        }
        drop(connection);
        assert_eq!(labels(&pool).await, named(&[("You", 7.0), ("Anna", 3.0), ("Speaker 3", 4.0)]));
    }

    #[tokio::test]
    async fn several_people_at_one_microphone_are_not_the_user() {
        let pool = meeting().await;
        sqlx::query("UPDATE transcripts SET audio_end_time = audio_start_time + duration").execute(&pool).await.unwrap();
        SpeakersRepository::rename(&pool, "m", "spk_1", "Anna").await.unwrap();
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
        let spoken = |key: &str, name: Option<&str>, start: f64, end: f64| Spoken { key: key.into(), name: name.map(str::to_string), start, end };
        let before = [spoken("spk_0", Some("Anna"), 0.0, 60.0), spoken("spk_1", Some("Boris"), 60.0, 90.0), spoken("spk_2", None, 90.0, 95.0)];
        // The new one speaks after the end of the old part, but also got a moment of Anna
        let now = [
            spoken("spk_0", None, 0.0, 30.0), spoken("spk_1", None, 30.0, 30.6), spoken("spk_0", None, 30.6, 60.0),
            spoken("spk_2", None, 60.0, 90.0), spoken("spk_1", None, 100.0, 1300.0),
        ];
        assert_eq!(names_for(&before, &now), BTreeMap::from([("spk_0", "Anna"), ("spk_2", "Boris")]));
        // Of Anna only a little is left, and the rest is somebody without a name
        let now = [spoken("spk_0", None, 0.0, 10.0)];
        assert!(names_for(&before, &now).is_empty());
        // Both are one now: the one who said more
        let now = [spoken("spk_0", None, 0.0, 90.0)];
        assert_eq!(names_for(&before, &now), BTreeMap::from([("spk_0", "Anna")]));
    }

    #[tokio::test]
    async fn names_disappear_with_the_meeting() {
        let pool = meeting().await;
        SpeakersRepository::rename(&pool, "m", "spk_0", "Anna").await.unwrap();
        crate::database::repositories::meeting::MeetingsRepository::delete_meeting(&pool, "m").await.unwrap();
        let left: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM meeting_speakers").fetch_one(&pool).await.unwrap();
        assert_eq!(left.0, 0);
    }
}
