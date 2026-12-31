use crate::database::models::SummaryProcess;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{SqliteConnection, SqlitePool};
use log::{error, info as log_info};

pub struct SummaryProcessesRepository;

/// Older ones are deleted
const KEPT_VERSIONS: i64 = 20;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SummaryVersion {
    id: i64,
    /// When it was written
    created_at: String,
    /// The first words, to tell it from the others
    beginning: String,
}

/// The old formats have none
fn beginning(result: &str) -> String {
    let result: Value = serde_json::from_str(result).unwrap_or_default();
    result["markdown"].as_str().and_then(crate::meeting_cards::excerpt).unwrap_or_default()
}

impl SummaryProcessesRepository {
    /// Retrieves the current summary process state for a given meeting ID.
    pub async fn get_summary_data(
        pool: &SqlitePool,
        meeting_id: &str,
    ) -> Result<Option<SummaryProcess>, sqlx::Error> {
        sqlx::query_as::<_, SummaryProcess>("SELECT * FROM summary_processes WHERE meeting_id = ?")
            .bind(meeting_id)
            .fetch_optional(pool)
            .await
    }

    pub async fn update_meeting_summary(
        pool: &SqlitePool,
        meeting_id: &str,
        summary: &Value,
    ) -> Result<bool, sqlx::Error> {
        let mut transaction = pool.begin().await?;

        let meeting_exists: bool = sqlx::query("SELECT 1 FROM meetings WHERE id = ?")
            .bind(meeting_id)
            .fetch_optional(&mut *transaction)
            .await?
            .is_some();

        if !meeting_exists {
            log_info!(
                "Attempted to save summary for a non-existent meeting_id: {}",
                meeting_id
            );
            transaction.rollback().await?;
            return Ok(false);
        }

        let result_json = serde_json::to_string(summary);
        if result_json.is_err() {
            error!("Can't convert the json to string for saving to Database");
            transaction.rollback().await?;
            return Ok(false);
        }
        let now = Utc::now();
        let update = sqlx::query("UPDATE summary_processes SET result = ?, updated_at = ? WHERE meeting_id = ?")
            .bind(&result_json.unwrap())
            .bind(now)
            .bind(meeting_id)
            .execute(&mut *transaction)
            .await?;
        if update.rows_affected() == 0 {
            transaction.rollback().await?;
            return Ok(false);
        }

        sqlx::query("UPDATE meetings SET updated_at = ? WHERE id = ?")
            .bind(now)
            .bind(meeting_id)
            .execute(&mut *transaction)
            .await?;

        transaction.commit().await?;

        log_info!(
            "Successfully updated summary and timestamp for meeting_id: {}",
            meeting_id
        );
        Ok(true)
    }

    pub async fn get_summary_data_for_meeting(
        pool: &SqlitePool,
        meeting_id: &str,
    ) -> Result<Option<SummaryProcess>, sqlx::Error> {
        sqlx::query_as::<_, SummaryProcess>(
            "SELECT p.* FROM summary_processes p JOIN transcript_chunks t ON p.meeting_id = t.meeting_id WHERE p.meeting_id = ?",
        )
        .bind(meeting_id)
        .fetch_optional(pool)
        .await
    }

