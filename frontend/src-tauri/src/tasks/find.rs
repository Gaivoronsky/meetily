//! Looks for the tasks of a meeting, with a model of the summary settings: after each summary, and when the user asks for it.
//! `request` is what the model is told, and `answer` reads what it writes.

use super::request::{Request, INSTRUCTIONS};
use super::same::{likeness, Compared, Likeness};
use super::{answer, changed, Settings};
use crate::audio::awake::Awake;
use crate::audio::retranscription::is_imported;
use crate::claude::meetings::parse_time;
use crate::database::repositories::meeting::MeetingsRepository;
use crate::database::repositories::setting::SettingsRepository;
use crate::database::repositories::task::{Found, Material, State as TaskState, Task, TasksRepository};
use crate::meeting_notes;
use crate::people::explain;
use crate::quit;
use crate::state::AppState;
use crate::summary::llm_client::{for_user, LLMProvider};
use crate::summary::metadata::read_summary_language_from_metadata;
use crate::summary::processor::language_name_from_code;
use crate::summary::saved_model;
use crate::summary::service::{token_threshold, until_somebody_waits};
use crate::voices::data_dir;
use chrono::Local;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{command, AppHandle, Runtime, State};
use tokio_util::sync::CancellationToken;

/// As long as Claude Code and the built-in model have for a summary. Requests to others end after five minutes by themselves.
const LIMIT: Duration = Duration::from_secs(15 * 60);
/// With fewer words nobody looks who was not asked to, as with a summary, see summaryInput.ts.
const FEWEST_WORDS: usize = 25;
const MOST: usize = 50;
/// How often a search that waits for the end of a recording looks whether it has come
const LOOK: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 1000 });
/// After a recording. Whoever has stopped it to quit is gone by then, and does not wait for a model that has just begun
const REST: Duration = Duration::from_millis(if cfg!(test) { 30 } else { 3000 });
const NOT_FOUND: &str = "The tasks could not be looked for.";
const NO_TEXT: &str = "This meeting has no text in which there could be tasks.";
const NO_LIST: &str = "The language model has not answered with a list of tasks. Try it again, or with another model.";
const HAS_CHANGED: &str = "The transcript has changed meanwhile.";

/// By meeting
static SEARCHES: LazyLock<Mutex<HashMap<String, Arc<CancellationToken>>>> = LazyLock::new(Default::default);

fn searches() -> MutexGuard<'static, HashMap<String, Arc<CancellationToken>>> {
    SEARCHES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether somebody is looking for the tasks of this meeting now
pub fn is_running(meeting_id: &str) -> bool {
    searches().contains_key(meeting_id)
}

/// A search that is running, until it is dropped or stopped
struct Search {
    meeting_id: String,
    stop: Arc<CancellationToken>,
}

impl Search {
    /// Stops the one before in the same meeting.
    fn begin(meeting_id: &str) -> Self {
        let stop = Arc::new(CancellationToken::new());
        if let Some(before) = searches().insert(meeting_id.to_string(), stop.clone()) {
            before.cancel();
        }
        Self { meeting_id: meeting_id.to_string(), stop }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        let mut searches = searches();
        if searches.get(&self.meeting_id).is_some_and(|stop| Arc::ptr_eq(stop, &self.stop)) {
            searches.remove(&self.meeting_id);
        }
    }
}

/// Ends the search in this meeting, also because there is no such meeting any more. False if there is none.
pub fn stop(meeting_id: &str) -> bool {
    let search = searches().remove(meeting_id);
    search.inspect(|stop| stop.cancel()).is_some()
}

/// The user wants no search any more, also none that waits for the end of a recording. Returns the meetings.
pub fn stop_all() -> Vec<String> {
    let all = std::mem::take(&mut *searches());
    all.values().for_each(|stop| stop.cancel());
    all.into_keys().collect()
}

/// Looks with the model of the settings, also in a short meeting and during a recording. What it finds comes with
/// `tasks-changed`.
#[command]
pub async fn find_tasks<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, meeting_id: String) -> Result<(), String> {
    let pool = state.db_manager.pool().clone();
    let data_dir = data_dir(&app)?;
    run(app, pool.clone(), meeting_id.clone(), |stop| async move {
        let language = chosen_language(&pool, &meeting_id).await;
        find(&pool, data_dir, &meeting_id, None, language, &stop, || false).await
    });
    Ok(())
}

#[command]
pub async fn stop_finding_tasks<R: Runtime>(app: AppHandle<R>, meeting_id: String) -> Result<(), String> {
    if stop(&meeting_id) {
        changed(&app, Some(&meeting_id));
    }
    Ok(())
}

