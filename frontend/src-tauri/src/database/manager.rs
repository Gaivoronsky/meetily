use sqlx::{migrate::MigrateDatabase, sqlite::{SqliteConnectOptions, SqlitePoolOptions}, Connection, Result, Sqlite, SqlitePool};
use crate::database::repositories::summary::SummaryProcessesRepository;
use crate::database::repositories::task::TasksRepository;
use std::fs;
use std::path::Path;
use std::str::FromStr;
use tauri::Manager;

pub static MIGRATIONS: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// SQLite ends a transaction by itself after some errors, for example if the disk is full, and sqlx goes on as if it were still
/// there. Later transactions of this connection are only parts of one that nobody ends. If one of them is given up, the
/// database stays locked for everybody, and what is saved over this connection is lost, until the pool closes it because of its
/// age. So a connection that comes back with a transaction is closed at once, and the pool opens a new one.
pub(crate) fn pool_options() -> SqlitePoolOptions {
    SqlitePoolOptions::new().after_release(|connection, _| Box::pin(async move {
        // The end of a transaction that was dropped is still on its way, and is done before this answers
        connection.ping().await?;
        Ok(!connection.is_in_transaction())
    }))
}

#[derive(Clone)]
pub struct DatabaseManager {
    pool: SqlitePool,
}

impl DatabaseManager {
    pub async fn new(tauri_db_path: &str, backend_db_path: &str) -> Result<Self> {
        if let Some(parent_dir) = Path::new(tauri_db_path).parent() {
            if !parent_dir.exists() {
                fs::create_dir_all(parent_dir).map_err(|e| sqlx::Error::Io(e))?;
            }
        }

        let mut is_import = false;
        if !Path::new(tauri_db_path).exists() {
            if Path::new(backend_db_path).exists() {
                log::info!(
                    "Copying database from {} to {}",
                    backend_db_path,
                    tauri_db_path
                );
                fs::copy(backend_db_path, tauri_db_path).map_err(|e| sqlx::Error::Io(e))?;
                is_import = true;
            } else {
                log::info!("Creating database at {}", tauri_db_path);
                Sqlite::create_database(tauri_db_path).await?;
            }
        }

        // Of every connection, also of those that the pool opens later: what is deleted is overwritten, and what SQLite needs
        // for a moment is in memory. The voice of somebody must not stay in a page that is not used any more, or in a file of
        // the temporary folder: long changes in a transaction would write the old pages there.
        let options = SqliteConnectOptions::from_str(tauri_db_path)?.pragma("secure_delete", "ON").pragma("temp_store", "MEMORY");
        let pool = pool_options().connect_with(options).await?;

        MIGRATIONS.run(&pool).await?;
        if is_import {
            crate::api_keys::note_import(&pool).await?;
        }
        // Not a reason to have no meetings: the disk may be full
        match SummaryProcessesRepository::end_pending(&pool).await {
            Ok(0) => {}
            Ok(count) => log::info!("{count} summaries were not finished before the last end of the app"),
            Err(e) => log::error!("Unfinished summaries are not marked: {e}"),
        }
        if let Err(e) = TasksRepository::forget_removed(&pool).await {
            log::error!("Removed tasks are not deleted: {e}");
        }

        Ok(DatabaseManager { pool })
    }

