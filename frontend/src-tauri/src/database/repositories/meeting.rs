use crate::api::{MeetingDetails, MeetingTranscript};
use crate::database::models::{MeetingModel, Transcript};
use crate::database::repositories::voice::VoicesRepository;
use chrono::Utc;
use sqlx::{Connection, Error as SqlxError, SqliteConnection, SqlitePool};
use std::collections::HashMap;
use log::{error, info};

pub struct MeetingsRepository;

impl MeetingsRepository {
    pub async fn get_meetings(pool: &SqlitePool) -> Result<Vec<MeetingModel>, sqlx::Error> {
        let meetings =
            sqlx::query_as::<_, MeetingModel>("SELECT * FROM meetings ORDER BY created_at DESC")
                .fetch_all(pool)
                .await?;
        Ok(meetings)
    }

    /// Those that have one of these folders, by folder. The oldest, if there are two.
    pub async fn of_folders(pool: &SqlitePool, folders: Vec<String>) -> Result<HashMap<String, String>, sqlx::Error> {
        let mut found = HashMap::new();
        for folder in folders {
            let id: Option<String> = sqlx::query_scalar("SELECT id FROM meetings WHERE folder_path = ? ORDER BY created_at LIMIT 1")
                .bind(&folder)
                .fetch_optional(pool)
                .await?;
            found.extend(id.map(|id| (folder, id)));
        }
        Ok(found)
    }

    pub async fn delete_meeting(pool: &SqlitePool, meeting_id: &str) -> Result<bool, SqlxError> {
        if meeting_id.trim().is_empty() {
            return Err(SqlxError::Protocol(
                "meeting_id cannot be empty".to_string(),
            ));
        }

        let mut conn = pool.acquire().await?;
        let mut transaction = conn.begin().await?;

        match delete_meeting_with_transaction(&mut transaction, meeting_id).await {
            Ok(success) => {
                if success {
                    transaction.commit().await?;
                    info!(
                        "Successfully deleted meeting {} and all associated data",
                        meeting_id
                    );
                    Ok(true)
                } else {
                    transaction.rollback().await?;
                    Ok(false)
                }
            }
            Err(e) => {
                let _ = transaction.rollback().await;
                error!("Failed to delete meeting {}: {}", meeting_id, e);
                Err(e)
            }
        }
    }

    pub async fn get_meeting(
        pool: &SqlitePool,
        meeting_id: &str,
    ) -> Result<Option<MeetingDetails>, SqlxError> {
        if meeting_id.trim().is_empty() {
            return Err(SqlxError::Protocol(
                "meeting_id cannot be empty".to_string(),
            ));
        }

        let mut conn = pool.acquire().await?;
        let mut transaction = conn.begin().await?;

        // Get meeting details
        let meeting: Option<MeetingModel> =
            sqlx::query_as("SELECT id, title, created_at, updated_at, folder_path FROM meetings WHERE id = ?")
                .bind(meeting_id)
                .fetch_optional(&mut *transaction)
                .await?;

        if meeting.is_none() {
            transaction.rollback().await?;
            return Err(SqlxError::RowNotFound);
        }

        if let Some(meeting) = meeting {
            // Get all transcripts for this meeting
            let transcripts =
                sqlx::query_as::<_, Transcript>("SELECT * FROM transcripts WHERE meeting_id = ?")
                    .bind(meeting_id)
                    .fetch_all(&mut *transaction)
                    .await?;

            transaction.commit().await?;

            // Convert Transcript to MeetingTranscript
            let meeting_transcripts = transcripts
                .into_iter()
                .map(|t| MeetingTranscript {
                    id: t.id,
                    text: t.transcript,
                    timestamp: t.timestamp,
                    audio_start_time: t.audio_start_time,
                    audio_end_time: t.audio_end_time,
                    duration: t.duration,
                    speaker: t.speaker,
                })
                .collect::<Vec<_>>();

            Ok(Some(MeetingDetails {
                id: meeting.id,
                title: meeting.title,
                created_at: meeting.created_at.0.to_rfc3339(),
                updated_at: meeting.updated_at.0.to_rfc3339(),
                transcripts: meeting_transcripts,
            }))
        } else {
            transaction.rollback().await?;
            Ok(None)
        }
    }

