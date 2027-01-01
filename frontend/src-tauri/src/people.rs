//! Commands for the people of all meetings. The database has a new name at once, the files in the folders of the recordings
//! get it in the background.

use crate::claude::search::Query;
use crate::database::repositories::person::{is_person, PeopleRepository, Person, PersonMeeting};
use crate::diarization::commands::update_transcripts_json;
use crate::state::AppState;
use crate::tasks;
use crate::voices;
use sqlx::SqlitePool;
use std::path::Path;
use tauri::{command, AppHandle, Runtime, State};
use tokio::task::JoinHandle;

#[command]
pub async fn get_people(state: State<'_, AppState>) -> Result<Vec<Person>, String> {
    list(state.db_manager.pool()).await
}

/// What this person said. A query without a word finds everything.
#[command]
pub async fn get_person_meetings(state: State<'_, AppState>, id: String, query: String) -> Result<Vec<PersonMeeting>, String> {
    PeopleRepository::meetings(state.db_manager.pool(), &id, &Query::new(&query))
        .await
        .map_err(|e| explain(e, "The meetings of this person could not be loaded."))
}

#[command]
pub async fn rename_person<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, id: String, name: String) -> Result<Vec<Person>, String> {
    let (people, _) = rename(state.db_manager.pool(), &id, &name).await?;
    tasks::changed(&app, None);
    Ok(people)
}

/// Both are `into_id` from now on.
#[command]
pub async fn merge_people<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, from_id: String, into_id: String) -> Result<Vec<Person>, String> {
    let (pool, data_dir) = (state.db_manager.pool(), voices::data_dir(&app)?);
    let (people, _) = voices::watched(&app, pool, merge(pool, &data_dir, &from_id, &into_id)).await?;
    tasks::changed(&app, None);
    Ok(people)
}

#[command]
pub async fn delete_person<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, id: String) -> Result<Vec<Person>, String> {
    let (pool, data_dir) = (state.db_manager.pool(), voices::data_dir(&app)?);
    let people = voices::watched(&app, pool, delete(pool, &data_dir, &id)).await?;
    tasks::changed(&app, None);
    Ok(people)
}

async fn list(pool: &SqlitePool) -> Result<Vec<Person>, String> {
    PeopleRepository::list(pool).await.map_err(|e| explain(e, "The people could not be loaded."))
}

/// The people, and the task that writes the files
async fn rename(pool: &SqlitePool, id: &str, name: &str) -> Result<(Vec<Person>, JoinHandle<()>), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a name.".to_string());
    }
    if !is_person(name) {
        return Err(format!("\"{name}\" cannot be the name of a person. Tandem uses it for speakers without a name."));
    }
    let meetings = PeopleRepository::rename(pool, id, name).await.map_err(|e| explain(e, "The person could not be renamed."))?;
    let files = tokio::spawn(update_files(pool.clone(), meetings));
    Ok((list(pool).await?, files))
}

/// The people, and the task that writes the files
async fn merge(pool: &SqlitePool, data_dir: &Path, from: &str, into: &str) -> Result<(Vec<Person>, JoinHandle<()>), String> {
    let (meetings, gone) = PeopleRepository::merge(pool, from, into).await.map_err(|e| explain(e, "The two people could not be put together."))?;
    voices::erased(pool, data_dir, gone).await;
    let files = tokio::spawn(update_files(pool.clone(), meetings));
    Ok((list(pool).await?, files))
}

async fn delete(pool: &SqlitePool, data_dir: &Path, id: &str) -> Result<Vec<Person>, String> {
    let gone = PeopleRepository::delete(pool, id).await.map_err(|e| explain(e, "The person could not be deleted."))?;
    voices::erased(pool, data_dir, gone).await;
    list(pool).await
}

/// For the user. The log gets the rest.
pub(crate) fn explain(error: sqlx::Error, text: &str) -> String {
    if matches!(error, sqlx::Error::RowNotFound) {
        return "This person is not in the catalogue any more.".to_string();
    }
    log::error!("{} {}", text, error);
    text.to_string()
}