    // NOTE: So for the first time users they needs to start the application
    // after they can just delete the existing .sqlite file and then copy the existing .db file to
    // the current app dir, So the system detects legacy db and copy it and starts with that data
    // (Newly created .sqlite with the copied content from .db)
    pub async fn new_from_app_handle(app_handle: &tauri::AppHandle) -> Result<Self> {
        // Resolve the app's data directory
        let app_data_dir = app_handle
            .path()
            .app_data_dir()
            .expect("failed to get app data dir");
        if !app_data_dir.exists() {
            fs::create_dir_all(&app_data_dir).map_err(|e| sqlx::Error::Io(e))?;
        }

        // Define database paths
        let tauri_db_path = app_data_dir
            .join("meeting_minutes.sqlite")
            .to_string_lossy()
            .to_string();
        // Legacy backend DB path (for auto-migration if exists)
        let backend_db_path = app_data_dir
            .join("meeting_minutes.db")
            .to_string_lossy()
            .to_string();

        // WAL file paths for defensive cleanup
        let wal_path = app_data_dir.join("meeting_minutes.sqlite-wal");
        let shm_path = app_data_dir.join("meeting_minutes.sqlite-shm");

        log::info!("Tauri DB path: {}", tauri_db_path);
        log::info!("Legacy backend DB path: {}", backend_db_path);

        // Try to open database with defensive WAL handling
        let manager = match Self::new(&tauri_db_path, &backend_db_path).await {
            Ok(db_manager) => {
                log::info!("Database opened successfully");
                Ok(db_manager)
            }
            Err(e) => {
                // Check if error is due to corrupted WAL file
                let error_msg = e.to_string();
                if error_msg.contains("malformed") || error_msg.contains("corrupt") {
                    log::warn!("Database appears corrupted, likely due to orphaned WAL file. Attempting recovery...");
                    log::warn!("Error details: {}", error_msg);

                    // Delete potentially corrupted WAL/SHM files
                    if wal_path.exists() {
                        match fs::remove_file(&wal_path) {
                            Ok(_) => log::info!("Removed orphaned WAL file: {:?}", wal_path),
                            Err(e) => log::warn!("Failed to remove WAL file: {}", e),
                        }
                    }
                    if shm_path.exists() {
                        match fs::remove_file(&shm_path) {
                            Ok(_) => log::info!("Removed orphaned SHM file: {:?}", shm_path),
                            Err(e) => log::warn!("Failed to remove SHM file: {}", e),
                        }
                    }

                    // Retry connection without WAL files
                    log::info!("Retrying database connection after WAL cleanup...");
                    match Self::new(&tauri_db_path, &backend_db_path).await {
                        Ok(db_manager) => {
                            log::info!("Database opened successfully after WAL recovery");
                            Ok(db_manager)
                        }
                        Err(retry_err) => {
                            log::error!("Database connection failed even after WAL cleanup: {}", retry_err);
                            Err(retry_err)
                        }
                    }
                } else {
                    // Not a WAL-related error, propagate original error
                    log::error!("Database connection failed: {}", error_msg);
                    Err(e)
                }
            }
        }?;
        #[cfg(target_os = "macos")]
        crate::api_keys::start(app_handle, manager.pool());
        crate::voices::start(app_handle, manager.pool());
        Ok(manager)
    }

    /// Check if this is the first launch (sqlite database doesn't exist yet)
    pub async fn is_first_launch(app_handle: &tauri::AppHandle) -> Result<bool> {
        let app_data_dir = app_handle
            .path()
            .app_data_dir()
            .expect("failed to get app data dir");

        let tauri_db_path = app_data_dir.join("meeting_minutes.sqlite");

        Ok(!tauri_db_path.exists())
    }

