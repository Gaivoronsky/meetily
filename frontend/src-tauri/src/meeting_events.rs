//! The event of the calendar that a recording belongs to: its title names the meeting, and the people who were invited
//! are offered as names for the speakers. Only if the user has switched that on, see `calendar::Settings`.
//! The names stay in the database: Claude, the files of a recording and shared files do not get the list. Only the model
//! that writes the summary does. The title is a title like every other.

use crate::state::AppState;
use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};
use std::collections::HashMap;
use tauri::{command, State};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub title: String,
    pub attendees: Vec<String>,
}

fn names(json: &str) -> Vec<String> {
    serde_json::from_str(json).unwrap_or_default()
}

async fn keep(pool: &SqlitePool, meeting_id: &str, event: &Event) -> Result<(), sqlx::Error> {
    let mut transaction = pool.begin().await?;
    if !event.title.trim().is_empty() {
        sqlx::query("UPDATE meetings SET title = ? WHERE id = ?").bind(event.title.trim()).bind(meeting_id).execute(&mut *transaction).await?;
    }
    write(&mut transaction, meeting_id, event.title.trim(), &event.attendees).await?;
    transaction.commit().await
}

async fn write(connection: &mut SqliteConnection, meeting_id: &str, title: &str, attendees: &[String]) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT OR REPLACE INTO meeting_events (meeting_id, title, attendees) VALUES (?, ?, ?)")
        .bind(meeting_id).bind(title).bind(serde_json::json!(attendees).to_string()).execute(connection).await?;
    Ok(())
}

async fn read(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Option<Event>, sqlx::Error> {
    let row: Option<(String, String)> = sqlx::query_as("SELECT title, attendees FROM meeting_events WHERE meeting_id = ?").bind(meeting_id).fetch_optional(connection).await?;
    Ok(row.map(|(title, attendees)| Event { title, attendees: names(&attendees) }))
}

/// By meeting, for the filter in the list
pub async fn all_attendees(connection: &mut SqliteConnection) -> Result<HashMap<String, Vec<String>>, sqlx::Error> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT meeting_id, attendees FROM meeting_events").fetch_all(connection).await?;
    Ok(rows.into_iter().map(|(id, attendees)| (id, names(&attendees))).collect())
}

/// The people of `added` come after those of `meeting`, when a meeting was continued.
pub async fn join(connection: &mut SqliteConnection, meeting_id: &str, added: &str) -> Result<(), sqlx::Error> {
    let Some(new) = read(connection, added).await? else { return Ok(()) };
    let mut event = read(connection, meeting_id).await?.unwrap_or(Event { title: new.title, attendees: Vec::new() });
    for name in new.attendees {
        if !event.attendees.contains(&name) {
            event.attendees.push(name);
        }
    }
    write(connection, meeting_id, &event.title, &event.attendees).await?;
    sqlx::query("DELETE FROM meeting_events WHERE meeting_id = ?").bind(added).execute(connection).await?;
    Ok(())
}

/// The title is that of the calendar, by which the user knows the meeting. A summary does not replace it.
pub async fn names_the_meeting(pool: &SqlitePool, meeting_id: &str) -> bool {
    let found: Result<Option<i64>, _> = sqlx::query_scalar("SELECT 1 FROM meeting_events e JOIN meetings m ON m.id = e.meeting_id WHERE m.id = ? AND e.title != '' AND e.title = m.title")
        .bind(meeting_id).fetch_optional(pool).await;
    matches!(found, Ok(Some(_)))
}

/// What the summary model is told besides the transcript
pub async fn add_to_context(pool: &SqlitePool, meeting_id: &str, context: String) -> String {
    let event = match pool.acquire().await {
        Ok(mut connection) => read(&mut connection, meeting_id).await,
        Err(e) => Err(e),
    };
    let attendees = event.map(|event| event.map(|event| event.attendees).unwrap_or_default()).unwrap_or_else(|e| {
        log::warn!("The summary is written without the names of the calendar: {}", e);
        Vec::new()
    });
    with_attendees(&context, &attendees)
}