/// One after the other, because a person can be in hundreds of meetings
async fn update_files(pool: SqlitePool, meetings: Vec<String>) {
    for meeting in meetings {
        if let Err(e) = update_transcripts_json(&pool, &meeting).await {
            log::warn!("transcripts.json of a meeting still has an old name: {}", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::voice::made_up;
    use crate::voices::files;

    /// Each meeting has one line, of the person with this ID
    async fn database(people: &[(&str, &str)], meetings: &[(&str, &Path, &str)]) -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for (id, name) in people {
            sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES (?, ?, '', '')").bind(id).bind(name).execute(&pool).await.unwrap();
        }
        for (id, folder, person) in meetings {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES (?, 'Test', ?, ?, ?)")
                .bind(id).bind(chrono::Utc::now()).bind(chrono::Utc::now()).bind(folder.to_str()).execute(&pool).await.unwrap();
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, duration, speaker) VALUES (?1, ?1, 'Hello', '', 1, 'spk_0')").bind(id).execute(&pool).await.unwrap();
            sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id) SELECT ?, 'spk_0', name, id FROM people WHERE id = ?").bind(id).bind(person).execute(&pool).await.unwrap();
        }
        pool
    }

    /// Who says the line in the folder of a meeting
    fn speaker_in(folder: &Path) -> String {
        let text: serde_json::Value = serde_json::from_slice(&std::fs::read(folder.join("transcripts.json")).unwrap()).unwrap();
        text["segments"][0]["speaker"].as_str().unwrap().to_string()
    }

    fn names(people: &[Person]) -> Vec<&str> {
        people.iter().map(|person| person.name.as_str()).collect()
    }

    #[tokio::test]
    async fn the_files_get_the_new_name() {
        let place = tempfile::tempdir().unwrap();
        let [damaged, gone, there] = ["damaged", "gone", "there"].map(|name| place.path().join(name));
        // No file can take this name there
        std::fs::create_dir_all(damaged.join("transcripts.json")).unwrap();
        std::fs::create_dir(&there).unwrap();
        // The meetings are done in this order, so what does not work stops nothing
        let pool = database(&[("p", "Ana")], &[("a", &damaged, "p"), ("b", &gone, "p"), ("c", &there, "p")]).await;
        let (people, files) = rename(&pool, "p", " Anna ").await.unwrap();
        assert_eq!(names(&people), ["Anna"]);
        files.await.unwrap();
        assert_eq!(speaker_in(&there), "Anna");
        assert!(!gone.exists());
    }

    #[tokio::test]
    async fn the_files_get_the_name_of_whom_both_are_now() {
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let pool = database(&[("p", "Anna"), ("q", "Boris")], &[("a", first.path(), "p"), ("b", second.path(), "q")]).await;
        let (people, files) = merge(&pool, Path::new(""), "q", "p").await.unwrap();
        assert_eq!(names(&people), ["Anna"]);
        files.await.unwrap();
        assert_eq!(speaker_in(second.path()), "Anna");
        // Nothing has changed there
        assert!(!first.path().join("transcripts.json").exists());
    }

    #[tokio::test]
    async fn the_clips_go_with_their_samples() {
        let dir = tempfile::tempdir().unwrap();
        let pool = database(&[("p", "Anna"), ("q", "Boris")], &[]).await;
        let mut clips = Vec::new();
        for day in 1..=12 {
            let id = files::new_id();
            files::save(dir.path(), &id, &[0.1; 160]).unwrap();
            let meeting = format!("m{day}");
            made_up::add_meeting(&pool, &meeting).await;
            made_up::add_sample(&pool, &id, if day % 2 == 0 { "p" } else { "q" }, &meeting, day).await;
            clips.push(files::path(dir.path(), &id).unwrap());
        }
        let there = || clips.iter().map(|clip| clip.is_file()).collect::<Vec<_>>();
        merge(&pool, dir.path(), "q", "p").await.unwrap();
        // Ten are enough for one person
        assert_eq!(there(), [&[false; 2][..], &[true; 10]].concat());
        assert!(delete(&pool, dir.path(), "p").await.unwrap().is_empty());
        assert_eq!(there(), [false; 12]);
    }

    #[tokio::test]
    async fn the_user_reads_why_nothing_has_changed() {
        let pool = database(&[("p", "Anna")], &[]).await;
        let gone = "This person is not in the catalogue any more.";
        assert_eq!(rename(&pool, "gone", "Maria").await.unwrap_err(), gone);
        assert_eq!(merge(&pool, Path::new(""), "gone", "p").await.unwrap_err(), gone);
        assert_eq!(merge(&pool, Path::new(""), "p", "gone").await.unwrap_err(), gone);
        assert_eq!(rename(&pool, "p", " ").await.unwrap_err(), "Type a name.");
        assert_eq!(rename(&pool, "p", " You ").await.unwrap_err(), "\"You\" cannot be the name of a person. Tandem uses it for speakers without a name.");
        assert_eq!(names(&list(&pool).await.unwrap()), ["Anna"]);
        // Nothing about the database
        sqlx::query("DROP TABLE people").execute(&pool).await.unwrap();
        assert_eq!(rename(&pool, "p", "Maria").await.unwrap_err(), "The person could not be renamed.");
    }
}
