use super::*;
use crate::database::manager::DatabaseManager;
use crate::database::repositories::setting::SettingsRepository;
use crate::summary::CustomOpenAIConfig;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection, SqliteConnection};
use std::cell::RefCell;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use tempfile::TempDir;

thread_local! {
    /// A test and all that it calls run on one thread, so every test can have its own keychain or none
    pub(super) static VAULT: RefCell<Option<Arc<Vault>>> = const { RefCell::new(None) };
}

#[derive(Default)]
pub(crate) struct Item {
    pub secret: Option<Vec<u8>>,
    pub calls: Vec<&'static str>,
    /// The call with this number, counted from 0, gives this error and changes nothing
    pub failure: Option<(usize, Error)>,
    /// A keychain that says yes and keeps nothing
    pub is_forgetful: bool,
    /// A question that is open until something is sent
    pub question: Option<Receiver<()>>,
}

/// A keychain in memory
#[derive(Clone, Default)]
pub(crate) struct Memory(Arc<std::sync::Mutex<Item>>);

impl Memory {
    fn with(keys: &[(&str, &str)]) -> Self {
        let store = Self::default();
        store.item().secret = Some(serde_json::to_vec(&map(keys)).unwrap());
        store
    }

    pub fn item(&self) -> std::sync::MutexGuard<'_, Item> {
        self.0.lock().unwrap()
    }

    /// The next calls: the first one that is given here gets the number 0
    pub fn fail(&self, call: usize, error: Error) {
        let mut item = self.item();
        item.calls.clear();
        item.failure = Some((call, error));
    }

    fn keys(&self) -> Keys {
        self.item().secret.as_ref().map(|secret| serde_json::from_slice(secret).unwrap()).unwrap_or_default()
    }

    fn call(&self, name: &'static str) -> Result<std::sync::MutexGuard<'_, Item>, Error> {
        let mut item = self.item();
        if let Some(question) = &item.question {
            // The end of the test is an answer too. A question on the thread of the test would never get one
            assert_ne!(question.recv_timeout(Duration::from_secs(10)), Err(RecvTimeoutError::Timeout));
            item.question = None;
        }
        let number = item.calls.len();
        item.calls.push(name);
        match &item.failure {
            Some((call, error)) if *call == number => Err(error.clone()),
            _ => Ok(item),
        }
    }
}

impl Store for Memory {
    fn read(&self) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.call("read")?.secret.clone())
    }

    fn write(&self, secret: &[u8]) -> Result<(), Error> {
        let mut item = self.call("write")?;
        if !item.is_forgetful {
            item.secret = Some(secret.to_vec());
        }
        Ok(())
    }

    fn remove(&self) -> Result<(), Error> {
        self.call("remove")?.secret = None;
        Ok(())
    }
}

/// Until it is dropped, the settings use this keychain, as after a new start of the app.
pub(crate) struct Started;

pub(crate) fn start_with(store: &Memory) -> Started {
    VAULT.set(Some(Arc::new(Vault::new(store.clone()))));
    Started
}

impl Drop for Started {
    fn drop(&mut self) {
        VAULT.set(None);
    }
}

fn map(keys: &[(&str, &str)]) -> Keys {
    keys.iter().map(|(name, key)| (name.to_string(), key.to_string())).collect()
}

const OPENAI: &str = "settings.openaiApiKey";
const GROQ: &str = "settings.groqApiKey";
const DEEPGRAM: &str = "transcript_settings.deepgramApiKey";

/// A file as the app makes it, with these keys as plain text
pub(super) async fn database(keys: &[(&str, &str)]) -> (TempDir, SqlitePool) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("meeting_minutes.sqlite");
    let pool = DatabaseManager::new(file.to_str().unwrap(), "").await.unwrap().pool().clone();
    SettingsRepository::save_model_config(&pool, "openai", "gpt", "large-v3", None).await.unwrap();
    SettingsRepository::save_transcript_config(&pool, "parakeet", "small").await.unwrap();
    for (name, key) in keys {
        put(&pool, name, key).await;
    }
    (dir, pool)
}

