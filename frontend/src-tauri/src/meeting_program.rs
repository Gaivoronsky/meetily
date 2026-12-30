//! The program in which the call of a meeting was held, for example Zoom or a browser. `call_detection` finds it during the
//! recording, the folder of the recording keeps it, and the database gets it from there with the meeting.
//! Only the bundle identifier and the name, never a window or an address. Claude and shared files do not get it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqliteConnection;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    /// Bundle identifier
    pub id: String,
    pub name: String,
}

/// What the recorder has written into the folder, also if the app has crashed after that. Nothing for a file without it.
pub fn of_recording(folder: &Path) -> Option<Program> {
    let about: Value = serde_json::from_slice(&std::fs::read(folder.join("metadata.json")).ok()?).ok()?;
    serde_json::from_value(about.get("program")?.clone()).ok()
}

pub async fn of_meeting(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Option<Program>, sqlx::Error> {
    let row: Option<(String, String)> = sqlx::query_as("SELECT app_id, app_name FROM meetings WHERE id = ? AND app_id IS NOT NULL AND app_name IS NOT NULL")
        .bind(meeting_id).fetch_optional(connection).await?;
    Ok(row.map(|(id, name)| Program { id, name }))
}

/// By meeting, for the lists
pub async fn all(connection: &mut SqliteConnection) -> Result<HashMap<String, Program>, sqlx::Error> {
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT id, app_id, app_name FROM meetings WHERE app_id IS NOT NULL AND app_name IS NOT NULL").fetch_all(connection).await?;
    Ok(rows.into_iter().map(|(meeting_id, id, name)| (meeting_id, Program { id, name })).collect())
}

/// A meeting that was continued keeps its program. If it had none, it gets that of `added`.
pub async fn join(connection: &mut SqliteConnection, meeting_id: &str, added: &str) -> Result<(), sqlx::Error> {
    let Some(new) = of_meeting(connection, added).await? else { return Ok(()) };
    sqlx::query("UPDATE meetings SET app_id = ?, app_name = ? WHERE id = ? AND app_name IS NULL").bind(new.id).bind(new.name).bind(meeting_id).execute(connection).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::manager::MIGRATIONS;
    use crate::database::repositories::{meeting::MeetingsRepository, transcript::TranscriptsRepository};
    use serde_json::json;
    use sqlx::SqlitePool;

    fn program(id: &str, name: &str) -> Program {
        Program { id: id.into(), name: name.into() }
    }

    async fn empty() -> SqlitePool {
        sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap()
    }

    async fn known(pool: &SqlitePool, id: &str) -> Option<Program> {
        of_meeting(&mut *pool.acquire().await.unwrap(), id).await.unwrap()
    }

    /// As the interface saves a recording, or one that is recovered after a crash
    async fn save(pool: &SqlitePool, about: Option<&str>) -> String {
        let folder = tempfile::tempdir().unwrap();
        if let Some(about) = about {
            std::fs::write(folder.path().join("metadata.json"), about).unwrap();
        }
        TranscriptsRepository::save_transcript(pool, "Weekly", &[], Some(folder.path().to_string_lossy().into_owned())).await.unwrap()
    }

    #[tokio::test]
    async fn a_saved_meeting_gets_the_program_of_its_folder() {
        let pool = empty().await;
        MIGRATIONS.run(&pool).await.unwrap();
        let zoom = json!({"status": "recording", "program": {"id": "us.zoom.xos", "name": "Zoom"}}).to_string();
        let id = save(&pool, Some(&zoom)).await;
        assert_eq!(known(&pool, &id).await, Some(program("us.zoom.xos", "Zoom")));
        assert_eq!(all(&mut *pool.acquire().await.unwrap()).await.unwrap(), HashMap::from([(id.clone(), program("us.zoom.xos", "Zoom"))]));
        MeetingsRepository::update_meeting_name(&pool, &id, "Budget").await.unwrap();
        assert!(known(&pool, &id).await.is_some());
        // Without a call, of an older version, damaged, or without a folder
        for about in [Some(r#"{"status": "completed"}"#), Some(r#"{"program": {"id": "us.zoom.xos"}}"#), Some(r#"{"program": {"id""#), None] {
            let id = save(&pool, about).await;
            assert_eq!(known(&pool, &id).await, None, "{about:?}");
        }
        let id = TranscriptsRepository::save_transcript(&pool, "Weekly", &[], None).await.unwrap();
        assert_eq!(known(&pool, &id).await, None);
    }

    #[tokio::test]
    async fn a_continued_meeting_keeps_its_program_or_gets_one() {
        let (zoom, teams) = (program("us.zoom.xos", "Zoom"), program("com.microsoft.teams2", "Microsoft Teams"));
        for (first, second, whole) in [(Some(&zoom), Some(&teams), Some(&zoom)), (None, Some(&teams), Some(&teams)), (Some(&zoom), None, Some(&zoom)), (None, None, None)] {
            let pool = empty().await;
            MIGRATIONS.run(&pool).await.unwrap();
            let about = |program: Option<&Program>| json!({ "program": program }).to_string();
            let (old, new) = (save(&pool, Some(&about(first))).await, save(&pool, Some(&about(second))).await);
            join(&mut *pool.acquire().await.unwrap(), &old, &new).await.unwrap();
            assert_eq!(known(&pool, &old).await.as_ref(), whole, "{first:?} {second:?}");
        }
    }

    #[tokio::test]
    async fn the_meetings_of_an_older_database_stay_and_have_none() {
        const ADDED: &str = "20270418090000";
        let before = tempfile::tempdir().unwrap();
        for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/migrations")).unwrap().flatten() {
            if file.file_name().to_str().is_some_and(|name| name < ADDED) {
                std::fs::copy(file.path(), before.path().join(file.file_name())).unwrap();
            }
        }
        let pool = empty().await;
        sqlx::migrate::Migrator::new(before.path()).await.unwrap().run(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES ('old', 'Planning', '2026-11-02T09:00:00Z', '2026-11-02T09:00:00Z', '/x')").execute(&pool).await.unwrap();
        assert!(sqlx::query("SELECT app_id FROM meetings").execute(&pool).await.is_err());
        MIGRATIONS.run(&pool).await.unwrap();
        assert_eq!(known(&pool, "old").await, None);
        let meetings = MeetingsRepository::get_meetings(&pool).await.unwrap();
        assert_eq!((meetings.len(), meetings[0].title.as_str(), meetings[0].folder_path.as_deref()), (1, "Planning", Some("/x")));
    }
}