    /// Get meeting metadata without transcripts (for pagination)
    pub async fn get_meeting_metadata(
        pool: &SqlitePool,
        meeting_id: &str,
    ) -> Result<Option<MeetingModel>, SqlxError> {
        if meeting_id.trim().is_empty() {
            return Err(SqlxError::Protocol(
                "meeting_id cannot be empty".to_string(),
            ));
        }

        let meeting: Option<MeetingModel> =
            sqlx::query_as("SELECT id, title, created_at, updated_at, folder_path FROM meetings WHERE id = ?")
                .bind(meeting_id)
                .fetch_optional(pool)
                .await?;

        Ok(meeting)
    }

    /// Get meeting transcripts with pagination support
    pub async fn get_meeting_transcripts_paginated(
        pool: &SqlitePool,
        meeting_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<Transcript>, i64), SqlxError> {
        if meeting_id.trim().is_empty() {
            return Err(SqlxError::Protocol(
                "meeting_id cannot be empty".to_string(),
            ));
        }

        // Get total count of transcripts for this meeting
        let total: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM transcripts WHERE meeting_id = ?"
        )
        .bind(meeting_id)
        .fetch_one(pool)
        .await?;

        // Get paginated transcripts ordered by audio_start_time
        let transcripts = sqlx::query_as::<_, Transcript>(
            "SELECT * FROM transcripts
             WHERE meeting_id = ?
             ORDER BY audio_start_time ASC, rowid
             LIMIT ? OFFSET ?"
        )
        .bind(meeting_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;

        Ok((transcripts, total.0))
    }

    pub async fn update_meeting_title(
        pool: &SqlitePool,
        meeting_id: &str,
        new_title: &str,
    ) -> Result<bool, SqlxError> {
        if meeting_id.trim().is_empty() {
            return Err(SqlxError::Protocol(
                "meeting_id cannot be empty".to_string(),
            ));
        }

        let mut conn = pool.acquire().await?;
        let mut transaction = conn.begin().await?;

        let now = Utc::now().naive_utc();

        let rows_affected =
            sqlx::query("UPDATE meetings SET title = ?, updated_at = ? WHERE id = ?")
                .bind(new_title)
                .bind(now)
                .bind(meeting_id)
                .execute(&mut *transaction)
                .await?;
        if rows_affected.rows_affected() == 0 {
            transaction.rollback().await?;
            return Ok(false);
        }
        transaction.commit().await?;
        Ok(true)
    }

    pub async fn update_meeting_name(
        pool: &SqlitePool,
        meeting_id: &str,
        new_title: &str,
    ) -> Result<bool, SqlxError> {
        let mut transaction = pool.begin().await?;
        let now = Utc::now();

        // Update meetings table
        let meeting_update =
            sqlx::query("UPDATE meetings SET title = ?, updated_at = ? WHERE id = ?")
                .bind(new_title)
                .bind(now)
                .bind(meeting_id)
                .execute(&mut *transaction)
                .await?;

        if meeting_update.rows_affected() == 0 {
            transaction.rollback().await?;
            return Ok(false); // Meeting not found
        }

        // Update transcript_chunks table
        sqlx::query("UPDATE transcript_chunks SET meeting_name = ? WHERE meeting_id = ?")
            .bind(new_title)
            .bind(meeting_id)
            .execute(&mut *transaction)
            .await?;

        transaction.commit().await?;
        Ok(true)
    }
}