    pub async fn create_or_reset_process(
        pool: &SqlitePool,
        meeting_id: &str,
        started_at: DateTime<Utc>,
    ) -> Result<(), sqlx::Error> {
        log_info!(
            "Creating or resetting summary process for meeting_id: {}",
            meeting_id
        );
        sqlx::query(
            r#"
            INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, start_time, result, error)
            VALUES (?, 'PENDING', ?, ?, ?, NULL, NULL)
            ON CONFLICT(meeting_id) DO UPDATE SET
                status = 'PENDING',
                updated_at = excluded.updated_at,
                start_time = excluded.start_time,
                result_backup = result,
                result_backup_timestamp = excluded.updated_at,
                result = result,
                error = NULL
            "#
        )
        .bind(meeting_id)
        .bind(started_at)
        .bind(started_at)
        .bind(started_at)
        .execute(pool)
        .await?;
        log_info!(
            "Backed up existing summary before regeneration for meeting_id: {}",
            meeting_id
        );
        Ok(())
    }

    pub async fn update_process_completed(
        pool: &SqlitePool,
        meeting_id: &str,
        started_at: DateTime<Utc>,
        result: Value,
        chunk_count: i64,
        processing_time: f64,
    ) -> Result<bool, sqlx::Error> {
        let now = Utc::now();
        let result_str = serde_json::to_string(&result)
            .map_err(|e| sqlx::Error::Protocol(format!("Failed to serialize result: {}", e)))?;

        let mut transaction = pool.begin().await?;
        // `end_time` is still that of the summary before. Its text is in `result`: the user may have changed it since
        // `result_backup` was made. That is why it comes first here, and wherever a summary ends without a new text.
        sqlx::query(
            "INSERT INTO summary_versions (meeting_id, result, created_at)
             SELECT meeting_id, COALESCE(result, result_backup), COALESCE(end_time, result_backup_timestamp, updated_at) FROM summary_processes
             WHERE meeting_id = ? AND start_time = ? AND LOWER(status) = 'pending' AND COALESCE(result, result_backup) != ?",
        )
        .bind(meeting_id)
        .bind(started_at)
        .bind(&result_str)
        .execute(&mut *transaction)
        .await?;
        Self::drop_old_versions(&mut transaction, meeting_id).await?;
        let update = sqlx::query(
            r#"
            UPDATE summary_processes
            SET status = 'completed', result = ?, updated_at = ?, end_time = ?, chunk_count = ?, processing_time = ?, error = NULL, result_backup = NULL, result_backup_timestamp = NULL
            WHERE meeting_id = ? AND start_time = ? AND LOWER(status) = 'pending'
            "#
        )
        .bind(result_str)
        .bind(now)
        .bind(now)
        .bind(chunk_count)
        .bind(processing_time)
        .bind(meeting_id)
        .bind(started_at)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(update.rows_affected() == 1)
    }

    /// The meeting has got a new part now. Without a summary there is nothing to mark, but the first one may just be
    /// written. The next summary is about both again, see `remember_template`.
    pub async fn mark_first_part_only(connection: &mut SqliteConnection, meeting_id: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE summary_processes SET metadata = json_set(CASE WHEN json_valid(metadata) THEN metadata ELSE '{}' END, '$.first_part_only', ?)
             WHERE meeting_id = ? AND (result IS NOT NULL OR LOWER(status) = 'pending')",
        )
        .bind(Utc::now())
        .bind(meeting_id)
        .execute(connection)
        .await?;
        Ok(())
    }

    /// For the filter in the list of meetings. The result itself loses it when the user changes the text. To be called
    /// just before the summary is completed. A part that was added while it was written is not in it: that mark stays.
    pub async fn remember_template(pool: &SqlitePool, meeting_id: &str, started_at: DateTime<Utc>, template_id: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE summary_processes SET metadata = CASE
                 WHEN json_valid(metadata) AND json_extract(metadata, '$.first_part_only') > start_time THEN json_set(metadata, '$.template_id', ?1)
                 ELSE json_object('template_id', ?1) END
             WHERE meeting_id = ?2 AND start_time = ?3 AND LOWER(status) = 'pending'",
        )
        .bind(template_id)
        .bind(meeting_id)
        .bind(started_at)
        .execute(pool)
        .await?;
        Ok(())
    }

    async fn drop_old_versions(connection: &mut SqliteConnection, meeting_id: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "DELETE FROM summary_versions WHERE meeting_id = ?1
             AND id NOT IN (SELECT id FROM summary_versions WHERE meeting_id = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2)",
        )
        .bind(meeting_id)
        .bind(KEPT_VERSIONS)
        .execute(connection)
        .await?;
        Ok(())
    }

    /// Earlier summaries of a meeting, newest first
    pub async fn versions(pool: &SqlitePool, meeting_id: &str) -> Result<Vec<SummaryVersion>, sqlx::Error> {
        let rows: Vec<(i64, String, String)> =
            sqlx::query_as("SELECT id, created_at, result FROM summary_versions WHERE meeting_id = ? ORDER BY created_at DESC, id DESC").bind(meeting_id).fetch_all(pool).await?;
        Ok(rows.into_iter().map(|(id, created_at, result)| SummaryVersion { id, created_at, beginning: beginning(&result) }).collect())
    }

    /// Exchanges the summary of a meeting and an earlier one. Returns the restored one, or nothing if it does not exist
    /// or another one is being written.
    pub async fn restore_version(pool: &SqlitePool, meeting_id: &str, id: i64) -> Result<Option<String>, sqlx::Error> {
        let mut transaction = pool.begin().await?;
        let version: Option<(String, String)> = sqlx::query_as("SELECT result, created_at FROM summary_versions WHERE id = ? AND meeting_id = ?")
            .bind(id).bind(meeting_id).fetch_optional(&mut *transaction).await?;
        let Some((result, created_at)) = version else { return Ok(None) };
        sqlx::query(
            "INSERT INTO summary_versions (meeting_id, result, created_at)
             SELECT meeting_id, result, COALESCE(end_time, updated_at) FROM summary_processes
             WHERE meeting_id = ? AND LOWER(status) != 'pending' AND result IS NOT NULL",
        )
        .bind(meeting_id).execute(&mut *transaction).await?;
        let update = sqlx::query(
            "UPDATE summary_processes SET status = 'completed', result = ?, end_time = ?, updated_at = ?, error = NULL WHERE meeting_id = ? AND LOWER(status) != 'pending'",
        )
        .bind(&result).bind(created_at).bind(Utc::now()).bind(meeting_id).execute(&mut *transaction).await?;
        if update.rows_affected() == 0 {
            return Ok(None);
        }
        sqlx::query("DELETE FROM summary_versions WHERE id = ?").bind(id).execute(&mut *transaction).await?;
        transaction.commit().await?;
        Ok(Some(result))
    }

    pub async fn update_process_failed(
        pool: &SqlitePool,
        meeting_id: &str,
        started_at: DateTime<Utc>,
        error: &str,
    ) -> Result<bool, sqlx::Error> {
        let now = Utc::now();

        let update = sqlx::query(
            r#"
            UPDATE summary_processes
            SET
                status = 'failed',
                error = ?,
                updated_at = ?,
                end_time = ?,
                result = COALESCE(result, result_backup),
                result_backup = NULL,
                result_backup_timestamp = NULL
            WHERE meeting_id = ? AND start_time = ? AND LOWER(status) = 'pending'
            "#,
        )
        .bind(error)
        .bind(now)
        .bind(now)
        .bind(meeting_id)
        .bind(started_at)
        .execute(pool)
        .await?;
        Ok(update.rows_affected() == 1)
    }

    /// After a start nothing is being written any more. A meeting that had a summary before keeps that one, and the time
    /// when it was written.
    pub async fn end_pending(pool: &SqlitePool) -> Result<u64, sqlx::Error> {
        let now = Utc::now();
        let update = sqlx::query(
            "UPDATE summary_processes
             SET status = 'failed', error = 'Tandem was closed before the summary was written.', updated_at = ?,
                 result = COALESCE(result, result_backup), result_backup = NULL, result_backup_timestamp = NULL
             WHERE LOWER(status) = 'pending'",
        )
        .bind(now)
        .execute(pool)
        .await?;
        Ok(update.rows_affected())
    }

    pub async fn update_process_cancelled(
        pool: &SqlitePool,
        meeting_id: &str,
        started_at: DateTime<Utc>,
    ) -> Result<bool, sqlx::Error> {
        let now = Utc::now();

        let update = sqlx::query(
            r#"
            UPDATE summary_processes
            SET
                status = 'cancelled',
                updated_at = ?,
                end_time = ?,
                error = 'Generation was cancelled by user',
                result = COALESCE(result, result_backup),
                result_backup = NULL,
                result_backup_timestamp = NULL
            WHERE meeting_id = ? AND start_time = ? AND LOWER(status) = 'pending'
            "#,
        )
        .bind(now)
        .bind(now)
        .bind(meeting_id)
        .bind(started_at)
        .execute(pool)
        .await?;
        Ok(update.rows_affected() == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn test_pool() -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::query(
            "CREATE TABLE summary_processes (
                meeting_id TEXT PRIMARY KEY,
                status TEXT NOT NULL,
                created_at TEXT,
                updated_at TEXT,
                start_time TEXT,
                result TEXT,
                result_backup TEXT,
                result_backup_timestamp TEXT,
                end_time TEXT,
                chunk_count INTEGER,
                processing_time REAL,
                error TEXT
            )",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("CREATE TABLE summary_versions (id INTEGER PRIMARY KEY AUTOINCREMENT, meeting_id TEXT, result TEXT, created_at TEXT)").execute(&pool).await.unwrap();
        pool
    }

    async fn seed_pending(
        pool: &SqlitePool,
        meeting_id: &str,
        started_at: DateTime<Utc>,
        result: Option<&str>,
        result_backup: Option<&str>,
    ) {
        sqlx::query(
            "INSERT INTO summary_processes (
                meeting_id, status, created_at, updated_at, start_time, result, result_backup
            ) VALUES (?, 'PENDING', ?, ?, ?, ?, ?)",
        )
        .bind(meeting_id)
        .bind(started_at)
        .bind(started_at)
        .bind(started_at)
        .bind(result)
        .bind(result_backup)
        .execute(pool)
        .await
        .unwrap();
    }

    /// The page lets the user change the old summary again if the new one takes very long
    #[tokio::test]
    async fn what_the_user_changes_while_a_new_one_is_written_is_kept() {
        type Summaries = SummaryProcessesRepository;
        for end in ["completed", "failed", "cancelled", "closed"] {
            let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
            sqlx::migrate!("./migrations").run(&pool).await.unwrap();
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('m', '', '', '')").execute(&pool).await.unwrap();
            let (first, second) = (Utc::now() - chrono::Duration::days(3), Utc::now());
            Summaries::create_or_reset_process(&pool, "m", first).await.unwrap();
            assert!(Summaries::update_process_completed(&pool, "m", first, json!({ "markdown": "Old" }), 1, 1.0).await.unwrap());
            sqlx::query("UPDATE summary_processes SET end_time = ?").bind(first).execute(&pool).await.unwrap();
            Summaries::create_or_reset_process(&pool, "m", second).await.unwrap();
            assert!(Summaries::update_meeting_summary(&pool, "m", &json!({ "markdown": "Changed" })).await.unwrap());
            match end {
                "completed" => assert!(Summaries::update_process_completed(&pool, "m", second, json!({ "markdown": "New" }), 1, 1.0).await.unwrap()),
                "failed" => assert!(Summaries::update_process_failed(&pool, "m", second, "x").await.unwrap()),
                "cancelled" => assert!(Summaries::update_process_cancelled(&pool, "m", second).await.unwrap()),
                _ => assert_eq!(Summaries::end_pending(&pool).await.unwrap(), 1),
            }
            let process = Summaries::get_summary_data(&pool, "m").await.unwrap().unwrap();
            if end == "completed" {
                assert_eq!(Summaries::versions(&pool, "m").await.unwrap()[0].beginning, "Changed");
            } else {
                assert_eq!((process.result.unwrap(), process.result_backup), (json!({ "markdown": "Changed" }).to_string(), None), "{end}");
            }
            if end == "closed" {
                assert_eq!(process.end_time, Some(first), "the old one was not written at the start");
            }
        }
    }

    #[tokio::test]
    async fn every_summary_is_kept_and_can_come_back() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('m', '', '', '')").execute(&pool).await.unwrap();
        type Summaries = SummaryProcessesRepository;
        let start = Utc::now();
        let write = |number: i64, text: &'static str| {
            let (pool, at) = (pool.clone(), start + chrono::Duration::seconds(number));
            async move {
                Summaries::create_or_reset_process(&pool, "m", at).await.unwrap();
                assert!(Summaries::update_process_completed(&pool, "m", at, json!({ "markdown": text }), 1, 1.0).await.unwrap());
            }
        };
        let current = || async { serde_json::from_str::<Value>(&Summaries::get_summary_data(&pool, "m").await.unwrap().unwrap().result.unwrap()).unwrap()["markdown"].clone() };
        let beginnings = || async { Summaries::versions(&pool, "m").await.unwrap().into_iter().map(|version| version.beginning).collect::<Vec<_>>() };
        write(1, "# One\n\n**First** and more").await;
        assert!(beginnings().await.is_empty());
        write(2, "Two").await;
        write(3, "Three").await;
        assert_eq!(beginnings().await, ["Two", "First and more"]);

        // A failure adds nothing
        let failed = start + chrono::Duration::seconds(4);
        Summaries::create_or_reset_process(&pool, "m", failed).await.unwrap();
        let first = Summaries::versions(&pool, "m").await.unwrap()[1].id;
        assert_eq!(Summaries::restore_version(&pool, "m", first).await.unwrap(), None, "another one is being written");
        assert_eq!(beginnings().await.len(), 2);
        Summaries::update_process_failed(&pool, "m", failed, "x").await.unwrap();
        assert_eq!((beginnings().await.len(), current().await), (2, json!("Three")));

        assert!(Summaries::restore_version(&pool, "other", first).await.unwrap().is_none());
        assert!(Summaries::restore_version(&pool, "m", first).await.unwrap().unwrap().contains("First"));
        assert_eq!(current().await, json!("# One\n\n**First** and more"));
        assert_eq!(beginnings().await, ["Three", "Two"]);
        for number in 5..40 {
            write(number, if number % 2 == 0 { "Even" } else { "Odd" }).await;
        }
        assert_eq!(beginnings().await.len(), KEPT_VERSIONS as usize);
        sqlx::query("DELETE FROM meetings").execute(&pool).await.unwrap();
        assert!(beginnings().await.is_empty());
    }

    #[tokio::test]
    async fn a_new_part_is_marked_until_a_summary_was_written_after_it() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('m', '', '', '')").execute(&pool).await.unwrap();
        type Summaries = SummaryProcessesRepository;
        let add_part = || async { Summaries::mark_first_part_only(&mut *pool.acquire().await.unwrap(), "m").await.unwrap() };
        let metadata = || async { serde_json::from_str::<Value>(&Summaries::get_summary_data(&pool, "m").await.unwrap().unwrap().metadata.unwrap_or("{}".into())).unwrap() };
        let write = |template: &'static str, is_continued_meanwhile: bool| {
            let (pool, at) = (pool.clone(), Utc::now());
            async move {
                Summaries::create_or_reset_process(&pool, "m", at).await.unwrap();
                if is_continued_meanwhile {
                    Summaries::mark_first_part_only(&mut *pool.acquire().await.unwrap(), "m").await.unwrap();
                }
                Summaries::remember_template(&pool, "m", at, template).await.unwrap();
                assert!(Summaries::update_process_completed(&pool, "m", at, json!({ "markdown": template }), 1, 1.0).await.unwrap());
                at
            }
        };
        // Continued while the first summary is written, which does not know the new part
        write("first", true).await;
        assert!(metadata().await["first_part_only"].is_string());
        let old = write("one", false).await;
        assert_eq!(metadata().await, json!({"template_id": "one"}));
        add_part().await;
        assert!(metadata().await["first_part_only"].is_string());
        // One that is finished already does not change anything
        Summaries::remember_template(&pool, "m", old, "late").await.unwrap();
        assert_eq!(metadata().await["template_id"], "one");
        write("two", false).await;
        assert_eq!(metadata().await, json!({"template_id": "two"}));
        write("three", true).await;
        let last = metadata().await;
        assert!(last["template_id"] == "three" && last["first_part_only"].is_string());
    }

    #[tokio::test]
    async fn terminal_compare_and_set_preserves_first_writer() {
        let pool = test_pool().await;
        let completed_start = Utc::now();
        seed_pending(&pool, "completed-first", completed_start, None, None).await;
        assert!(
            SummaryProcessesRepository::update_process_completed(
                &pool,
                "completed-first",
                completed_start,
                json!({"markdown": "completed"}),
                1,
                1.0,
            )
            .await
            .unwrap()
        );
        assert!(
            !SummaryProcessesRepository::update_process_cancelled(
                &pool,
                "completed-first",
                completed_start,
            )
            .await
            .unwrap()
        );
        let completed_status: String = sqlx::query_scalar(
            "SELECT status FROM summary_processes WHERE meeting_id = 'completed-first'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(completed_status, "completed");

        let cancelled_start = completed_start + chrono::Duration::nanoseconds(1);
        let previous = r#"{"markdown":"previous"}"#;
        seed_pending(
            &pool,
            "cancelled-first",
            cancelled_start,
            Some(previous),
            Some(previous),
        )
        .await;
        assert!(
            SummaryProcessesRepository::update_process_cancelled(
                &pool,
                "cancelled-first",
                cancelled_start,
            )
            .await
            .unwrap()
        );
        assert!(
            !SummaryProcessesRepository::update_process_completed(
                &pool,
                "cancelled-first",
                cancelled_start,
                json!({"markdown": "completed"}),
                1,
                1.0,
            )
            .await
            .unwrap()
        );
        let cancelled: (String, String) = sqlx::query_as(
            "SELECT status, result FROM summary_processes WHERE meeting_id = 'cancelled-first'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(cancelled, ("cancelled".to_string(), previous.to_string()));
    }

    #[tokio::test]
    async fn cancelled_compare_and_set_rejects_stale_start_time() {
        let pool = test_pool().await;
        let current_start = Utc::now();
        seed_pending(&pool, "stale-cancel", current_start, None, None).await;
        assert!(
            !SummaryProcessesRepository::update_process_cancelled(
                &pool,
                "stale-cancel",
                current_start - chrono::Duration::nanoseconds(1),
            )
            .await
            .unwrap()
        );
        let status: String =
            sqlx::query_scalar("SELECT status FROM summary_processes WHERE meeting_id = 'stale-cancel'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status, "PENDING");
    }
}