/// The summary is saved, and its model (the provider and the name) reads the meeting once more, if the user wants that. A model
/// on this computer does it when nothing is recorded: nobody waits for the tasks, and the recording needs the computer.
/// `language`: the code of that of the summary
pub async fn after_summary<R: Runtime>(app: &AppHandle<R>, pool: &SqlitePool, meeting_id: &str, model: (String, String), language: Option<String>) {
    let Ok(data_dir) = data_dir(app) else { return };
    if !looks_by_itself(pool, &data_dir, meeting_id).await {
        return;
    }
    let (pool, id) = (pool.clone(), meeting_id.to_string());
    run(app.clone(), pool.clone(), id.clone(), |stop| async move { find(&pool, data_dir, &id, Some(model), language, &stop, || !quit::is_free()).await });
}

/// Whether the app looks for the tasks after a summary. If not, they have to be in its text, so its model is told that.
pub async fn looks_by_itself(pool: &SqlitePool, data_dir: &Path, meeting_id: &str) -> bool {
    Settings::load(data_dir).is_ok_and(|settings| settings.finds_tasks) && is_worth_it(pool, meeting_id).await
}

/// Notes show that a meeting matters, also if little or nothing was said.
async fn is_worth_it(pool: &SqlitePool, meeting_id: &str) -> bool {
    let Ok(material) = TasksRepository::material(pool, meeting_id).await else { return false };
    let text = material.lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join(" ");
    words(&text) >= FEWEST_WORDS || meeting_notes::read(pool, meeting_id).await.is_ok_and(|notes| !notes.trim().is_empty())
}

/// About how many. Chinese, Japanese and Thai have no spaces between them.
fn words(text: &str) -> usize {
    let between = text.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty()).count();
    between.max(text.chars().filter(|letter| letter.is_alphanumeric()).count() / 5)
}

/// What the user has chosen for the summary of this meeting. Without a folder only the page knows it.
async fn chosen_language(pool: &SqlitePool, meeting_id: &str) -> Option<String> {
    let folder = MeetingsRepository::get_meeting_metadata(pool, meeting_id).await.ok()??.folder_path.filter(|folder| !folder.trim().is_empty())?;
    read_summary_language_from_metadata(Path::new(&folder)).ok()?
}

/// Does this in the background as the search of a meeting, and tells the pages. An error is for the user, and is saved.
fn run<R, F>(app: AppHandle<R>, pool: SqlitePool, meeting_id: String, work: impl FnOnce(Arc<CancellationToken>) -> F)
where
    R: Runtime,
    F: Future<Output = Result<(), String>> + Send + 'static,
{
    let search = Search::begin(&meeting_id);
    let work = work(search.stop.clone());
    changed(&app, Some(&meeting_id));
    tauri::async_runtime::spawn(async move {
        let error = work.await.err().filter(|_| !search.stop.is_cancelled());
        if let Some(error) = error {
            // Only the kind: what a company says can have a part of the text
            log::warn!("A search for tasks has failed: {}", error.split(':').next().unwrap_or_default());
            if let Err(e) = save_error(&pool, &meeting_id, &error).await {
                log::error!("The end of a search for tasks could not be saved: {}", e);
            }
        }
        // First, because the pages ask whether it is running
        drop(search);
        changed(&app, Some(&meeting_id));
    });
}

async fn save_error(pool: &SqlitePool, meeting_id: &str, error: &str) -> Result<(), sqlx::Error> {
    TasksRepository::search_ended(&mut *pool.acquire().await?, meeting_id, Some(error)).await
}

/// `model`: the provider and the name, or nothing for that of the settings. `is_recorded`: whether there is a recording for which
/// a model on this computer has to wait now
async fn find(
    pool: &SqlitePool,
    data_dir: PathBuf,
    meeting_id: &str,
    model: Option<(String, String)>,
    language: Option<String>,
    stop: &CancellationToken,
    is_recorded: fn() -> bool,
) -> Result<(), String> {
    let config = SettingsRepository::get_model_config(pool).await.map_err(|e| explain(e, NOT_FOUND))?;
    let ollama_endpoint = config.as_ref().and_then(|config| config.ollama_endpoint.clone());
    let (name, model) = model.or(config.map(|config| (config.provider, config.model))).ok_or(saved_model::NO_MODEL)?;
    let provider = LLMProvider::from_str(&name)?;
    let is_here = saved_model::is_here(pool, Some(&name)).await;
    // Also before the meeting is read: until then the user can correct it
    if is_here && stop.run_until_cancelled(until_free(is_recorded)).await.is_none() {
        return Ok(());
    }
    // Not while it waits: a recording that is paused keeps nothing awake
    let _awake = Awake::without_nap("Finding tasks");
    let tokens = token_threshold(&provider, &model, ollama_endpoint.as_deref()).await;
    let (data_dir, model) = (&data_dir, (name.as_str(), model.as_str()));
    let ask = |message: String| async move {
        let message = &message;
        let ask = |stop| async move { saved_model::ask(pool, data_dir.clone(), Some(model), INSTRUCTIONS, message, LIMIT, &stop).await };
        let answer = if is_here { when_free(stop, is_recorded, ask).await } else { ask(stop.clone()).await };
        answer.map_err(|e| for_user(&e))
    };
    search(pool, meeting_id, language.as_deref().and_then(language_name_from_code), tokens, ask).await
}

