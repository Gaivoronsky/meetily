//! Commands for the tasks of all meetings. Errors are for the user.

use super::{changed, find, Settings};
use crate::database::repositories::task::{text_of, Change, State as TaskState, Task, TasksRepository, Whose};
use crate::people::explain;
use crate::state::AppState;
use crate::voices::data_dir;
use chrono::NaiveDate;
use serde::Serialize;
use sqlx::SqlitePool;
use tauri::ipc::{InvokeBody, Request};
use tauri::{command, AppHandle, Runtime, State};

const NOT_LOADED: &str = "The tasks could not be loaded.";
pub(super) const NOT_CHANGED: &str = "The task could not be changed.";
pub(super) const GONE: &str = "This task is not there any more.";

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchState {
    Never,
    Running,
    Done,
    Failed,
}

/// Whether somebody has looked for tasks in a meeting
#[derive(Debug, PartialEq, Serialize)]
pub struct TaskSearch {
    state: SearchState,
    error: Option<String>,
    /// Of the last one that has ended
    ended_at: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct MeetingTasks {
    tasks: Vec<Task>,
    search: TaskSearch,
}

#[command]
pub async fn get_tasks(state: State<'_, AppState>) -> Result<Vec<Task>, String> {
    let failed = |e| explain(e, NOT_LOADED);
    TasksRepository::all(&mut *state.db_manager.pool().acquire().await.map_err(failed)?).await.map_err(failed)
}

#[command]
pub async fn get_meeting_tasks(state: State<'_, AppState>, meeting_id: String) -> Result<MeetingTasks, String> {
    // Before the tasks: if it ends meanwhile, the event comes after them, and the page reads again
    let is_running = find::is_running(&meeting_id);
    of_meeting(state.db_manager.pool(), &meeting_id, is_running).await.map_err(|e| explain(e, NOT_LOADED))
}

async fn of_meeting(pool: &SqlitePool, meeting_id: &str, is_running: bool) -> Result<MeetingTasks, sqlx::Error> {
    let mut connection = pool.acquire().await?;
    let tasks = TasksRepository::of_meeting(&mut connection, meeting_id).await?;
    let (ended_at, error) = TasksRepository::last_search(&mut connection, meeting_id).await?.unzip();
    let error = error.flatten().filter(|_| !is_running);
    let state = match (&ended_at, &error) {
        _ if is_running => SearchState::Running,
        (None, _) => SearchState::Never,
        (Some(_), None) => SearchState::Done,
        (Some(_), Some(_)) => SearchState::Failed,
    };
    Ok(MeetingTasks { tasks, search: TaskSearch { state, error, ended_at } })
}

/// Nobody if there is no `owner`
#[command]
pub async fn add_task<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    text: String,
    meeting_id: Option<String>,
    owner: Option<Whose>,
    due_on: Option<NaiveDate>,
) -> Result<Task, String> {
    let text = text_of(&text)?;
    let task = TasksRepository::add(state.db_manager.pool(), &text, meeting_id.as_deref(), owner.as_ref(), due_on).await;
    let task = task.map_err(|e| explain(e, "The task could not be added."))?;
    changed(&app, meeting_id.as_deref());
    Ok(task)
}

/// Gets the whole request: as an argument a field with null would be the same as one that is missing.
#[command]
pub async fn change_task<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, request: Request<'_>) -> Result<Task, String> {
    let change = match request.body() {
        InvokeBody::Json(fields) => change_in(fields)?,
        InvokeBody::Raw(_) => return Err(NOT_CHANGED.to_string()),
    };
    told(&app, TasksRepository::change(state.db_manager.pool(), &change).await)
}

fn change_in(fields: &serde_json::Value) -> Result<Change, String> {
    let mut change: Change = serde_json::from_value(fields.clone()).map_err(|e| {
        // Without the values, which can be private
        log::error!("The change of a task cannot be read: {:?}", e.classify());
        NOT_CHANGED.to_string()
    })?;
    change.text = change.text.map(|text| text_of(&text)).transpose()?;
    Ok(change)
}

#[command]
pub async fn set_task_state<R: Runtime>(app: AppHandle<R>, app_state: State<'_, AppState>, id: String, state: TaskState) -> Result<Task, String> {
    told(&app, TasksRepository::set_state(app_state.db_manager.pool(), &id, state).await)
}