    /// Import a legacy database from the specified path and initialize
    pub async fn import_legacy_database(
        app_handle: &tauri::AppHandle,
        legacy_db_path: &str,
    ) -> Result<Self> {
        let app_data_dir = app_handle
            .path()
            .app_data_dir()
            .expect("failed to get app data dir");

        if !app_data_dir.exists() {
            fs::create_dir_all(&app_data_dir).map_err(|e| sqlx::Error::Io(e))?;
        }

        // Copy legacy database to app data directory as meeting_minutes.db
        let target_legacy_path = app_data_dir.join("meeting_minutes.db");
        log::info!(
            "Copying legacy database from {} to {}",
            legacy_db_path,
            target_legacy_path.display()
        );

        fs::copy(legacy_db_path, &target_legacy_path).map_err(|e| sqlx::Error::Io(e))?;

        // Now use the standard initialization which will detect and migrate the legacy db
        Self::new_from_app_handle(app_handle).await
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Cleanup database connection and checkpoint WAL
    /// This should be called on application shutdown to ensure:
    /// - All WAL changes are written to the main database file
    /// - The .wal and .shm files are deleted
    /// - Connection pool is gracefully closed
    pub async fn cleanup(&self) -> Result<()> {
        log::info!("Starting database cleanup...");

        // Force checkpoint of WAL to main database file and remove WAL file
        // TRUNCATE mode: checkpoints all pages AND deletes the WAL file
        match sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(&self.pool)
            .await
        {
            Ok(_) => log::info!("WAL checkpoint completed successfully"),
            Err(e) => log::warn!("WAL checkpoint failed (non-fatal): {}", e),
        }

        // Close the connection pool gracefully
        self.pool.close().await;
        log::info!("Database connection pool closed");

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{pool::PoolConnection, ConnectOptions, SqliteConnection};

    /// All connections that the pool can have at once overwrite what they delete, and write nothing into the temporary folder
    async fn assert_careful(manager: &DatabaseManager) {
        let mut connections = Vec::new();
        while connections.len() < manager.pool().options().get_max_connections() as usize {
            connections.push(manager.pool().acquire().await.unwrap());
        }
        assert!(connections.len() > 1);
        for connection in &mut connections {
            for (pragma, expected) in [("secure_delete", 1), ("temp_store", 2)] {
                let value: i64 = sqlx::query_scalar(&format!("PRAGMA {pragma}")).fetch_one(&mut **connection).await.unwrap();
                assert_eq!(value, expected, "{pragma}");
            }
        }
    }

    #[tokio::test]
    async fn no_connection_leaves_deleted_things_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name).to_str().unwrap().to_string();
        let (database, older) = (path("meeting_minutes.sqlite"), path("meeting_minutes.db"));
        // A new one, one that is there already, and a copy of an old one
        for file in [&database, &database, &path("copy.sqlite")] {
            let manager = DatabaseManager::new(file, &older).await.unwrap();
            assert_careful(&manager).await;
            manager.cleanup().await.unwrap();
            fs::copy(&database, &older).unwrap();
        }
    }

    /// Tandem has ended while the summaries of `new` and `again` were written. `again` had one before.
    #[tokio::test]
    async fn no_summary_is_being_written_after_a_start() {
        use SummaryProcessesRepository as Summaries;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("meeting_minutes.sqlite").to_str().unwrap().to_string();
        let manager = DatabaseManager::new(&file, "").await.unwrap();
        let pool = manager.pool();
        let (before, now) = (chrono::Utc::now() - chrono::Duration::minutes(5), chrono::Utc::now());
        let summary = serde_json::json!({ "markdown": "Plan" });
        for id in ["new", "again", "ready"] {
            add_meeting(pool, id).await.unwrap();
            if id != "new" {
                Summaries::create_or_reset_process(pool, id, before).await.unwrap();
                assert!(Summaries::update_process_completed(pool, id, before, summary.clone(), 1, 1.0).await.unwrap());
            }
            if id != "ready" {
                Summaries::create_or_reset_process(pool, id, now).await.unwrap();
            }
        }
        let ready = Summaries::get_summary_data(pool, "ready").await.unwrap().unwrap();
        manager.cleanup().await.unwrap();

        let manager = DatabaseManager::new(&file, "").await.unwrap();
        let pool = manager.pool();
        for (id, result) in [("new", None), ("again", Some(summary.to_string()))] {
            let process = Summaries::get_summary_data(pool, id).await.unwrap().unwrap();
            assert_eq!((process.status.as_str(), process.result), ("failed", result), "{id}");
            assert!(process.error.unwrap().contains("Tandem was closed"));
            // What was written before the end cannot come any more, and the user can begin again
            assert!(!Summaries::update_process_completed(pool, id, now, summary.clone(), 1, 1.0).await.unwrap());
            Summaries::create_or_reset_process(pool, id, chrono::Utc::now()).await.unwrap();
        }
        let after = Summaries::get_summary_data(pool, "ready").await.unwrap().unwrap();
        assert_eq!((after.status, after.updated_at, after.error), (ready.status, ready.updated_at, None));
    }