/// Until nobody waits for a model, and nothing is recorded
async fn until_free(is_recorded: fn() -> bool) {
    loop {
        until_somebody_waits(false).await;
        if !is_recorded() {
            return;
        }
        until_recorded(false, is_recorded).await;
        tokio::time::sleep(REST).await;
    }
}

/// Until there is a recording, or until there is none. It has no event.
async fn until_recorded(is_so: bool, is_recorded: fn() -> bool) {
    while is_recorded() != is_so {
        tokio::time::sleep(LOOK).await;
    }
}

/// A model on this computer does one thing after another, and nobody waits longer for a summary or a dictation because of the
/// tasks. So the request is stopped for it, and made again when the computer is free. The same for a recording.
async fn when_free<F: Future<Output = Result<String, String>>>(stop: &CancellationToken, is_recorded: fn() -> bool, ask: impl Fn(CancellationToken) -> F) -> Result<String, String> {
    loop {
        // If somebody stops it meanwhile, the next request says so at once
        stop.run_until_cancelled(until_free(is_recorded)).await;
        let request = stop.child_token();
        let answer = ask(request.clone());
        tokio::pin!(answer);
        tokio::select! {
            answer = &mut answer => return answer,
            _ = until_somebody_waits(true) => {}
            _ = until_recorded(true, is_recorded) => {}
        }
        request.cancel();
        let answer = answer.await;
        if answer.is_ok() || stop.is_cancelled() {
            return answer;
        }
    }
}

/// Puts what the model finds in this meeting into the list. `ask` sends it a message with the instructions. `tokens`: how
/// much it can read at once
async fn search<F>(pool: &SqlitePool, meeting_id: &str, language: Option<&'static str>, tokens: usize, ask: impl Fn(String) -> F) -> Result<(), String>
where
    F: Future<Output = Result<String, String>>,
{
    let failed = |e| explain(e, NOT_FOUND);
    let meeting: Option<(String, String, Option<String>)> =
        sqlx::query_as("SELECT title, created_at, folder_path FROM meetings WHERE id = ?").bind(meeting_id).fetch_optional(pool).await.map_err(failed)?;
    let Some((title, begun, folder)) = meeting else { return Ok(()) };
    let notes = meeting_notes::read(pool, meeting_id).await.map_err(failed)?;
    let mut material = TasksRepository::material(pool, meeting_id).await.map_err(failed)?;
    if notes.trim().is_empty() && material.lines.iter().all(|line| line.text.trim().is_empty()) {
        return Err(NO_TEXT.to_string());
    }
    let listed = TasksRepository::of_meeting(&mut *pool.acquire().await.map_err(failed)?, meeting_id).await.map_err(failed)?;
    let kept = std::mem::take(&mut material.kept);
    material.kept = kept.into_iter().filter(|task| !is_duplicate(task, &listed, &material)).collect();

    let day = parse_time(&begun).unwrap_or_else(Local::now).date_naive();
    let request = Request { title: &title, day, language, notes: &notes, material: &material };
    let parts = request.parts(tokens);
    let mut tasks = Vec::new();
    for part in &parts {
        let read = |answer: String| answer::read(&answer, &request.numbers(part), day);
        let found = match read(ask(request.message(part)).await?) {
            Some(found) => found,
            // A small model can do better the next time
            None => read(ask(request.message(part)).await?).ok_or(NO_LIST)?,
        };
        add(&mut tasks, found, &material);
    }
    tasks.truncate(MOST);
    if folder.is_some_and(|folder| !folder.is_empty() && is_imported(Path::new(&folder))) {
        // The day of such a meeting is that of the import. "By Friday" was another Friday
        tasks.iter_mut().for_each(|task| task.due_on = None);
    }
    log::info!("A search for tasks has found {} in {} parts", tasks.len(), parts.len());
    if !TasksRepository::put_together(pool, &material, &tasks).await.map_err(failed)? {
        return Err(HAS_CHANGED.to_string());
    }
    Ok(())
}

/// The user has removed it, and the same task is still in the list: it was there twice. The model must not hear that it is
/// no task.
fn is_duplicate(task: &Task, listed: &[Task], material: &Material) -> bool {
    fn compared<'a>(task: &'a Task, material: &Material) -> Compared<'a> {
        Compared { text: &task.text, owner: task.owner.as_ref(), line: material.number(task) }
    }
    task.state == TaskState::Removed && listed.iter().any(|other| likeness(compared(task, material), compared(other, material)).is_some())
}

