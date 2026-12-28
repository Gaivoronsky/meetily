//! Speakers of a meeting: `transcripts.speaker` keys and the names given to them.

use serde::Serialize;
use sqlx::{SqliteConnection, SqlitePool};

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

    /// Forget the names of a meeting: after a new transcription the keys mean other people.
    pub async fn clear_names(connection: &mut SqliteConnection, meeting_id: &str) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM meeting_speakers WHERE meeting_id = ?")
            .bind(meeting_id)
            .execute(connection)
            .await?;
        Ok(())
    }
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
    async fn names_disappear_with_the_meeting_and_a_new_transcription() {
        let pool = meeting().await;
        SpeakersRepository::rename(&pool, "m", "spk_0", "Anna").await.unwrap();
        SpeakersRepository::clear_names(&mut *pool.acquire().await.unwrap(), "m").await.unwrap();
        assert_eq!(labels(&pool).await[0].0, "Speaker 1");

        SpeakersRepository::rename(&pool, "m", "spk_0", "Anna").await.unwrap();
        crate::database::repositories::meeting::MeetingsRepository::delete_meeting(&pool, "m").await.unwrap();
        let left: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM meeting_speakers").fetch_one(&pool).await.unwrap();
        assert_eq!(left.0, 0);
    }
}
