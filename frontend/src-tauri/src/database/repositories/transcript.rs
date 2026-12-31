use crate::api::{TranscriptSearchResult, TranscriptSegment};
use chrono::Utc;
use sqlx::{Connection, Error as SqlxError, SqlitePool};
use log::{error, info};
use uuid::Uuid;

pub struct TranscriptsRepository;

impl TranscriptsRepository {
    /// Saves a new meeting and its associated transcript segments.
    /// This function uses a transaction to ensure that either both the meeting
    /// and all its transcripts are saved, or none of them are.
    pub async fn save_transcript(
        pool: &SqlitePool,
        meeting_title: &str,
        transcripts: &[TranscriptSegment],
        folder_path: Option<String>,
    ) -> Result<String, SqlxError> {
        let meeting_id = format!("meeting-{}", Uuid::new_v4());
        let program = folder_path.as_ref().and_then(|folder| crate::meeting_program::of_recording(folder.as_ref()));

        let mut conn = pool.acquire().await?;
        let mut transaction = conn.begin().await?;

        let now = Utc::now();

        // 1. Create the new meeting
        let result = sqlx::query(
            "INSERT INTO meetings (id, title, created_at, updated_at, folder_path, app_id, app_name) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&meeting_id)
        .bind(meeting_title)
        .bind(now)
        .bind(now)
        .bind(&folder_path)
        .bind(program.as_ref().map(|program| &program.id))
        .bind(program.as_ref().map(|program| &program.name))
        .execute(&mut *transaction)
        .await;

        if let Err(e) = result {
            error!("Failed to create meeting with id {}: {}", meeting_id, e);
            return Err(e);
        }

        info!("Successfully created meeting with id: {}", meeting_id);

        // 2. Save each transcript segment with audio timing fields
        for segment in transcripts {
            let transcript_id = format!("transcript-{}", Uuid::new_v4());
            let result = sqlx::query(
                "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration)
                 VALUES (?, ?, ?, ?, ?, ?, ?)"
            )
            .bind(&transcript_id)
            .bind(&meeting_id)
            .bind(&segment.text)
            .bind(&segment.timestamp)
            .bind(segment.audio_start_time)
            .bind(segment.audio_end_time)
            .bind(segment.duration)
            .execute(&mut *transaction)
            .await;

            if let Err(e) = result {
                error!("Failed to save transcript segment for meeting {}: {}", meeting_id, e);
                return Err(e);
            }
        }

        info!(
            "Successfully saved {} transcript segments for meeting {}",
            transcripts.len(),
            meeting_id
        );

        // Commit the transaction
        transaction.commit().await?;

        Ok(meeting_id)
    }

    /// The first line with the text in every meeting that has one, the newest meetings first, with some context.
    ///
    /// SQLite ignores case only in Latin letters, so the text is also looked for as people write it:
    /// "релиз" finds "Релиз" and "РЕЛИЗ".
    pub async fn search_transcripts(
        pool: &SqlitePool,
        query: &str,
    ) -> Result<Vec<TranscriptSearchResult>, SqlxError> {
        let query = query.trim().to_lowercase();
        let Some(first) = query.chars().next() else {
            return Ok(Vec::new());
        };
        let capitalized = first.to_uppercase().chain(query.chars().skip(1)).collect::<String>();
        let pattern = |text: &str| {
            let literal = text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            format!("%{}%", literal)
        };

        // SQLite takes the other columns from the row with the smallest value
        let rows = sqlx::query_as::<_, (String, String, String, String, f64)>(
            "SELECT m.id, m.title, t.transcript, t.timestamp, MIN(COALESCE(t.audio_start_time, 0.0))
             FROM transcripts t JOIN meetings m ON m.id = t.meeting_id
             WHERE t.transcript LIKE ?1 ESCAPE '\\' OR t.transcript LIKE ?2 ESCAPE '\\' OR t.transcript LIKE ?3 ESCAPE '\\'
             GROUP BY m.id
             ORDER BY m.created_at DESC",
        )
        .bind(pattern(&query))
        .bind(pattern(&capitalized))
        .bind(pattern(&query.to_uppercase()))
        .fetch_all(pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|(id, title, transcript, timestamp, _)| TranscriptSearchResult {
                match_context: Self::get_match_context(&transcript, &query),
                id,
                title,
                timestamp,
            })
            .collect())
    }