/// The tasks of one more part come to those of the parts before. What is in both is there once, and where it was first.
fn add(tasks: &mut Vec<Found>, found: Vec<Found>, material: &Material) {
    let before = tasks.len();
    for new in found {
        let alike = (0..before).filter_map(|index| Some((alike(&tasks[index], &new, material)?, index)));
        match alike.max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)) {
            Some((_, index)) => {
                let task = &mut tasks[index];
                // The later one counts
                if new.due_on.is_some() || new.due_words.is_some() {
                    (task.due_on, task.due_words) = (new.due_on, new.due_words);
                }
                task.owner = task.owner.take().or(new.owner);
                task.for_whom = task.for_whom.take().or(new.for_whom);
                // The notes are in the first part, and what was said about them can be in any
                task.line = task.line.or(new.line);
            }
            // A small model can write the same again and again
            None if tasks[before..].iter().any(|task| (&task.text, &task.owner) == (&new.text, &new.owner)) => {}
            None => tasks.push(new),
        }
    }
}

fn alike(one: &Found, other: &Found, material: &Material) -> Option<Likeness> {
    let owner = |task: &Found| material.who(task.owner.as_deref()?);
    let owners = (owner(one), owner(other));
    likeness(Compared { text: &one.text, owner: owners.0.as_ref(), line: one.line }, Compared { text: &other.text, owner: owners.1.as_ref(), line: other.line })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::speaker::Who;
    use crate::database::repositories::task::made_up::{add_line, database, owners};
    use crate::database::repositories::task::Whose;
    use crate::database::repositories::voice::made_up::{add_meeting, add_names, say_who};
    use crate::summary::llm_client::tests::read_http_request;
    use crate::summary::service::Awaited;
    use crate::summary::CustomOpenAIConfig;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use tokio::io::AsyncWriteExt;

    const LARGE: usize = 100_000;

    /// A model that gives these answers, one after another, and what it was told
    struct Model {
        answers: RefCell<Vec<&'static str>>,
        told: RefCell<Vec<String>>,
    }

    impl Model {
        fn new(answers: &[&'static str]) -> Self {
            Self { answers: RefCell::new(answers.iter().rev().copied().collect()), told: RefCell::default() }
        }

        async fn looks(&self, pool: &SqlitePool) -> Result<(), String> {
            search(pool, "m", None, LARGE, async |message| self.answer(message)).await
        }

        fn answer(&self, message: String) -> Result<String, String> {
            self.told.borrow_mut().push(message);
            self.answers.borrow_mut().pop().map(str::to_string).ok_or("The language model cannot be reached.".to_string())
        }
    }

    async fn tasks(pool: &SqlitePool) -> Vec<Task> {
        TasksRepository::of_meeting(&mut *pool.acquire().await.unwrap(), "m").await.unwrap()
    }

    async fn texts(pool: &SqlitePool) -> Vec<String> {
        tasks(pool).await.into_iter().map(|task| task.text).collect()
    }

    async fn last_search(pool: &SqlitePool, meeting_id: &str) -> Option<Option<String>> {
        TasksRepository::last_search(&mut *pool.acquire().await.unwrap(), meeting_id).await.unwrap().map(|(_, error)| error)
    }

    #[tokio::test]
    async fn what_the_model_finds_is_in_the_list() {
        let pool = database().await;
        add_names(&pool, "m", &[("spk_0", "anna")]).await;
        let _ = say_who(&pool, "m", "spk_1", &Who::Name { name: "You".into() }).await.unwrap();
        let model = Model::new(&[r#"```json
            [{"task": "Send the draft", "owner": "anna", "for": "Boris", "due": "2026-12-22", "due_words": "by Tuesday", "line": 1},
             {"task": "Call the client", "owner": "You", "for": null, "due": "2026-12-19", "due_words": null, "line": "2"},
             {"task": "Order chairs", "owner": null, "line": 77}]
            ```"#]);
        model.looks(&pool).await.unwrap();

        let told = model.told.borrow();
        assert!(told.len() == 1 && told[0].contains("Title: About m\nSpeakers: Anna, You, Speaker 3\n") && told[0].contains("\n2 [00:10] You: And I call the client.\n"), "{told:?}");
        let tasks = tasks(&pool).await;
        let of = |task: &Task| (task.text.clone(), task.due_on.clone(), task.due_words.clone(), task.line_id.clone(), task.quote.clone());
        let some = |text: &str| Some(text.to_string());
        assert_eq!(of(&tasks[0]), ("Send the draft".into(), some("2026-12-22"), some("by Tuesday"), some("line-0"), some("I will send the draft.")));
        // Not before the meeting
        assert_eq!(of(&tasks[1]), ("Call the client".into(), None, None, some("line-1"), some("And I call the client.")));
        assert_eq!(of(&tasks[2]), ("Order chairs".into(), None, None, None, None));
        assert_eq!((tasks[0].for_whom.as_ref().unwrap().name.as_str(), &tasks[2].owner), ("Boris", &None));
        sqlx::query("DELETE FROM tasks WHERE text = 'Order chairs'").execute(&pool).await.unwrap();
        let mut owners: Vec<String> = owners(&pool).await.iter().map(|owner| owner.split_once(' ').unwrap().1.to_string()).collect();
        owners.sort();
        assert_eq!(owners, ["You (user)", "spk_0 Anna (anna)"]);
        assert_eq!(last_search(&pool, "m").await, Some(None));
    }

    #[tokio::test]
    async fn an_answer_that_cannot_be_read_gets_one_more_try() {
        let pool = database().await;
        let model = Model::new(&["I have found some tasks.", r#"[{"task": "Send the draft", "line": 1}]"#]);
        model.looks(&pool).await.unwrap();
        assert_eq!(texts(&pool).await, ["Send the draft"]);
        assert_eq!(model.told.borrow()[0], model.told.borrow()[1]);

        // What was found before stays
        let model = Model::new(&["Sorry.", "", "[]"]);
        assert_eq!(model.looks(&pool).await.unwrap_err(), NO_LIST);
        assert_eq!(model.told.borrow().len(), 2);
        assert_eq!(Model::new(&[]).looks(&pool).await.unwrap_err(), "The language model cannot be reached.");
        assert_eq!(texts(&pool).await, ["Send the draft"]);
        // And there are none any more if the model says so
        Model::new(&["[]"]).looks(&pool).await.unwrap();
        assert!(texts(&pool).await.is_empty());
    }

    #[tokio::test]
    async fn a_small_model_reads_a_long_meeting_in_parts() {
        let pool = database().await;
        for index in 3..200 {
            add_line(&pool, "m", &format!("line-{index}"), "We have talked about the weather for a while.", index as f64 * 10.0, "spk_2").await;
        }
        sqlx::query("UPDATE transcripts SET transcript = 'I will water the flowers.' WHERE id = 'line-150'").execute(&pool).await.unwrap();
        // It finds each promise of its part, and nothing else
        let told = RefCell::new(Vec::new());
        let ask = async |message: String| {
            let promises = message.lines().filter(|line| line.contains(": I will ")).map(|line| {
                let (number, text) = (line.split(' ').next().unwrap(), line.split(": I will ").nth(1).unwrap());
                format!(r#"{{"task": "{text}", "owner": "Speaker 3", "line": {number}}}"#)
            });
            let answer = format!("[{}]", promises.collect::<Vec<_>>().join(", "));
            told.borrow_mut().push(message);
            Ok(answer)
        };
        search(&pool, "m", None, 4000, ask).await.unwrap();
        assert!(told.borrow().len() > 3, "{}", told.borrow().len());
        let tasks = tasks(&pool).await;
        assert_eq!(tasks.iter().map(|task| (task.text.as_str(), task.line_id.as_deref())).collect::<Vec<_>>(), [("send the draft.", Some("line-0")), ("water the flowers.", Some("line-150"))]);
    }

    #[test]
    fn a_task_of_two_parts_is_there_once() {
        let line = |index: usize| crate::database::repositories::task::Line { id: format!("line-{index}"), start: None, speaker: None, text: String::new() };
        let material = Material { meeting_id: "m".into(), lines: (0..9).map(line).collect(), speakers: Vec::new(), kept: Vec::new() };
        let found = |text: &str, owner: &str, line: usize| Found { text: text.into(), owner: Some(owner.into()), line: Some(line), ..Default::default() };
        let day = |text: &str| Some(text.parse().unwrap());

        let mut tasks = Vec::new();
        // The same words for two people are two tasks, and the model repeats itself
        add(&mut tasks, vec![found("Write a report", "Anna", 4), found("Write a report", "Boris", 4), found("Write a report", "Boris", 5)], &material);
        assert_eq!(tasks, [found("Write a report", "Anna", 4), found("Write a report", "Boris", 4)]);
        let friday = Found { due_on: day("2027-01-08"), due_words: Some("by Friday".into()), for_whom: Some("Clara".into()), ..found("Write the report", "boris", 5) };
        add(&mut tasks, vec![friday, found("Write a report", "Anna", 7), found("Call Clara", "You", 7)], &material);
        let boris = Found { due_on: day("2027-01-08"), due_words: Some("by Friday".into()), for_whom: Some("Clara".into()), ..found("Write a report", "Boris", 4) };
        assert_eq!(tasks, [found("Write a report", "Anna", 4), boris, found("Call Clara", "You", 7)]);
        // Nothing is known about the day there. So the one from before counts
        add(&mut tasks, vec![found("Write a report", "Boris", 8), found("Call Clara", "me", 8)], &material);
        assert_eq!((tasks.len(), tasks[1].due_on), (3, day("2027-01-08")));
        // Only the next part has shown who does it
        let mut tasks = vec![Found { owner: None, ..found("Book a room", "", 3) }];
        add(&mut tasks, vec![found("Book the room", "Anna", 3)], &material);
        assert_eq!(tasks, [found("Book a room", "Anna", 3)]);
        // First it was only in the notes, and a later part has the line
        let mut tasks = vec![Found { line: None, ..found("Order the chairs", "You", 0) }];
        add(&mut tasks, vec![found("Order the chairs", "You", 6)], &material);
        assert_eq!(tasks, [found("Order the chairs", "You", 6)]);
        // Almost the same words are not enough: both stay, each with its own day
        let on = |text: &str, line, due| Found { due_on: day(due), ..found(text, "You", line) };
        let (anna, boris) = (on("Send the invoice to Anna", 2, "2027-01-08"), on("Send the invoice to Boris", 9, "2027-02-20"));
        let mut tasks = vec![anna.clone()];
        add(&mut tasks, vec![boris.clone()], &material);
        assert_eq!(tasks, [anna, boris]);
    }

    #[tokio::test]
    async fn the_model_hears_what_the_user_has_said_about_the_list() {
        let pool = database().await;
        Model::new(&[r#"[{"task": "Send the draft", "line": 1}, {"task": "Send a draft", "line": 1}, {"task": "Like the idea", "line": 3}, {"task": "Call the client", "line": 2}]"#]).looks(&pool).await.unwrap();
        for task in tasks(&pool).await {
            let state = match task.text.as_str() {
                "Send a draft" | "Like the idea" => TaskState::Removed,
                "Call the client" => TaskState::Done,
                _ => continue,
            };
            TasksRepository::set_state(&pool, &task.id, state).await.unwrap();
        }
        TasksRepository::add(&pool, "Buy a cake", Some("m"), Some(&Whose::User), None).await.unwrap();
        let model = Model::new(&[r#"[{"task": "Send the draft", "line": 1}, {"task": "Like this idea", "line": 3}]"#]);
        model.looks(&pool).await.unwrap();
        let message = &model.told.borrow()[0];
        assert!(message.contains("already, do not repeat them:\n- Call the client\n- Buy a cake (You)\n\n"), "{message}");
        // The other one was there twice. Whoever hears that it is no task leaves out both
        assert!(message.contains("do not write them again:\n- Like the idea\n\n"), "{message}");
        let mut texts = texts(&pool).await;
        texts.sort();
        assert_eq!(texts, ["Buy a cake", "Call the client", "Send the draft"]);
    }

    #[tokio::test]
    async fn a_result_about_another_text_changes_nothing() {
        let pool = database().await;
        Model::new(&[r#"[{"task": "Send the draft", "line": 1}]"#]).looks(&pool).await.unwrap();
        let ask = async |_| {
            sqlx::query("DELETE FROM transcripts WHERE id = 'line-0'").execute(&pool).await.unwrap();
            Ok(r#"[{"task": "Call the client", "line": 2}]"#.to_string())
        };
        // The user reads why there is nothing new, and can try it again
        assert_eq!(search(&pool, "m", None, LARGE, ask).await.unwrap_err(), HAS_CHANGED);
        assert_eq!(texts(&pool).await, ["Send the draft"]);
        // A meeting that is deleted is not an error that somebody has to read
        assert_eq!(search(&pool, "gone", None, LARGE, async |_| unreachable!()).await, Ok(()));
    }

    /// Its date is that of the import, so nobody knows which Friday was meant
    #[tokio::test]
    async fn an_imported_meeting_has_no_days() {
        let dir = tempfile::tempdir().unwrap();
        for (source, expected) in [("recording", Some("2026-12-22")), ("import", None)] {
            let pool = database().await;
            std::fs::write(dir.path().join("metadata.json"), format!(r#"{{"source": "{source}"}}"#)).unwrap();
            sqlx::query("UPDATE meetings SET folder_path = ?").bind(dir.path().to_str()).execute(&pool).await.unwrap();
            Model::new(&[r#"[{"task": "Send the draft", "due": "2026-12-22", "due_words": "by Tuesday", "line": 1}]"#]).looks(&pool).await.unwrap();
            let task = tasks(&pool).await.remove(0);
            assert_eq!((task.due_on.as_deref(), task.due_words.as_deref()), (expected, Some("by Tuesday")), "{source}");
        }
    }

    #[tokio::test]
    async fn notes_are_enough_and_nothing_is_not() {
        let pool = database().await;
        assert!(!is_worth_it(&pool, "m").await);
        add_line(&pool, "m", "long", &"word ".repeat(20), 40.0, "spk_0").await;
        assert!(is_worth_it(&pool, "m").await);

        add_meeting(&pool, "empty").await;
        let looks = |answer: &'static str| search(&pool, "empty", Some("Russian"), LARGE, async move |message: String| {
            assert!(message.contains("<notes>\nAsk Oleg about the budget\n</notes>") && !message.contains("<transcript>") && message.ends_with("in Russian."));
            Ok(answer.to_string())
        });
        assert_eq!(looks("[]").await.unwrap_err(), NO_TEXT);
        assert!(!is_worth_it(&pool, "empty").await && !is_worth_it(&pool, "gone").await);
        sqlx::query("INSERT INTO meeting_notes (meeting_id, notes_markdown, created_at, updated_at) VALUES ('empty', 'Ask Oleg about the budget', '', '')").execute(&pool).await.unwrap();
        assert!(is_worth_it(&pool, "empty").await);
        looks(r#"[{"task": "Ask Oleg about the budget", "owner": "You", "line": null}]"#).await.unwrap();
        assert!(owners(&pool).await[0].ends_with(" You (user)"));
    }

    #[test]
    fn words_are_counted_in_every_language() {
        for (text, count) in [("", 0), ("Раз — два, three.", 3), ("OK", 1), ("我们明天把合同草案发给鲍里斯然后再讨论预算", 4)] {
            assert_eq!(words(text), count, "{text}");
        }
    }

    #[tokio::test]
    async fn a_summary_or_a_dictation_does_not_wait_for_the_tasks() {
        let asked = AtomicUsize::new(0);
        let (stop, writing) = (CancellationToken::new(), RefCell::new(None));
        let ask = async |request: CancellationToken| match asked.fetch_add(1, Ordering::SeqCst) {
            0 => {
                // Somebody wants a text while the model works
                *writing.borrow_mut() = Some(Awaited::begin());
                request.cancelled().await;
                Err("stopped".to_string())
            }
            _ => Ok("[]".to_string()),
        };
        let is_written = async {
            while asked.load(Ordering::SeqCst) == 0 || writing.borrow().is_none() {
                tokio::task::yield_now().await;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(asked.load(Ordering::SeqCst), 1);
            writing.borrow_mut().take();
        };
        let (answer, ()) = tokio::join!(when_free(&stop, || false, ask), is_written);
        assert_eq!((answer.unwrap().as_str(), asked.load(Ordering::SeqCst)), ("[]", 2));

        // Somebody stops it while it waits for a summary
        let _writing = Awaited::begin();
        let ask = async |request: CancellationToken| {
            asked.fetch_add(1, Ordering::SeqCst);
            // It reads the settings first
            tokio::time::sleep(Duration::from_millis(5)).await;
            request.cancelled().await;
            Err("stopped".to_string())
        };
        let stops = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            stop.cancel();
        };
        let (answer, ()) = tokio::join!(when_free(&stop, || false, ask), stops);
        assert_eq!((answer.unwrap_err().as_str(), asked.load(Ordering::SeqCst)), ("stopped", 3));
    }

    #[tokio::test]
    async fn a_recording_does_not_share_the_computer_with_a_search() {
        static RECORDS: AtomicBool = AtomicBool::new(true);
        let records = |is_so| RECORDS.store(is_so, Ordering::SeqCst);
        let (asked, stop) = (AtomicUsize::new(0), CancellationToken::new());
        let ask = async |request: CancellationToken| match asked.fetch_add(1, Ordering::SeqCst) {
            0 => {
                // The next meeting begins while the model works
                records(true);
                request.cancelled().await;
                Err("stopped".to_string())
            }
            _ => Ok("[]".to_string()),
        };
        let ends = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(asked.load(Ordering::SeqCst), 0);
            records(false);
            while asked.load(Ordering::SeqCst) == 0 {
                tokio::task::yield_now().await;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(asked.load(Ordering::SeqCst), 1);
            records(false);
        };
        let search = tokio::time::timeout(Duration::from_secs(10), when_free(&stop, || RECORDS.load(Ordering::SeqCst), ask));
        let (answer, ()) = tokio::join!(search, ends);
        assert_eq!((answer.expect("it waits forever").unwrap().as_str(), asked.load(Ordering::SeqCst)), ("[]", 2));
    }

    /// The model is a server on this computer, which finds one task each time.
    #[tokio::test]
    async fn a_search_that_waits_reads_the_meeting_as_it_is_then() {
        static RECORDS: AtomicBool = AtomicBool::new(true);
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        let pool = database().await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = CustomOpenAIConfig { endpoint: format!("http://{}", listener.local_addr().unwrap()), api_key: None, model: "small".into(), max_tokens: None, temperature: None, top_p: None };
        SettingsRepository::save_custom_openai_config(&pool, &config).await.unwrap();
        SettingsRepository::save_model_config(&pool, "custom-openai", "small", "large-v3", None).await.unwrap();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                read_http_request(&mut stream).await;
                ASKED.fetch_add(1, Ordering::SeqCst);
                let answer = r#"{"choices":[{"message":{"content":"[{\"task\": \"Send the draft\", \"line\": 1}]"}}]}"#;
                let head = format!("HTTP/1.1 200 X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", answer.len());
                stream.write_all(format!("{head}{answer}").as_bytes()).await.unwrap();
            }
        });
        let stop = CancellationToken::new();
        let finds = |is_recorded| find(&pool, PathBuf::new(), "m", None, None, &stop, is_recorded);
        let is_recorded: fn() -> bool = || RECORDS.load(Ordering::SeqCst);

        let corrects = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(ASKED.load(Ordering::SeqCst), 0);
            add_line(&pool, "m", "line-3", "One more thing.", 30.0, "spk_0").await;
            RECORDS.store(false, Ordering::SeqCst);
        };
        let (result, ()) = tokio::join!(finds(is_recorded), corrects);
        assert_eq!((result, texts(&pool).await, ASKED.load(Ordering::SeqCst)), (Ok(()), vec!["Send the draft".to_string()], 1));

        // After a click it does not wait, and whoever stops one that waits does not wait either
        RECORDS.store(true, Ordering::SeqCst);
        finds(|| false).await.unwrap();
        let stops = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            stop.cancel();
        };
        let (result, ()) = tokio::join!(tokio::time::timeout(Duration::from_secs(10), finds(is_recorded)), stops);
        assert_eq!((result.unwrap(), ASKED.load(Ordering::SeqCst)), (Ok(()), 2));
    }

    /// Waits for a search that ends in the background.
    async fn until(is_so: impl AsyncFn() -> bool) {
        for _ in 0..500 {
            if is_so().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("It does not end");
    }

    #[tokio::test]
    async fn a_meeting_has_one_search_at_a_time_and_its_end_is_told() {
        use tauri::Listener;
        let (pool, app) = (database().await, tauri::test::mock_app());
        // The searches of other tests have other meetings
        for id in ["run", "stopped"] {
            add_meeting(&pool, id).await;
        }
        let heard = Arc::new(Mutex::new(Vec::new()));
        let hears = heard.clone();
        app.listen("tasks-changed", move |event| {
            let id = serde_json::from_str::<serde_json::Value>(event.payload()).unwrap()["meeting_id"].as_str().unwrap().to_string();
            hears.lock().unwrap().push((id.clone(), is_running(&id)));
        });
        let (sender, receiver) = tokio::sync::oneshot::channel::<()>();
        let stopped = Arc::new(AtomicUsize::new(0));
        let waits = |stop: Arc<CancellationToken>| {
            let stopped = stopped.clone();
            async move {
                stop.cancelled().await;
                stopped.fetch_add(1, Ordering::SeqCst);
                Err("This is not for the user".to_string())
            }
        };

        run(app.handle().clone(), pool.clone(), "run".into(), waits);
        assert!(is_running("run"));
        run(app.handle().clone(), pool.clone(), "run".into(), |_| async move {
            let _ = receiver.await;
            Err("The language model cannot be reached.".to_string())
        });
        until(async || stopped.load(Ordering::SeqCst) == 1 && heard.lock().unwrap().len() == 3).await;
        // The first one has ended, and the second one not
        assert_eq!((is_running("run"), last_search(&pool, "run").await), (true, None));
        sender.send(()).unwrap();
        until(async || heard.lock().unwrap().len() == 4).await;
        assert_eq!(last_search(&pool, "run").await, Some(Some("The language model cannot be reached.".into())));
        let running = |is_running: bool| ("run".to_string(), is_running);
        assert_eq!(*heard.lock().unwrap(), [running(true), running(true), running(true), running(false)]);

        run(app.handle().clone(), pool.clone(), "stopped".into(), waits);
        stop_finding_tasks(app.handle().clone(), "stopped".into()).await.unwrap();
        assert!(!is_running("stopped"));
        until(async || heard.lock().unwrap().len() == 7).await;
        assert_eq!((stopped.load(Ordering::SeqCst), last_search(&pool, "stopped").await), (2, None));
        // Nobody is there to be stopped
        stop_finding_tasks(app.handle().clone(), "stopped".into()).await.unwrap();
        assert_eq!(heard.lock().unwrap().len(), 7);
    }

    #[tokio::test]
    async fn a_meeting_that_is_gone_is_not_read_any_more() {
        use crate::database::manager::DatabaseManager;
        use tauri::Manager;
        let (dir, app) = (tempfile::tempdir().unwrap(), tauri::test::mock_app());
        let db_manager = DatabaseManager::new(dir.path().join("test.sqlite").to_str().unwrap(), "").await.unwrap();
        let pool = db_manager.pool().clone();
        app.manage(AppState { db_manager });
        let ids = ["first part", "second part", "deleted"];
        for id in ids {
            add_meeting(&pool, id).await;
            run(app.handle().clone(), pool.clone(), id.into(), |stop| async move {
                stop.cancelled().await;
                Ok(())
            });
        }
        sqlx::query("UPDATE meetings SET updated_at = created_at").execute(&pool).await.unwrap();
        crate::api::api_delete_meeting(app.handle().clone(), app.state(), "deleted".into(), None).await.unwrap();
        assert_eq!(ids.map(is_running), [true, true, false]);
        // The other one is not there, so nothing is deleted
        crate::api::api_delete_meeting(app.handle().clone(), app.state(), "gone".into(), None).await.unwrap_err();
        crate::audio::join::join_meetings(app.handle().clone(), app.state(), "first part".into(), "second part".into()).await.unwrap();
        assert_eq!(ids.map(is_running), [true, false, false]);
        assert!(stop("first part"));
    }
}