/// After a change of one task. The pages read it again.
pub(super) fn told<R: Runtime>(app: &AppHandle<R>, task: Result<Option<Task>, sqlx::Error>) -> Result<Task, String> {
    let task = task.map_err(|e| explain(e, NOT_CHANGED))?.ok_or(GONE)?;
    changed(app, task.meeting.as_ref().map(|meeting| meeting.id.as_str()));
    Ok(task)
}

#[command]
pub async fn get_task_settings<R: Runtime>(app: AppHandle<R>) -> Result<Settings, String> {
    Settings::load(&data_dir(&app)?).map_err(|e| failed(e, "The settings for tasks could not be read."))
}

#[command]
pub async fn set_task_settings<R: Runtime>(app: AppHandle<R>, settings: Settings) -> Result<(), String> {
    settings.save(&data_dir(&app)?).map_err(|e| failed(e, "The settings for tasks could not be saved."))?;
    if !settings.finds_tasks {
        find::stop_all().iter().for_each(|meeting_id| changed(&app, Some(meeting_id)));
    }
    Ok(())
}

fn failed(error: anyhow::Error, text: &str) -> String {
    log::error!("{} {:#}", text, error);
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::task::made_up::{database, put_task};
    use serde_json::json;

    #[test]
    fn what_is_missing_does_not_change_and_null_does() {
        let change = |fields| change_in(&fields).unwrap();
        let none = Change { id: "a".into(), ..Default::default() };
        assert_eq!(change(json!({ "id": "a" })), none);
        assert_eq!(change(json!({ "id": "a", "text": " Call \n Anna " })), Change { text: Some("Call Anna".into()), ..none.clone() });
        assert_eq!(change(json!({ "id": "a", "owner": null, "forWhom": null, "dueOn": null })), Change { owner: Some(None), for_whom: Some(None), due_on: Some(None), ..none.clone() });
        let given = json!({ "id": "a", "owner": { "kind": "user" }, "forWhom": { "kind": "person", "id": "anna" }, "dueOn": "2027-01-08" });
        let expected = Change { owner: Some(Some(Whose::User)), for_whom: Some(Some(Whose::Person { id: "anna".into() })), due_on: Some(NaiveDate::from_ymd_opt(2027, 1, 8)), ..none };
        assert_eq!(change(given), expected);
    }

    #[test]
    fn the_user_reads_why_a_task_cannot_be_changed() {
        let error = |fields| change_in(&fields).unwrap_err();
        assert_eq!(error(json!({ "id": "a", "text": " \n" })), "Type what has to be done.");
        assert_eq!(error(json!({ "id": "a", "text": "a".repeat(501) })), "This is too long for a task: it can have 500 characters.");
        assert_eq!(error(json!({ "id": "a", "dueOn": "tomorrow" })), NOT_CHANGED);
    }

    #[tokio::test]
    async fn a_meeting_tells_whether_somebody_has_looked_for_its_tasks() {
        let pool = database().await;
        put_task(&pool, "a", "m", "spk_0").await;
        let search = |is_running| {
            let pool = pool.clone();
            async move { of_meeting(&pool, "m", is_running).await.unwrap() }
        };
        let now = search(false).await;
        assert_eq!((now.tasks.len(), now.search), (1, TaskSearch { state: SearchState::Never, error: None, ended_at: None }));
        assert_eq!(search(true).await.search.state, SearchState::Running);

        TasksRepository::search_ended(&mut *pool.acquire().await.unwrap(), "m", Some("There is no model.")).await.unwrap();
        let failed = search(false).await.search;
        assert_eq!((failed.state, failed.error.as_deref(), failed.ended_at.is_some()), (SearchState::Failed, Some("There is no model."), true));
        // The error is about the one before
        assert_eq!(search(true).await.search, TaskSearch { state: SearchState::Running, error: None, ended_at: failed.ended_at });

        TasksRepository::search_ended(&mut *pool.acquire().await.unwrap(), "m", None).await.unwrap();
        let done = search(false).await.search;
        assert_eq!((done.state, done.error), (SearchState::Done, None));
    }

    /// What lib/tasks.ts sends gets to the database, and the pages hear of it. Without a window: the app is made up.
    #[test]
    fn the_page_changes_a_task() {
        use crate::database::manager::DatabaseManager;
        use std::sync::{Arc, Mutex};
        use tauri::{ipc::CallbackFn, test, webview::InvokeRequest, Listener};
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.sqlite");
        let db_manager = tauri::async_runtime::block_on(DatabaseManager::new(file.to_str().unwrap(), "")).unwrap();
        let app = test::mock_builder()
            .invoke_handler(tauri::generate_handler![get_tasks, get_meeting_tasks, add_task, change_task, set_task_state])
            .manage(AppState { db_manager })
            .build(test::mock_context(test::noop_assets()))
            .unwrap();
        let page = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let hears = heard.clone();
        app.listen("tasks-changed", move |event| hears.lock().unwrap().push(event.payload().to_string()));
        let invoke = |cmd: &str, body: serde_json::Value| {
            let (callback, error, url) = (CallbackFn(0), CallbackFn(1), "tauri://localhost".parse().unwrap());
            let request = InvokeRequest { cmd: cmd.into(), callback, error, url, body: body.into(), headers: Default::default(), invoke_key: test::INVOKE_KEY.into() };
            test::get_ipc_response(&page, request).map(|answer| answer.deserialize::<serde_json::Value>().unwrap())
        };

        let task = invoke("add_task", json!({ "text": " Call Anna", "meetingId": null, "owner": { "kind": "user" }, "dueOn": "2027-01-08" })).unwrap();
        let id = &task["id"];
        assert_eq!((&task["text"], &task["owner"]["name"], &task["due_on"]), (&json!("Call Anna"), &json!("You"), &json!("2027-01-08")));
        let changed = invoke("change_task", json!({ "id": id, "text": "Call Boris" })).unwrap();
        assert_eq!((&changed["text"], &changed["owner"], &changed["due_on"]), (&json!("Call Boris"), &task["owner"], &task["due_on"]));
        let changed = invoke("change_task", json!({ "id": id, "owner": null, "forWhom": { "kind": "name", "name": "Boris" }, "dueOn": null })).unwrap();
        assert_eq!((&changed["text"], &changed["owner"], &changed["for_whom"]["name"], &changed["due_on"]), (&json!("Call Boris"), &json!(null), &json!("Boris"), &json!(null)));
        assert_eq!(invoke("set_task_state", json!({ "id": id, "state": "done" })).unwrap()["state"], "done");
        assert_eq!(invoke("get_tasks", json!({})).unwrap().as_array().unwrap().len(), 1);
        assert_eq!(*heard.lock().unwrap(), [r#"{"meeting_id":null}"#; 4]);

        assert_eq!(invoke("change_task", json!({ "id": "gone", "text": "Call" })).unwrap_err(), GONE);
        assert_eq!(invoke("add_task", json!({ "text": "", "meetingId": null, "owner": null, "dueOn": null })).unwrap_err(), "Type what has to be done.");
        assert_eq!(invoke("get_meeting_tasks", json!({ "meetingId": "gone" })).unwrap()["search"]["state"], "never");
        assert_eq!(heard.lock().unwrap().len(), 4);
    }

    /// As the types in lib/tasks.ts
    #[tokio::test]
    async fn the_page_gets_the_names_that_it_knows() {
        let pool = database().await;
        put_task(&pool, "a", "m", "spk_0").await;
        let json = serde_json::to_value(of_meeting(&pool, "m", false).await.unwrap()).unwrap();
        let started = json["tasks"][0]["meeting"]["started"].clone();
        let created = json["tasks"][0]["created_at"].clone();
        let expected = json!({
            "tasks": [{
                "id": "a", "text": "Task a", "owner": { "name": "Speaker 1", "is_user": false, "person_id": null }, "for_whom": null,
                "due_on": null, "due_words": null, "state": "open", "done_at": null, "created_at": created, "is_in_reminders": false,
                "meeting": { "id": "m", "title": "About m", "started": started }, "said_at": null, "line_id": null, "quote": null,
            }],
            "search": { "state": "never", "error": null, "ended_at": null },
        });
        assert_eq!(json, expected);
        assert!(started.as_str().unwrap().starts_with("2026-12-20T"), "{started}");
    }
}