async fn put(pool: &SqlitePool, name: &str, key: &str) {
    let (table, column) = name.split_once('.').unwrap();
    sqlx::query(&format!(r#"UPDATE {table} SET "{column}" = $1"#)).bind(key).execute(pool).await.unwrap();
}

/// Whether a file of the database has this text in it, also in a page that is not used any more
fn is_in_files(dir: &TempDir, text: &str) -> bool {
    std::fs::read_dir(dir.path()).unwrap().any(|file| match std::fs::read(file.unwrap().path()) {
        Ok(content) => content.windows(text.len()).any(|part| part == text.as_bytes()),
        // SQLite removes its own files meanwhile
        Err(e) => {
            assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
            false
        }
    })
}

/// Waits for the cleaning in the background
async fn cleaned(pool: &SqlitePool) {
    let version = || sqlx::query_scalar::<_, i64>("PRAGMA user_version").fetch_one(pool);
    let is_clean = async {
        while version().await.unwrap() != 1 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), is_clean).await.expect("nobody has cleaned the file");
}

/// An older version has left a key in a page that is free now
async fn leave_old_key(pool: &SqlitePool) {
    let mut db = pool.acquire().await.unwrap();
    // That one did not overwrite what it deleted
    sqlx::query("PRAGMA secure_delete = OFF").execute(&mut *db).await.unwrap();
    sqlx::query("CREATE TABLE settings_old (key TEXT)").execute(&mut *db).await.unwrap();
    sqlx::query("INSERT INTO settings_old VALUES ($1)").bind("made-up-old".repeat(1000)).execute(&mut *db).await.unwrap();
    sqlx::query("DROP TABLE settings_old").execute(&mut *db).await.unwrap();
    sqlx::query("PRAGMA secure_delete = ON").execute(&mut *db).await.unwrap();
}

const SERVER: &str = r#"{"endpoint":"http://a/v1","apiKey":"made-up-custom","model":"m","maxTokens":5,"temperature":0.7,"topP":null}"#;
const SERVER_COLUMN: &str = "settings.customOpenAIConfig";
const SERVER_A: &str = "settings.customOpenAIConfig http://a/v1";
const SERVER_B: &str = "settings.customOpenAIConfig http://b/v1";

/// As the settings send it
fn server(endpoint: &str, key: Option<&str>, model: &str) -> CustomOpenAIConfig {
    CustomOpenAIConfig { endpoint: endpoint.into(), api_key: key.map(str::to_string), model: model.into(), max_tokens: None, temperature: Some(0.7), top_p: None }
}

/// Address, key and model of the one that is asked for summaries
async fn saved_server(pool: &SqlitePool) -> (String, Option<String>, String) {
    let saved = SettingsRepository::get_custom_openai_config(pool).await.unwrap().unwrap();
    (saved.endpoint, saved.api_key, saved.model)
}

fn as_saved(endpoint: &str, key: Option<&str>, model: &str) -> (String, Option<String>, String) {
    (endpoint.into(), key.map(str::to_string), model.into())
}

#[tokio::test]
async fn all_keys_move_and_leave_nothing_in_the_file() {
    let all: Vec<(String, String)> = ["openai", "anthropic", "groq", "ollama", "openRouter", "gemini", "grok"]
        .map(|name| (format!("settings.{name}ApiKey"), format!("made-up-{name}-summary")))
        .into_iter()
        .chain(["whisper", "deepgram", "elevenLabs", "groq", "openai"].map(|name| (format!("transcript_settings.{name}ApiKey"), format!("made-up-{name}-voice"))))
        .collect();
    let mut all: Vec<(&str, &str)> = all.iter().map(|(name, key)| (name.as_str(), key.as_str())).collect();
    let (dir, pool) = database(&all).await;
    put(&pool, SERVER_COLUMN, SERVER).await;
    all.push((SERVER_A, "made-up-custom"));
    leave_old_key(&pool).await;
    assert!(is_in_files(&dir, "made-up-old") && is_in_files(&dir, "made-up-custom"));

    let store = Memory::default();
    let _app = start_with(&store);
    assert_eq!(status(&pool, false).await, Status { place: Place::Keychain, error: None });
    assert_eq!(store.keys(), map(&all));
    cleaned(&pool).await;
    assert!(!is_in_files(&dir, "made-up"));
    let server: String = sqlx::query_scalar("SELECT customOpenAIConfig FROM settings").fetch_one(&pool).await.unwrap();
    assert_eq!(server, SERVER.replace(r#""made-up-custom""#, "null").replace('}', r#","keyInKeychain":true}"#));

    let of_summaries = |provider| SettingsRepository::get_api_key(&pool, provider);
    assert_eq!(of_summaries("claude").await.unwrap().as_deref(), Some("made-up-anthropic-summary"));
    assert_eq!(of_summaries("gemini").await.unwrap().as_deref(), Some("made-up-gemini-summary"));
    assert_eq!(of_summaries("grok").await.unwrap().as_deref(), Some("made-up-grok-summary"));
    assert_eq!(of_summaries("custom-openai").await.unwrap().as_deref(), Some("made-up-custom"));
    assert_eq!(SettingsRepository::get_transcript_api_key(&pool, "groq").await.unwrap().as_deref(), Some("made-up-groq-voice"));
    // Read, written and read back. After that nothing touches the keychain
    assert_eq!(store.item().calls, ["read", "write", "read"]);
}

#[tokio::test]
async fn a_key_of_an_older_version_replaces_the_one_in_the_keychain() {
    let (_dir, pool) = database(&[(OPENAI, "made-up-newer")]).await;
    // A newer version can have keys that this one does not know
    let store = Memory::with(&[(OPENAI, "made-up-older"), (GROQ, "made-up-groq"), ("settings.futureApiKey", "made-up-future")]);
    let _app = start_with(&store);
    assert_eq!(status(&pool, false).await.error, None);
    assert_eq!(store.keys(), map(&[(OPENAI, "made-up-newer"), (GROQ, "made-up-groq"), ("settings.futureApiKey", "made-up-future")]));
}

#[tokio::test]
async fn a_failure_at_any_step_leaves_the_keys_where_they_were() {
    let before = [(OPENAI, "made-up-1"), (DEEPGRAM, "made-up-2")];
    let failed = || Error::Failed("made-up reason".to_string());
    // The first read, the write, the read back, and a write that keeps nothing
    for (step, error) in [(0, failed()), (1, failed()), (2, failed()), (0, Error::Refused), (0, Error::Locked), (9, Error::NotKept)] {
        let (_dir, pool) = database(&before).await;
        put(&pool, SERVER_COLUMN, SERVER).await;
        let store = Memory::with(&[(GROQ, "made-up-groq")]);
        store.fail(step, error.clone());
        store.item().is_forgetful = error == Error::NotKept;
        let app = start_with(&store);
        assert_eq!(status(&pool, false).await, Status { place: Place::Database, error: Some(error.to_string()) });
        assert_eq!(super::database::keys(&pool).await.unwrap(), map(&[before[0], before[1], (SERVER_A, "made-up-custom")]));
        // The app works as before with them
        assert_eq!(SettingsRepository::get_api_key(&pool, "openai").await.unwrap().as_deref(), Some("made-up-1"));
        assert_eq!(SettingsRepository::get_transcript_api_key(&pool, "deepgram").await.unwrap().as_deref(), Some("made-up-2"));
        assert_eq!(SettingsRepository::get_custom_openai_config(&pool).await.unwrap().unwrap().api_key.as_deref(), Some("made-up-custom"));

        drop(app);
        let secret = store.item().secret.take();
        *store.item() = Item { secret, ..Default::default() };
        let _next_start = start_with(&store);
        assert_eq!(status(&pool, false).await, Status { place: Place::Keychain, error: None });
        assert_eq!(store.keys(), map(&[before[0], before[1], (SERVER_A, "made-up-custom"), (GROQ, "made-up-groq")]));
        assert!(super::database::keys(&pool).await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn a_crash_before_the_removal_is_made_good_by_the_next_start() {
    let (dir, pool) = database(&[(OPENAI, "made-up-1")]).await;
    let store = Memory::default();
    Vault::new(store.clone()).take(super::database::keys(&pool).await.unwrap(), false).await.unwrap();
    assert_eq!((store.keys(), is_in_files(&dir, "made-up-1")), (map(&[(OPENAI, "made-up-1")]), true));

    let _next_start = start_with(&store);
    assert_eq!(status(&pool, false).await, Status { place: Place::Keychain, error: None });
    cleaned(&pool).await;
    assert_eq!((store.keys(), is_in_files(&dir, "made-up-1")), (map(&[(OPENAI, "made-up-1")]), false));
}

/// `meeting_minutes.db` stays in the data folder and is imported again if somebody deletes the newer file to begin anew
#[tokio::test]
async fn an_imported_database_does_not_replace_newer_keys() {
    let (dir, pool) = database(&[(OPENAI, "made-up-older"), (DEEPGRAM, "made-up-2")]).await;
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(&pool).await.unwrap();
    pool.close().await;
    let path = |name| dir.path().join(name).to_str().unwrap().to_string();
    let pool = DatabaseManager::new(&path("new.sqlite"), &path("meeting_minutes.sqlite")).await.unwrap().pool().clone();
    let store = Memory::with(&[(OPENAI, "made-up-newer")]);
    // Also not if it works only later
    store.fail(0, Error::Refused);
    let _app = start_with(&store);
    assert_eq!(status(&pool, false).await.place, Place::Database);
    assert_eq!(status(&pool, true).await, Status { place: Place::Keychain, error: None });
    assert_eq!(store.keys(), map(&[(OPENAI, "made-up-newer"), (DEEPGRAM, "made-up-2")]));

    // After that it is a file like any other, and an older version of the app can write into it
    put(&pool, OPENAI, "made-up-newest").await;
    assert_eq!(status(&pool, false).await.error, None);
    assert_eq!(store.keys(), map(&[(OPENAI, "made-up-newest"), (DEEPGRAM, "made-up-2")]));
}

/// As the first versions have made it: without the columns that came later
async fn first_database(dir: &TempDir) -> SqliteConnection {
    let options = SqliteConnectOptions::new().filename(dir.path().join("meeting_minutes.db")).create_if_missing(true);
    let mut db = options.connect().await.unwrap();
    for query in [
        "CREATE TABLE meetings (id TEXT PRIMARY KEY, title TEXT)",
        "INSERT INTO meetings VALUES ('m', 'Garden')",
        "CREATE TABLE settings (id TEXT PRIMARY KEY, provider TEXT, model TEXT, whisperModel TEXT, groqApiKey TEXT, openaiApiKey TEXT)",
        "INSERT INTO settings VALUES ('1', 'openai', 'm', 'w', 'made-up-only-here', 'made-up-first')",
        "CREATE TABLE transcript_settings (id TEXT PRIMARY KEY, provider TEXT, model TEXT, deepgramApiKey TEXT)",
        "INSERT INTO transcript_settings VALUES ('1', 'deepgram', 'm', 'made-up-second')",
    ] {
        sqlx::query(query).execute(&mut db).await.unwrap();
    }
    db
}

/// Somebody has imported a database of the first versions, and an earlier version of the app has left the copy as it was
#[tokio::test]
async fn the_copy_of_the_first_database_loses_the_keys_that_are_kept() {
    let (dir, pool) = database(&[]).await;
    first_database(&dir).await.close().await.unwrap();
    // The first versions had no place for the last one
    let known = [(OPENAI, "made-up-newer"), (DEEPGRAM, "made-up-second"), ("settings.anthropicApiKey", "made-up-later")];
    let store = Memory::with(&known);
    // Not known yet, so nothing is removed
    store.fail(0, Error::Refused);
    let _app = start_with(&store);
    vault().unwrap().begin(&pool).await;
    assert!(is_in_files(&dir, "made-up-first") && is_in_files(&dir, "made-up-second"));

    assert_eq!(status(&pool, true).await.error, None);
    vault().unwrap().begin(&pool).await;
    assert!(!is_in_files(&dir, "made-up-first") && !is_in_files(&dir, "made-up-second"));
    // This is the only place that has it
    let mut db = SqliteConnectOptions::new().filename(dir.path().join("meeting_minutes.db")).connect().await.unwrap();
    let groq: String = sqlx::query_scalar("SELECT groqApiKey FROM settings").fetch_one(&mut db).await.unwrap();
    let title: String = sqlx::query_scalar("SELECT title FROM meetings").fetch_one(&mut db).await.unwrap();
    assert_eq!((groq.as_str(), title.as_str()), ("made-up-only-here", "Garden"));
    assert_eq!(store.keys(), map(&known));
}

#[tokio::test]
async fn an_import_leaves_no_key_in_its_copy() {
    let (dir, pool) = database(&[(OPENAI, "made-up-1"), (SERVER_COLUMN, SERVER)]).await;
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(&pool).await.unwrap();
    pool.close().await;
    let path = |name| dir.path().join(name).to_str().unwrap().to_string();
    std::fs::rename(path("meeting_minutes.sqlite"), path("meeting_minutes.db")).unwrap();
    let pool = DatabaseManager::new(&path("meeting_minutes.sqlite"), &path("meeting_minutes.db")).await.unwrap().pool().clone();
    assert!(is_in_files(&dir, "made-up-1") && is_in_files(&dir, "made-up-custom"));
    let store = Memory::default();
    let _app = start_with(&store);
    assert_eq!(status(&pool, false).await, Status { place: Place::Keychain, error: None });
    let is_clean = async {
        while is_in_files(&dir, "made-up") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), is_clean).await.expect("the files have no key any more");
    assert_eq!(store.keys(), map(&[(OPENAI, "made-up-1"), (SERVER_A, "made-up-custom")]));
}

#[tokio::test]
async fn a_key_that_was_written_meanwhile_is_not_removed() {
    let (_dir, pool) = database(&[(OPENAI, "made-up-new")]).await;
    put(&pool, SERVER_COLUMN, SERVER).await;
    super::database::remove(&pool, &map(&[(OPENAI, "made-up-old"), (SERVER_A, "made-up-old"), (SERVER_B, "made-up-custom")])).await.unwrap();
    assert_eq!(super::database::keys(&pool).await.unwrap(), map(&[(OPENAI, "made-up-new"), (SERVER_A, "made-up-custom")]));
}

/// The file cannot always be made anew, for example without space on the disk
#[tokio::test]
async fn a_removed_key_is_overwritten_also_without_a_new_file() {
    // As long as a real one: what comes in its place does not cover it
    let key = "made-up-".repeat(20);
    let (dir, pool) = database(&[(OPENAI, &key)]).await;
    super::database::remove(&pool, &map(&[(OPENAI, &key)])).await.unwrap();
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(&pool).await.unwrap();
    assert!(!is_in_files(&dir, "made-up"));
}

/// A key can have been removed before the first start of this version. `meetily --mcp` reads while it answers.
#[tokio::test]
async fn a_file_without_a_key_is_cleaned_too_and_a_reader_only_delays_it() {
    let (dir, pool) = database(&[]).await;
    leave_old_key(&pool).await;
    let mut other = pool.connect_options().as_ref().clone().connect().await.unwrap();
    let mut reading = other.begin().await.unwrap();
    sqlx::query("SELECT count(*) FROM settings").execute(&mut *reading).await.unwrap();

    let _app = start_with(&Memory::default());
    let vault = vault().unwrap();
    let settings = async {
        let begun = Instant::now();
        assert_eq!(status(&pool, false).await, Status { place: Place::Keychain, error: None });
        begun.elapsed()
    };
    // The cleaning waits five seconds for the reader, the settings do not
    let (_, waited) = tokio::join!(vault.begin(&pool), settings);
    assert!(waited < Duration::from_secs(3));
    assert!(is_in_files(&dir, "made-up-old"));
    reading.rollback().await.unwrap();
    vault.begin(&pool).await;
    assert!(!is_in_files(&dir, "made-up-old"));

    // Only once
    leave_old_key(&pool).await;
    vault.begin(&pool).await;
    assert!(is_in_files(&dir, "made-up-old"));
}

/// Lines of a transcript with the same time are sorted by `rowid`
#[tokio::test]
async fn cleaning_keeps_the_order_of_the_rows() {
    let (_dir, pool) = database(&[(OPENAI, "made-up-1")]).await;
    sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('m', '', '', '')").execute(&pool).await.unwrap();
    for (id, length) in [("d", 1), ("x", 100_000), ("a", 1), ("c", 1), ("b", 1)] {
        let insert = "INSERT INTO transcripts (id, meeting_id, transcript, timestamp) VALUES ($1, 'm', $2, '')";
        sqlx::query(insert).bind(id).bind("x".repeat(length)).execute(&pool).await.unwrap();
    }
    sqlx::query("DELETE FROM transcripts WHERE id = 'x'").execute(&pool).await.unwrap();
    let free_pages = || sqlx::query_scalar::<_, i64>("PRAGMA freelist_count").fetch_one(&pool);
    assert!(free_pages().await.unwrap() > 0);
    let _app = start_with(&Memory::default());
    assert_eq!(status(&pool, false).await.error, None);
    cleaned(&pool).await;
    assert_eq!(free_pages().await.unwrap(), 0);
    let order: Vec<String> = sqlx::query_scalar("SELECT id FROM transcripts ORDER BY rowid").fetch_all(&pool).await.unwrap();
    assert_eq!(order, ["d", "a", "c", "b"]);
}

#[tokio::test]
async fn a_key_is_saved_only_after_the_others_were_read() {
    let (dir, pool) = database(&[]).await;
    let store = Memory::with(&[(GROQ, "made-up-groq")]);
    let _app = start_with(&store);
    let error = Error::Failed("made-up reason".to_string());
    for step in [0, 1] {
        store.fail(step, error.clone());
        assert_eq!(SettingsRepository::save_api_key(&pool, "openai", "made-up-1").await.unwrap_err().to_string(), error.to_string());
        assert_eq!(store.keys(), map(&[(GROQ, "made-up-groq")]));
    }
    store.item().secret = Some(b"{ not JSON made-up".to_vec());
    store.fail(9, error);
    let damaged = SettingsRepository::save_transcript_api_key(&pool, "deepgram", "made-up-2").await.unwrap_err().to_string();
    assert_eq!(damaged, Error::Damaged.to_string());
    assert_eq!(store.item().secret.as_deref(), Some(&b"{ not JSON made-up"[..]));
    // Not as plain text either
    assert!(!is_in_files(&dir, "made-up"));
}

#[tokio::test]
async fn keys_that_are_saved_together_are_all_kept() {
    let (_dir, pool) = database(&[(DEEPGRAM, "made-up-0")]).await;
    let store = Memory::default();
    let _app = start_with(&store);
    let saved = tokio::join!(
        SettingsRepository::save_api_key(&pool, "openai", "made-up-1"),
        SettingsRepository::save_api_key(&pool, "groq", "made-up-2"),
        SettingsRepository::save_transcript_api_key(&pool, "groq", "made-up-3"),
        status(&pool, false),
    );
    assert!(saved.0.is_ok() && saved.1.is_ok() && saved.2.is_ok());
    assert_eq!(store.keys(), map(&[(DEEPGRAM, "made-up-0"), (OPENAI, "made-up-1"), (GROQ, "made-up-2"), ("transcript_settings.groqApiKey", "made-up-3")]));
}

#[tokio::test]
async fn a_new_key_wins_over_one_that_could_not_be_moved() {
    let (_dir, pool) = database(&[(OPENAI, "made-up-old")]).await;
    let store = Memory::default();
    store.fail(0, Error::Refused);
    let app = start_with(&store);
    assert_eq!(status(&pool, false).await.place, Place::Database);
    SettingsRepository::save_api_key(&pool, "openai", "made-up-new").await.unwrap();
    drop(app);
    let _next_start = start_with(&store);
    assert_eq!(status(&pool, false).await.place, Place::Keychain);
    assert_eq!(SettingsRepository::get_api_key(&pool, "openai").await.unwrap().as_deref(), Some("made-up-new"));
}

/// The settings save it again with another model
#[tokio::test]
async fn a_key_that_could_not_be_moved_can_be_saved_again() {
    let (_dir, pool) = database(&[(OPENAI, "made-up-1")]).await;
    let store = Memory::default();
    let _app = start_with(&store);
    for key in ["made-up-1", "made-up-2"] {
        store.fail(0, Error::Refused);
        assert_eq!(SettingsRepository::save_api_key(&pool, "openai", key).await.is_ok(), key == "made-up-1");
        assert_eq!(super::database::keys(&pool).await.unwrap(), map(&[(OPENAI, "made-up-1")]));
    }
}

#[tokio::test]
async fn a_key_that_could_not_be_moved_can_be_removed() {
    let (dir, pool) = database(&[(OPENAI, "made-up-1"), (DEEPGRAM, "made-up-2")]).await;
    let store = Memory::with(&[(OPENAI, "made-up-older")]);
    let _app = start_with(&store);
    store.fail(0, Error::Refused);
    // The keychain can still have one, and nobody knows
    let error = SettingsRepository::save_api_key(&pool, "openai", "").await.unwrap_err().to_string();
    assert_eq!(error, Error::OnlyFromDatabase(Error::ChangeRefused.to_string()).to_string());
    assert_eq!(super::database::keys(&pool).await.unwrap(), map(&[(DEEPGRAM, "made-up-2")]));
    cleaned(&pool).await;
    assert!(!is_in_files(&dir, "made-up-1"));
}

#[tokio::test]
async fn an_empty_key_removes_it_and_the_last_one_the_item() {
    let (_dir, pool) = database(&[]).await;
    let store = Memory::with(&[(OPENAI, "made-up-1"), (DEEPGRAM, "made-up-2")]);
    let _app = start_with(&store);
    SettingsRepository::save_transcript_api_key(&pool, "deepgram", "").await.unwrap();
    assert_eq!(SettingsRepository::get_transcript_api_key(&pool, "deepgram").await.unwrap(), None);
    assert_eq!(store.keys(), map(&[(OPENAI, "made-up-1")]));
    SettingsRepository::delete_api_key(&pool, "openai").await.unwrap();
    assert_eq!(store.item().secret, None);
    // Nothing to remove, so there is nothing to ask
    store.item().calls.clear();
    SettingsRepository::delete_api_key(&pool, "openai").await.unwrap();
    assert_eq!(store.item().calls, ["read"]);
}

#[tokio::test]
async fn a_refused_question_comes_back_only_when_the_user_does_something() {
    let (_dir, pool) = database(&[]).await;
    let store = Memory::with(&[(OPENAI, "made-up-1")]);
    store.fail(0, Error::Refused);
    let _app = start_with(&store);
    let of = |provider| SettingsRepository::get_api_key(&pool, provider);
    let (openai, groq, claude) = tokio::join!(of("openai"), of("groq"), of("claude"));
    for key in [openai, groq, claude] {
        assert_eq!(key.unwrap_err().to_string(), Error::Refused.to_string());
    }
    assert_eq!(status(&pool, false).await, Status { place: Place::Keychain, error: Some(Error::Refused.to_string()) });
    assert_eq!(store.item().calls, ["read"]);

    assert_eq!(status(&pool, true).await.error, None);
    assert_eq!(of("openai").await.unwrap().as_deref(), Some("made-up-1"));
    assert_eq!(store.item().calls, ["read", "read"]);
}

/// macOS asks for the password of the keychain, and "Cancel" is a refusal too
#[tokio::test]
async fn a_locked_keychain_does_not_ask_for_its_password_again_and_again() {
    let (_dir, pool) = database(&[]).await;
    let store = Memory::with(&[(OPENAI, "made-up-1")]);
    store.fail(0, Error::Locked);
    let _app = start_with(&store);
    for _ in 0..2 {
        assert_eq!(SettingsRepository::get_api_key(&pool, "openai").await.unwrap_err().to_string(), Error::Locked.to_string());
    }
    assert_eq!(store.item().calls, ["read"]);
    assert_eq!(status(&pool, true).await.error, None);
    assert_eq!(SettingsRepository::get_api_key(&pool, "openai").await.unwrap().as_deref(), Some("made-up-1"));
}

/// The keys are known, so the settings have no button "Try again"
#[tokio::test]
async fn a_change_that_is_refused_does_not_send_the_user_to_try_again() {
    let (_dir, pool) = database(&[]).await;
    let store = Memory::with(&[(OPENAI, "made-up-1")]);
    let _app = start_with(&store);
    assert_eq!(status(&pool, false).await.error, None);
    for (reason, message) in [(Error::Refused, Error::ChangeRefused), (Error::Locked, Error::ChangeLocked)] {
        store.fail(0, reason);
        let error = SettingsRepository::save_api_key(&pool, "openai", "made-up-2").await.unwrap_err().to_string();
        assert_eq!(error, message.to_string());
        assert!(!error.contains("Try again"));
        assert_eq!(status(&pool, false).await.error, None);
    }
}

#[tokio::test]
async fn an_open_question_holds_nobody_for_long() {
    let (_dir, pool) = database(&[]).await;
    let store = Memory::with(&[(OPENAI, "made-up-1")]);
    let (answer, question) = channel();
    store.item().question = Some(question);
    let _app = start_with(&store);
    // The question must not be on this thread, or the time would not pass
    let time = Duration::from_millis(500);
    assert_eq!(vault().unwrap().get_within(time, OPENAI).await, Err(Error::Asking));
    // A dictation can need a second key, for its language model
    let begun = Instant::now();
    assert_eq!(vault().unwrap().get_within(time, GROQ).await, Err(Error::Asking));
    assert!(begun.elapsed() < time / 2);
    answer.send(()).unwrap();
    assert_eq!(SettingsRepository::get_api_key(&pool, "openai").await.unwrap().as_deref(), Some("made-up-1"));
    // The answer to the first question was enough
    assert_eq!(store.item().calls, ["read"]);
}

#[tokio::test]
async fn the_custom_server_and_its_key_change_together() {
    let (dir, pool) = database(&[]).await;
    let store = Memory::with(&[(OPENAI, "made-up-1")]);
    let _app = start_with(&store);
    let save = |endpoint, key| { let pool = &pool; async move { SettingsRepository::save_custom_openai_config(pool, &server(endpoint, key, "m")).await } };
    save("http://a/v1", Some("made-up-a")).await.unwrap();
    assert_eq!(store.keys(), map(&[(OPENAI, "made-up-1"), (SERVER_A, "made-up-a")]));
    assert!(!is_in_files(&dir, "made-up"));

    // The new address is not stored, so nothing has changed
    sqlx::query("CREATE TRIGGER full BEFORE UPDATE ON settings BEGIN SELECT RAISE(ABORT, 'full'); END").execute(&pool).await.unwrap();
    for (endpoint, key) in [("http://b/v1", Some("made-up-b")), ("http://a/v1", Some("made-up-b")), ("http://a/v1", None)] {
        save(endpoint, key).await.unwrap_err();
        assert_eq!(store.keys(), map(&[(OPENAI, "made-up-1"), (SERVER_A, "made-up-a")]));
    }
    // As after a crash: the new key is there, the new address is not
    store.fail(3, Error::Refused);
    save("http://b/v1", Some("made-up-b")).await.unwrap_err();
    assert_eq!(saved_server(&pool).await, as_saved("http://a/v1", Some("made-up-a"), "m"));
    sqlx::query("DROP TRIGGER full").execute(&pool).await.unwrap();

    // The keychain refuses the new key, so the address does not change either
    store.fail(1, Error::Refused);
    save("http://b/v1", Some("made-up-c")).await.unwrap_err();
    assert_eq!(saved_server(&pool).await, as_saved("http://a/v1", Some("made-up-a"), "m"));

    save("http://b/v1", Some("made-up-c")).await.unwrap();
    assert_eq!(saved_server(&pool).await, as_saved("http://b/v1", Some("made-up-c"), "m"));
    assert_eq!(store.keys(), map(&[(OPENAI, "made-up-1"), (SERVER_B, "made-up-c")]));
    SettingsRepository::delete_api_key(&pool, "custom-openai").await.unwrap();
    assert_eq!(store.keys(), map(&[(OPENAI, "made-up-1")]));
    assert!(SettingsRepository::get_custom_openai_config(&pool).await.unwrap().is_none());
}

#[tokio::test]
async fn a_custom_server_that_could_not_be_moved_keeps_its_key() {
    let (_dir, pool) = database(&[]).await;
    put(&pool, SERVER_COLUMN, SERVER).await;
    let store = Memory::default();
    let app = start_with(&store);
    // Another model, and another address
    for endpoint in ["http://a/v1", "http://b/v1"] {
        store.fail(0, Error::Refused);
        SettingsRepository::save_custom_openai_config(&pool, &server(endpoint, Some("made-up-custom"), "new")).await.unwrap();
        assert_eq!(saved_server(&pool).await, as_saved(endpoint, Some("made-up-custom"), "new"));
    }
    // A new key is not written as plain text
    store.fail(0, Error::Refused);
    let error = SettingsRepository::save_custom_openai_config(&pool, &server("http://b/v1", Some("made-up-new"), "new")).await.unwrap_err();
    assert_eq!(error.to_string(), Error::ChangeRefused.to_string());

    drop(app);
    store.fail(9, Error::Refused);
    let _next_start = start_with(&store);
    assert_eq!(status(&pool, false).await, Status { place: Place::Keychain, error: None });
    assert_eq!(store.keys(), map(&[(SERVER_B, "made-up-custom")]));
    assert_eq!(saved_server(&pool).await, as_saved("http://b/v1", Some("made-up-custom"), "new"));
}

#[tokio::test]
async fn the_key_of_a_custom_server_can_be_removed_from_the_database() {
    let (_dir, pool) = database(&[]).await;
    put(&pool, SERVER_COLUMN, SERVER).await;
    let store = Memory::default();
    store.fail(0, Error::Refused);
    let _app = start_with(&store);
    let without_key = server("http://a/v1", None, "new");
    let error = SettingsRepository::save_custom_openai_config(&pool, &without_key).await.unwrap_err();
    assert_eq!(error.to_string(), Error::OnlyFromDatabase(Error::ChangeRefused.to_string()).to_string());
    // The rest is saved, and the server can be used although the keychain does not answer
    assert_eq!(saved_server(&pool).await, as_saved("http://a/v1", None, "new"));
}

/// The address can change without the keychain: in an older version of the app, or with an old copy of the database
#[tokio::test]
async fn the_key_of_a_custom_server_goes_to_no_other_address() {
    let (_dir, pool) = database(&[]).await;
    let store = Memory::with(&[(SERVER_A, "made-up-a")]);
    let _app = start_with(&store);
    let older = r#"{"endpoint":"http://b/v1","apiKey":null,"model":"old"}"#;
    let copy = older.replace('}', r#","keyInKeychain":true}"#);
    for config in [older, &copy] {
        put(&pool, SERVER_COLUMN, config).await;
        assert_eq!(status(&pool, false).await.error, None);
        assert_eq!(saved_server(&pool).await, as_saved("http://b/v1", None, "old"));
    }
    put(&pool, SERVER_COLUMN, &copy.replace("//b/", "//a/")).await;
    assert_eq!(saved_server(&pool).await, as_saved("http://a/v1", Some("made-up-a"), "old"));
}

/// Such as LM Studio. An old key of another provider must not stop it.
#[tokio::test]
async fn a_custom_server_without_a_key_works_without_the_keychain() {
    let (_dir, pool) = database(&[(GROQ, "made-up-groq")]).await;
    let store = Memory::with(&[(OPENAI, "made-up-1")]);
    store.fail(0, Error::Refused);
    let _app = start_with(&store);
    assert_eq!(status(&pool, false).await.error, Some(Error::Refused.to_string()));
    for model in ["first", "second"] {
        SettingsRepository::save_custom_openai_config(&pool, &server("http://a/v1", None, model)).await.unwrap();
        assert_eq!(saved_server(&pool).await, as_saved("http://a/v1", None, model));
    }
    assert_eq!(store.item().calls, ["read"]);
}

/// Windows, Linux, the command line and the MCP server
#[tokio::test]
async fn without_a_keychain_the_database_has_the_keys() {
    let (_dir, pool) = database(&[]).await;
    SettingsRepository::save_api_key(&pool, "openai", "made-up-1").await.unwrap();
    SettingsRepository::save_transcript_api_key(&pool, "deepgram", "made-up-2").await.unwrap();
    assert_eq!(super::database::keys(&pool).await.unwrap(), map(&[(OPENAI, "made-up-1"), (DEEPGRAM, "made-up-2")]));
    assert_eq!(SettingsRepository::get_api_key(&pool, "openai").await.unwrap().as_deref(), Some("made-up-1"));
    assert_eq!(status(&pool, true).await, Status { place: Place::Database, error: None });
}

#[test]
fn no_message_shows_a_key() {
    let store = Memory::default();
    // `serde_json` quotes a text that is in the wrong place
    store.item().secret = Some(br#""made-up""#.to_vec());
    let error = load(&store).unwrap_err();
    assert!(!format!("{error} {error:?} {:?}", sqlx::Error::from(error.clone())).contains("made-up"));
}

#[tokio::test]
async fn an_engine_on_this_computer_needs_no_key() {
    let (_dir, pool) = database(&[]).await;
    for provider in ["parakeet", "tinyasr", "cohere"] {
        SettingsRepository::save_transcript_api_key(&pool, provider, "").await.unwrap();
        assert_eq!(SettingsRepository::get_transcript_api_key(&pool, provider).await.unwrap(), None, "{provider}");
    }
}