fn with_attendees(context: &str, attendees: &[String]) -> String {
    if attendees.is_empty() {
        return context.to_string();
    }
    let about = "People who were invited to the meeting, from the calendar. They only show how names are written. \
        It is not known who of them came, so do not list them as attendees, and do not give them words or tasks that the transcript does not give them.";
    format!("{context}\n\n{about}\n\n{}", attendees.join(", ")).trim_start().to_string()
}

#[command]
pub async fn keep_calendar_event(state: State<'_, AppState>, meeting_id: String, event: Event) -> Result<(), String> {
    keep(state.db_manager.pool(), &meeting_id, &event).await.map_err(|e| e.to_string())
}

#[command]
pub async fn get_meeting_attendees(state: State<'_, AppState>, meeting_id: String) -> Result<Vec<String>, String> {
    let mut connection = state.db_manager.pool().acquire().await.map_err(|e| e.to_string())?;
    let event = read(&mut connection, &meeting_id).await.map_err(|e| e.to_string())?;
    Ok(event.map(|event| event.attendees).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(title: &str, attendees: &[&str]) -> Event {
        Event { title: title.into(), attendees: attendees.iter().map(|name| name.to_string()).collect() }
    }

    async fn database() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for id in ["a", "b"] {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, 'Meeting 01_01_27', '', '')").bind(id).execute(&pool).await.unwrap();
        }
        pool
    }

    async fn known(pool: &SqlitePool, id: &str) -> Option<Event> {
        read(&mut *pool.acquire().await.unwrap(), id).await.unwrap()
    }

    #[tokio::test]
    async fn an_event_names_the_meeting_until_somebody_renames_it() {
        let pool = database().await;
        assert!(!names_the_meeting(&pool, "a").await);
        keep(&pool, "a", &event(" Weekly sync ", &["Anna", "Boris"])).await.unwrap();
        assert_eq!(known(&pool, "a").await, Some(event("Weekly sync", &["Anna", "Boris"])));
        assert!(names_the_meeting(&pool, "a").await);
        sqlx::query("UPDATE meetings SET title = 'Budget' WHERE id = 'a'").execute(&pool).await.unwrap();
        assert!(!names_the_meeting(&pool, "a").await);

        // Without a title the meeting keeps its own
        keep(&pool, "b", &event("", &["Anna"])).await.unwrap();
        let title: String = sqlx::query_scalar("SELECT title FROM meetings WHERE id = 'b'").fetch_one(&pool).await.unwrap();
        assert_eq!((title.as_str(), names_the_meeting(&pool, "b").await), ("Meeting 01_01_27", false));
        sqlx::query("DELETE FROM meetings").execute(&pool).await.unwrap();
        assert_eq!(known(&pool, "a").await, None);
    }

    #[tokio::test]
    async fn the_people_of_both_parts_are_put_together() {
        let pool = database().await;
        let join_now = || async { join(&mut *pool.acquire().await.unwrap(), "a", "b").await.unwrap() };
        join_now().await;
        assert_eq!(known(&pool, "a").await, None);
        keep(&pool, "b", &event("Second", &["Boris"])).await.unwrap();
        join_now().await;
        assert_eq!(known(&pool, "a").await, Some(event("Second", &["Boris"])));
        keep(&pool, "b", &event("Third", &["Anna", "Boris"])).await.unwrap();
        join_now().await;
        assert_eq!((known(&pool, "a").await, known(&pool, "b").await), (Some(event("Second", &["Boris", "Anna"])), None));
        let all = all_attendees(&mut *pool.acquire().await.unwrap()).await.unwrap();
        assert_eq!(all, HashMap::from([("a".to_string(), vec!["Boris".to_string(), "Anna".to_string()])]));
    }

    #[tokio::test]
    async fn the_summary_model_gets_the_names_after_the_context() {
        let pool = database().await;
        assert_eq!(add_to_context(&pool, "a", "A sales call".into()).await, "A sales call");
        keep(&pool, "a", &event("x", &["Anna", "Boris"])).await.unwrap();
        let context = add_to_context(&pool, "a", "A sales call".into()).await;
        assert!(context.starts_with("A sales call\n\nPeople who were invited") && context.ends_with("\n\nAnna, Boris"));
        assert!(add_to_context(&pool, "a", String::new()).await.starts_with("People who"));
    }
}
