//! Puts a task into Reminders. macOS only. Swift part: recording-window/Reminders.swift

use super::commands::{told, GONE, NOT_CHANGED};
use crate::database::repositories::task::{Task, TasksRepository};
use crate::people::explain;
use crate::state::AppState;
use sqlx::SqlitePool;
use std::future::Future;
use tauri::{command, AppHandle, Runtime, State};
use tokio::sync::Mutex;

/// What Reminders gets of a task
#[derive(Debug, Clone, PartialEq)]
struct Reminder {
    title: String,
    /// "2027-01-08", or empty
    day: String,
    /// Who does it, if that is not the user, and the meeting: "Anna · Weekly"
    notes: String,
}

impl Reminder {
    fn of(task: &Task) -> Self {
        let owner = task.owner.as_ref().filter(|owner| !owner.is_user).map(|owner| owner.name.as_str());
        let meeting = task.meeting.as_ref().map(|meeting| meeting.title.as_str());
        Self {
            title: task.text.clone(),
            day: task.due_on.clone().unwrap_or_default(),
            notes: [owner, meeting].into_iter().flatten().collect::<Vec<_>>().join(" · "),
        }
    }
}

/// While macOS asks the user, they can click again. That must not make a second reminder.
static ONE: Mutex<()> = Mutex::const_new(());

#[command]
pub async fn add_task_to_reminders<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, id: String) -> Result<Task, String> {
    put(&app, state.db_manager.pool(), &id, add).await
}

/// `add` gives the identifier of the new reminder, or why there is none.
async fn put<R: Runtime, F: Future<Output = Result<String, String>>>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    id: &str,
    add: impl FnOnce(Reminder) -> F,
) -> Result<Task, String> {
    let _one = ONE.lock().await;
    let failed = |e| explain(e, NOT_CHANGED);
    let task = TasksRepository::one(&mut *pool.acquire().await.map_err(failed)?, id).await.map_err(failed)?.ok_or(GONE)?;
    if task.is_in_reminders {
        return Ok(task);
    }
    let reminder_id = add(Reminder::of(&task)).await?;
    told(app, TasksRepository::set_reminder(pool, id, &reminder_id).await)
}

#[cfg(target_os = "macos")]
async fn add(reminder: Reminder) -> Result<String, String> {
    use crate::dictation::macos::{c_text, take};
    use std::ffi::c_char;

    extern "C" {
        fn reminder_add(title: *const c_char, day: *const c_char, notes: *const c_char) -> *mut c_char;
    }

    let [title, day, notes] = [reminder.title, reminder.day, reminder.notes].map(|text| c_text(&text));
    let id = tokio::task::spawn_blocking(move || take(unsafe { reminder_add(title.as_ptr(), day.as_ptr(), notes.as_ptr()) })).await;
    match id.ok().flatten() {
        Some(id) if id.is_empty() => Err("Allow Tandem in System Settings, Privacy & Security, Reminders.".to_string()),
        Some(id) => Ok(id),
        None => Err("Reminders did not take the task. Open Reminders, see whether it has a list, and try again.".to_string()),
    }
}

#[cfg(not(target_os = "macos"))]
async fn add(_reminder: Reminder) -> Result<String, String> {
    Err("This works only on macOS.".to_string())
}

/// With made-up Reminders: nothing here may get into those of the user.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::task::made_up::{database, put_task};
    use crate::database::repositories::task::{State as TaskState, Whose};
    use std::sync::{Arc, Mutex as Shared};
    use tauri::Listener;

    #[tokio::test]
    async fn a_task_comes_into_reminders_once() {
        let pool = database().await;
        let app = tauri::test::mock_app();
        let heard = Arc::new(Shared::new(Vec::new()));
        let hears = heard.clone();
        app.listen("tasks-changed", move |event| hears.lock().unwrap().push(event.payload().to_string()));
        put_task(&pool, "a", "m", "spk_0").await;
        sqlx::query("UPDATE tasks SET due_on = '2027-01-08'").execute(&pool).await.unwrap();

        let given = Shared::new(Vec::new());
        // macOS asks the user, and they click again meanwhile
        let click = || {
            put(app.handle(), &pool, "a", |reminder| async {
                tokio::task::yield_now().await;
                given.lock().unwrap().push(reminder);
                Ok("x-1".to_string())
            })
        };
        let (first, second) = tokio::join!(click(), click());
        assert!(first.unwrap().is_in_reminders && second.unwrap().is_in_reminders);
        let expected = Reminder { title: "Task a".into(), day: "2027-01-08".into(), notes: "Speaker 1 · About m".into() };
        assert_eq!(*given.lock().unwrap(), [expected]);
        assert_eq!(sqlx::query_scalar::<_, String>("SELECT reminder_id FROM tasks").fetch_one(&pool).await.unwrap(), "x-1");
        assert_eq!(*heard.lock().unwrap(), [r#"{"meeting_id":"m"}"#]);
    }

    #[tokio::test]
    async fn a_reminder_says_who_does_it_and_where_that_was_agreed() {
        let pool = database().await;
        let anna = Whose::Person { id: "anna".into() };
        for (meeting, owner, notes) in [
            (None, Some(&Whose::User), ""), (None, None, ""), (None, Some(&anna), "Anna"),
            (Some("m"), Some(&Whose::User), "About m"), (Some("m"), None, "About m"), (Some("m"), Some(&anna), "Anna · About m"),
        ] {
            let task = TasksRepository::add(&pool, "Buy a cake", meeting, owner, None).await.unwrap();
            assert_eq!(Reminder::of(&task), Reminder { title: "Buy a cake".into(), day: String::new(), notes: notes.into() });
        }
    }

    #[tokio::test]
    async fn the_user_reads_why_a_task_is_not_in_reminders() {
        let pool = database().await;
        let app = tauri::test::mock_app();
        put_task(&pool, "a", "m", "spk_0").await;
        let refused = put(app.handle(), &pool, "a", |_| async { Err("Allow it.".to_string()) }).await;
        assert_eq!(refused.unwrap_err(), "Allow it.");
        let task = TasksRepository::one(&mut *pool.acquire().await.unwrap(), "a").await.unwrap().unwrap();
        assert!(!task.is_in_reminders && task.state == TaskState::Open);
        // Nothing is asked for a task that is gone
        let gone = put(app.handle(), &pool, "gone", |_| async { unreachable!() }).await;
        assert_eq!(gone.unwrap_err(), GONE);
    }
}