    #[tokio::test]
    async fn a_task_that_was_removed_is_gone_after_a_start_if_no_search_would_find_it_again() {
        use crate::database::repositories::task::State;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("meeting_minutes.sqlite").to_str().unwrap().to_string();
        let manager = DatabaseManager::new(&file, "").await.unwrap();
        let pool = manager.pool();
        add_meeting(pool, "m").await.unwrap();
        for (text, meeting, state) in [("Buy coffee", None, State::Removed), ("Buy tea", None, State::Done), ("Buy milk", None, State::Open), ("Buy chairs", Some("m"), State::Removed)] {
            let task = TasksRepository::add(pool, text, meeting, None, None).await.unwrap();
            TasksRepository::set_state(pool, &task.id, state).await.unwrap();
        }
        manager.cleanup().await.unwrap();

        let manager = DatabaseManager::new(&file, "").await.unwrap();
        let left: Vec<String> = sqlx::query_scalar("SELECT text FROM tasks ORDER BY text").fetch_all(manager.pool()).await.unwrap();
        assert_eq!(left, ["Buy chairs", "Buy milk", "Buy tea"]);
    }

    /// The pool of the app, and another program, which does not wait. All connections but one are taken, so that each
    /// transaction gets the one of the transaction before.
    async fn with_one_connection(dir: &tempfile::TempDir) -> (SqlitePool, Vec<PoolConnection<Sqlite>>, SqliteConnection) {
        let file = dir.path().join("meeting_minutes.sqlite");
        let pool = DatabaseManager::new(file.to_str().unwrap(), "").await.unwrap().pool().clone();
        let mut taken = Vec::new();
        while taken.len() + 1 < pool.options().get_max_connections() as usize {
            taken.push(pool.acquire().await.unwrap());
        }
        let other = SqliteConnectOptions::new().filename(&file).busy_timeout(std::time::Duration::ZERO).connect().await.unwrap();
        (pool, taken, other)
    }

    async fn add_meeting(connection: impl sqlx::Executor<'_, Database = Sqlite>, id: &str) -> Result<()> {
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, '', '', '')").bind(id).execute(connection).await.map(|_| ())
    }

    async fn give_up(pool: &SqlitePool, id: &str) -> Result<()> {
        let mut transaction = pool.begin().await.unwrap();
        add_meeting(&mut *transaction, id).await
    }

    #[tokio::test]
    async fn a_transaction_that_sqlite_has_ended_blocks_nobody() {
        let dir = tempfile::tempdir().unwrap();
        let (pool, _taken, mut other) = with_one_connection(&dir).await;
        // SQLite ends a transaction by itself if the disk is full
        let trigger = "CREATE TRIGGER full BEFORE INSERT ON meetings WHEN NEW.id = 'full' BEGIN SELECT RAISE(ROLLBACK, 'database or disk is full'); END";
        sqlx::query(trigger).execute(&pool).await.unwrap();

        give_up(&pool, "full").await.unwrap_err();
        give_up(&pool, "given up").await.unwrap();
        // The connection is back after this
        drop(pool.acquire().await.unwrap());

        add_meeting(&mut other, "other").await.unwrap();
        add_meeting(&pool, "later").await.unwrap();
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM meetings ORDER BY id").fetch_all(&mut other).await.unwrap();
        assert_eq!(ids, ["later", "other"]);
    }

    #[tokio::test]
    async fn a_transaction_that_is_given_up_costs_no_connection() {
        let dir = tempfile::tempdir().unwrap();
        let (pool, _taken, _) = with_one_connection(&dir).await;
        sqlx::query("CREATE TEMP TABLE the_same_one (id)").execute(&pool).await.unwrap();
        for id in ["1", "2", "3"] {
            give_up(&pool, id).await.unwrap();
            sqlx::query("SELECT id FROM the_same_one").fetch_all(&pool).await.unwrap();
        }
    }
}
