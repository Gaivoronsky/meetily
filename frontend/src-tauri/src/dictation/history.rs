//! Past dictations.

use serde::Serialize;
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};

pub fn audio_path(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("dictations").join(format!("{id}.wav"))
}

#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct Dictation {
    pub id: String,
    /// RFC 3339, UTC
    pub created_at: String,
    pub raw_text: String,
    pub result: Option<String>,
    pub error: Option<String>,
    pub mode_name: String,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub duration_ms: i64,
    pub voice_ms: i64,
    pub language_ms: Option<i64>,
    pub words: i64,
}

#[derive(Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Stats {
    pub words: i64,
    pub duration_ms: i64,
}

/// In `error` while the text is being written. The page knows it too.
pub const PENDING: &str = "pending";

/// After a start nothing is being written any more.
pub async fn end_pending(pool: &SqlitePool) -> sqlx::Result<()> {
    sqlx::query("UPDATE dictations SET error = ? WHERE error = ?")
        .bind("Meetily was closed before this was written. Process it again.")
        .bind(PENDING)
        .execute(pool)
        .await?;
    Ok(())
}

/// Like `save`, but not if the user has deleted it meanwhile.
pub async fn update(pool: &SqlitePool, dictation: &Dictation) -> sqlx::Result<bool> {
    let exists = get(pool, &dictation.id).await?.is_some();
    if exists {
        save(pool, dictation).await?;
    }
    Ok(exists)
}

pub async fn save(pool: &SqlitePool, dictation: &Dictation) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT OR REPLACE INTO dictations (id, created_at, raw_text, result, error, mode_name, app_id, app_name,
         duration_ms, voice_ms, language_ms, words) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&dictation.id)
    .bind(&dictation.created_at)
    .bind(&dictation.raw_text)
    .bind(&dictation.result)
    .bind(&dictation.error)
    .bind(&dictation.mode_name)
    .bind(&dictation.app_id)
    .bind(&dictation.app_name)
    .bind(dictation.duration_ms)
    .bind(dictation.voice_ms)
    .bind(dictation.language_ms)
    .bind(dictation.words)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get(pool: &SqlitePool, id: &str) -> sqlx::Result<Option<Dictation>> {
    sqlx::query_as("SELECT * FROM dictations WHERE id = ?").bind(id).fetch_optional(pool).await
}

/// Newest first. An empty query finds all.
pub async fn list(pool: &SqlitePool, query: &str, limit: i64, offset: i64) -> sqlx::Result<Vec<Dictation>> {
    // SQLite compares other letters than A to Z only exactly, so here is no LIKE
    let query = query.trim().to_lowercase();
    if !query.is_empty() {
        let all: Vec<Dictation> = sqlx::query_as("SELECT * FROM dictations ORDER BY created_at DESC, id").fetch_all(pool).await?;
        let has = |text: &Option<String>| text.as_ref().is_some_and(|text| text.to_lowercase().contains(&query));
        let found = all.into_iter().filter(|d| d.raw_text.to_lowercase().contains(&query) || has(&d.result) || has(&d.app_name));
        return Ok(found.skip(offset as usize).take(limit as usize).collect());
    }
    sqlx::query_as("SELECT * FROM dictations ORDER BY created_at DESC, id LIMIT ? OFFSET ?")
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await
}

pub async fn delete(pool: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let done = sqlx::query("DELETE FROM dictations WHERE id = ?").bind(id).execute(pool).await?;
    Ok(done.rows_affected() > 0)
}

/// Returns the IDs of what was deleted.
pub async fn delete_before(pool: &SqlitePool, created_at: &str) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("DELETE FROM dictations WHERE created_at < ? RETURNING id").bind(created_at).fetch_all(pool).await
}

pub async fn stats(pool: &SqlitePool) -> sqlx::Result<Stats> {
    sqlx::query_as("SELECT COALESCE(SUM(words), 0) AS words, COALESCE(SUM(duration_ms), 0) AS duration_ms FROM dictations WHERE words > 0")
        .fetch_one(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn dictations_are_kept_newest_first() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql(include_str!("../../migrations/20261229000000_add_dictations.sql")).execute(&pool).await.unwrap();
        let dictation = |id: &str, day: u8| Dictation {
            id: id.into(),
            created_at: format!("2026-12-{day:02}T10:00:00Z"),
            raw_text: "two words".into(),
            result: None,
            error: None,
            mode_name: "Voice to text".into(),
            app_id: None,
            app_name: None,
            duration_ms: 1500,
            voice_ms: 90,
            language_ms: None,
            words: 2,
        };
        assert_eq!(stats(&pool).await.unwrap(), Stats { words: 0, duration_ms: 0 });
        save(&pool, &dictation("old", 1)).await.unwrap();
        save(&pool, &dictation("new", 2)).await.unwrap();
        let again = Dictation { result: Some("Two words.".into()), ..dictation("old", 1) };
        save(&pool, &again).await.unwrap();
        assert_eq!(list(&pool, "", 10, 0).await.unwrap(), [dictation("new", 2), again]);
        assert_eq!(stats(&pool).await.unwrap(), Stats { words: 4, duration_ms: 3000 });
        let pending = Dictation { error: Some(PENDING.into()), ..dictation("pending", 4) };
        assert!(!update(&pool, &pending).await.unwrap());
        save(&pool, &pending).await.unwrap();
        end_pending(&pool).await.unwrap();
        assert!(get(&pool, "pending").await.unwrap().unwrap().error.unwrap().contains("closed"));
        assert!(update(&pool, &dictation("pending", 4)).await.unwrap());
        assert!(delete(&pool, "pending").await.unwrap());
        let russian = Dictation { raw_text: "Добрый День".into(), ..dictation("russian", 3) };
        save(&pool, &russian).await.unwrap();
        assert_eq!(list(&pool, "добрый день", 10, 0).await.unwrap(), [russian.clone()]);
        assert_eq!(get(&pool, "russian").await.unwrap(), Some(russian));
        assert_eq!(delete_before(&pool, "2026-12-01T12:00:00Z").await.unwrap(), ["old"]);
        save(&pool, &dictation("old", 1)).await.unwrap();
        assert!(delete(&pool, "old").await.unwrap() && !delete(&pool, "old").await.unwrap());
    }
}