async fn delete_meeting_with_transaction(
    transaction: &mut SqliteConnection,
    meeting_id: &str,
) -> Result<bool, SqlxError> {
    // Check if meeting exists
    let meeting_exists: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM meetings WHERE id = ?")
        .bind(meeting_id)
        .fetch_optional(&mut *transaction)
        .await?;

    if meeting_exists.is_none() {
        error!("Meeting {} not found for deletion", meeting_id);
        return Ok(false);
    }

    // The samples of voices stay with their people
    VoicesRepository::keep_title(transaction, meeting_id).await?;

    // Delete from related tables in proper order
    // 1. Delete from transcript_chunks
    sqlx::query("DELETE FROM transcript_chunks WHERE meeting_id = ?")
        .bind(meeting_id)
        .execute(&mut *transaction)
        .await?;

    // 2. Delete from summary_processes
    sqlx::query("DELETE FROM summary_processes WHERE meeting_id = ?")
        .bind(meeting_id)
        .execute(&mut *transaction)
        .await?;

    // 3. Delete from transcripts
    sqlx::query("DELETE FROM transcripts WHERE meeting_id = ?")
        .bind(meeting_id)
        .execute(&mut *transaction)
        .await?;

    // 4. Finally, delete the meeting. What refers to it with ON DELETE CASCADE goes too, like its tasks, and also
    // `meeting_chat`: the chats of older versions, which nothing shows or writes any more
    let result = sqlx::query("DELETE FROM meetings WHERE id = ?")
        .bind(meeting_id)
        .execute(&mut *transaction)
        .await?;

    Ok(result.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_recording_is_found_by_its_folder() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for (id, folder) in [("late", Some("/a")), ("early", Some("/a")), ("b", Some("/b")), ("c", None)] {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES (?, '', ?, '', ?)")
                .bind(id).bind(if id == "early" { "2026-01-01" } else { "2026-01-02" }).bind(folder).execute(&pool).await.unwrap();
        }
        let found = MeetingsRepository::of_folders(&pool, ["/a", "/b", "/c"].map(String::from).to_vec()).await.unwrap();
        assert_eq!(found, HashMap::from([("/a", "early"), ("/b", "b")].map(|(folder, id)| (folder.to_string(), id.to_string()))));
    }

    #[tokio::test]
    async fn a_sample_of_a_voice_stays_when_its_meeting_is_deleted() {
        use crate::database::repositories::voice::made_up;
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        made_up::add_people(&pool, &["anna"]).await;
        for id in ["m", "n"] {
            made_up::add_meeting(&pool, id).await;
            made_up::add_sample(&pool, &format!("of {id}"), "anna", id, 1).await;
        }
        made_up::add_answers(&pool, &["m spk_0 refused anna", "n spk_0 refused anna"]).await;
        // It has got another title since the sample was made
        assert!(MeetingsRepository::update_meeting_title(&pool, "m", "Plan").await.unwrap());
        let before = VoicesRepository::of_person(&pool, "anna").await.unwrap();
        assert!(MeetingsRepository::delete_meeting(&pool, "m").await.unwrap());

        let mut expected = before.clone();
        expected.iter_mut().filter(|sample| sample.id == "of m").for_each(|sample| sample.meeting_id = None);
        assert!(expected != before && expected.iter().any(|sample| sample.title == "Plan" && sample.date.is_some()));
        assert_eq!(VoicesRepository::of_person(&pool, "anna").await.unwrap(), expected);
        assert_eq!(made_up::answers(&pool).await, ["n spk_0 refused anna"]);
    }

    #[tokio::test]
    async fn tasks_go_with_their_meeting() {
        use crate::database::repositories::task::made_up::{database, owners, put_task};
        use crate::database::repositories::task::TasksRepository;
        let pool = database().await;
        crate::database::repositories::voice::made_up::add_meeting(&pool, "n").await;
        for (id, meeting) in [("a", "m"), ("b", "n")] {
            put_task(&pool, id, meeting, "spk_0").await;
            TasksRepository::search_ended(&mut *pool.acquire().await.unwrap(), meeting, None).await.unwrap();
        }
        TasksRepository::add(&pool, "Buy coffee", None, None, None).await.unwrap();
        assert!(MeetingsRepository::delete_meeting(&pool, "m").await.unwrap());
        let left: (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM tasks), (SELECT count(*) FROM task_people), (SELECT count(*) FROM task_searches)").fetch_one(&pool).await.unwrap();
        assert_eq!(left, (2, 1, 1));
        sqlx::query("DELETE FROM tasks WHERE meeting_id IS NULL").execute(&pool).await.unwrap();
        assert_eq!(owners(&pool).await, ["b spk_0 Speaker 1"]);
    }

    #[tokio::test]
    async fn an_old_chat_stays_until_its_meeting_is_deleted() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for id in ["a", "b"] {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, '', '', '')").bind(id).execute(&pool).await.unwrap();
            sqlx::query("INSERT INTO meeting_chat (meeting_id, question, answer, model) VALUES (?, '?', '!', 'opus')").bind(id).execute(&pool).await.unwrap();
        }
        assert!(MeetingsRepository::delete_meeting(&pool, "a").await.unwrap());
        let left: Vec<String> = sqlx::query_scalar("SELECT meeting_id FROM meeting_chat").fetch_all(&pool).await.unwrap();
        assert_eq!(left, ["b"]);
    }
}
