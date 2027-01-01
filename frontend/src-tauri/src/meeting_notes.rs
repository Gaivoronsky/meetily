//! What the user writes down during a meeting or later. It helps the summary, and is never shared with the meeting.

use crate::state::AppState;
use sqlx::{SqliteConnection, SqlitePool};
use tauri::{command, State};

pub(crate) async fn read(pool: &SqlitePool, meeting_id: &str) -> Result<String, sqlx::Error> {
    let notes: Option<Option<String>> = sqlx::query_scalar("SELECT notes_markdown FROM meeting_notes WHERE meeting_id = ?").bind(meeting_id).fetch_optional(pool).await?;
    Ok(notes.flatten().unwrap_or_default())
}

async fn write(pool: &SqlitePool, meeting_id: &str, notes: &str) -> Result<(), sqlx::Error> {
    if notes.trim().is_empty() {
        sqlx::query("DELETE FROM meeting_notes WHERE meeting_id = ?").bind(meeting_id).execute(pool).await?;
        return Ok(());
    }
    let now = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO meeting_notes (meeting_id, notes_markdown, created_at, updated_at) VALUES (?, ?, ?, ?)
         ON CONFLICT(meeting_id) DO UPDATE SET notes_markdown = excluded.notes_markdown, updated_at = excluded.updated_at",
    )
    .bind(meeting_id).bind(notes).bind(&now).bind(&now).execute(pool).await?;
    Ok(())
}

/// The notes of `added` come after those of `meeting`, when a meeting was continued.
pub async fn join(connection: &mut SqliteConnection, meeting_id: &str, added: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO meeting_notes (meeting_id, notes_markdown, created_at, updated_at)
         SELECT ?, notes_markdown, created_at, updated_at FROM meeting_notes WHERE meeting_id = ? AND notes_markdown IS NOT NULL
         ON CONFLICT(meeting_id) DO UPDATE SET updated_at = excluded.updated_at,
             notes_markdown = COALESCE(meeting_notes.notes_markdown || char(10) || char(10), '') || excluded.notes_markdown",
    )
    .bind(meeting_id).bind(added).execute(&mut *connection).await?;
    sqlx::query("DELETE FROM meeting_notes WHERE meeting_id = ?").bind(added).execute(connection).await?;
    Ok(())
}

/// The transcript, and what the summary model is told besides it. Without a transcript the notes take its place.
pub async fn add_to_request(pool: &SqlitePool, meeting_id: &str, transcript: String, context: String) -> (String, String) {
    let notes = read(pool, meeting_id).await.unwrap_or_else(|e| {
        log::warn!("The summary is written without the notes: {}", e);
        String::new()
    });
    if transcript.trim().is_empty() && !notes.trim().is_empty() {
        let about = "There is no transcript of this meeting. The source text is what the user of this app wrote down during it.";
        return (notes, format!("{context}\n\n{about}").trim_start().to_string());
    }
    (transcript, with_notes(&context, &notes))
}

fn with_notes(context: &str, notes: &str) -> String {
    let notes = notes.trim();
    if notes.is_empty() {
        return context.to_string();
    }
    let about = "Notes that the user of this app took. They show what matters to the user, and how names are written. \
        Where they and the transcript differ, the transcript tells what was said.";
    format!("{context}\n\n{about}\n\n{notes}").trim_start().to_string()
}

#[command]
pub async fn get_meeting_notes(state: State<'_, AppState>, meeting_id: String) -> Result<String, String> {
    read(state.db_manager.pool(), &meeting_id).await.map_err(|e| e.to_string())
}

#[command]
pub async fn save_meeting_notes(state: State<'_, AppState>, meeting_id: String, notes: String) -> Result<(), String> {
    write(state.db_manager.pool(), &meeting_id, &notes).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn notes_are_kept_joined_and_deleted() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for id in ["a", "b"] {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, '', '', '')").bind(id).execute(&pool).await.unwrap();
        }
        assert_eq!(read(&pool, "a").await.unwrap(), "");
        write(&pool, "b", "Ask about the budget").await.unwrap();
        write(&pool, "b", "Budget: ask Anna").await.unwrap();
        // The first part has none, then one has
        join(&mut *pool.acquire().await.unwrap(), "a", "b").await.unwrap();
        assert_eq!((read(&pool, "a").await.unwrap().as_str(), read(&pool, "b").await.unwrap().as_str()), ("Budget: ask Anna", ""));
        write(&pool, "b", "Launch in May").await.unwrap();
        join(&mut *pool.acquire().await.unwrap(), "a", "b").await.unwrap();
        assert_eq!(read(&pool, "a").await.unwrap(), "Budget: ask Anna\n\nLaunch in May");
        join(&mut *pool.acquire().await.unwrap(), "a", "b").await.unwrap();
        assert_eq!(read(&pool, "a").await.unwrap(), "Budget: ask Anna\n\nLaunch in May");
        // The model gets them with the transcript, or as the text if nothing was said
        let request = |text: &str| add_to_request(&pool, "a", text.to_string(), "A sales call".to_string());
        let (text, context) = request("Hello").await;
        assert!(text == "Hello" && context.starts_with("A sales call") && context.ends_with("Launch in May"));
        let (text, context) = request(" ").await;
        assert!(text.starts_with("Budget: ask Anna") && context.contains("no transcript") && !context.contains("Launch"));
        write(&pool, "a", " ").await.unwrap();
        assert_eq!(request("").await, (String::new(), "A sales call".to_string()));
        assert_eq!(read(&pool, "a").await.unwrap(), "");
        assert!(write(&pool, "none", "x").await.is_err());
    }

    #[test]
    fn the_context_stays_as_it_is_without_notes() {
        assert_eq!(with_notes("A sales call", " \n"), "A sales call");
        assert!(with_notes("", "Anna").starts_with("Notes that") && with_notes("", "Anna").ends_with("\n\nAnna"));
        assert!(with_notes("A sales call", "Anna").starts_with("A sales call\n\nNotes that"));
    }
}