    /// Up to 100 letters on each side of the first match. `query` is in lower case.
    fn get_match_context(transcript: &str, query: &str) -> String {
        const AROUND: usize = 100;
        let letters: Vec<char> = transcript.chars().collect();
        // Letter by letter, so that the positions are the same as in the original text
        let lower: Vec<char> = letters.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
        let wanted: Vec<char> = query.chars().collect();
        let found = lower.windows(wanted.len().max(1)).position(|window| window == wanted).unwrap_or(0);
        let start = found.saturating_sub(AROUND);
        let end = (found + wanted.len() + AROUND).min(letters.len());
        format!(
            "{}{}{}",
            if start > 0 { "..." } else { "" },
            letters[start..end].iter().collect::<String>(),
            if end < letters.len() { "..." } else { "" }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_reason_is_told_if_a_meeting_cannot_be_saved() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let line: TranscriptSegment = serde_json::from_value(serde_json::json!({ "id": "", "text": "Hello.", "timestamp": "" })).unwrap();
        // SQLite ends the transaction by itself then
        for table in ["transcripts", "meetings"] {
            let trigger = format!("CREATE TRIGGER full_{table} BEFORE INSERT ON {table} BEGIN SELECT RAISE(ROLLBACK, 'database or disk is full'); END");
            sqlx::query(&trigger).execute(&pool).await.unwrap();
            let error = TranscriptsRepository::save_transcript(&pool, "", std::slice::from_ref(&line), None).await.unwrap_err();
            assert!(error.to_string().contains("disk is full"), "{table}: {error}");
        }
    }

    #[tokio::test]
    async fn a_long_meeting_does_not_hide_an_older_one() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for (id, created) in [("old", "2026-01-01"), ("new", "2026-02-01")] {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, '', ?, '')")
                .bind(id).bind(created).execute(&pool).await.unwrap();
        }
        for n in (0..700).rev() {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time) VALUES (?, 'new', ?, '', ?)")
                .bind(format!("n{n}")).bind(format!("budget {n}")).bind(n as f64 + 0.5).execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp) VALUES ('o', 'old', 'The budget', '')")
            .execute(&pool).await.unwrap();
        let found = TranscriptsRepository::search_transcripts(&pool, "budget").await.unwrap();
        let found: Vec<_> = found.iter().map(|m| (m.id.as_str(), m.match_context.as_str())).collect();
        assert_eq!(found, [("new", "budget 0"), ("old", "The budget")]);
    }

    #[tokio::test]
    async fn russian_words_are_found_and_shown_whole() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('m', 'Созвон', '', '')")
            .execute(&pool).await.unwrap();
        let around = "ещё немного слов вокруг, ".repeat(8);
        for (id, text) in [
            ("1", format!("{around}Релиз переносим на 100% готовности{around}")),
            ("2", "Ничего общего".to_string()),
        ] {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp) VALUES (?, 'm', ?, '')")
                .bind(id).bind(text).execute(&pool).await.unwrap();
        }
        for query in ["релиз", "Релиз", "РЕЛИЗ", "лиз пере", " релиз "] {
            let found = TranscriptsRepository::search_transcripts(&pool, query).await.unwrap();
            assert_eq!(found.len(), 1, "{query}");
            let context = &found[0].match_context;
            assert!(context.contains("Релиз переносим"), "{query}: {context}");
            assert!(context.starts_with("...") && context.ends_with("...") && context.chars().count() < 260);
        }
        // Not patterns of SQL
        assert_eq!(TranscriptsRepository::search_transcripts(&pool, "100%").await.unwrap().len(), 1);
        assert!(TranscriptsRepository::search_transcripts(&pool, "р_лиз").await.unwrap().is_empty());
        assert!(TranscriptsRepository::search_transcripts(&pool, "%").await.unwrap().len() == 1);
    }
}
