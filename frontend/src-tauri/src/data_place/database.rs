//! Looks at a database without the app, and keeps the others away from it while it is copied.

use super::begin::wait;
use super::DATABASE;
use crate::database::manager::MIGRATIONS;
use anyhow::{bail, Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{ConnectOptions, Connection};
use std::fs::File;
use std::future::Future;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How many rows each table has
#[derive(Debug, Clone, PartialEq)]
pub struct Rows(Vec<(String, i64)>);

impl Rows {
    pub fn of(&self, table: &str) -> i64 {
        self.0.iter().find(|(name, _)| name == table).map_or(0, |(_, count)| *count)
    }
}

/// Not in an async function
fn wait_for<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(work)
}

async fn open(file: &Path) -> Result<SqliteConnection> {
    let options = SqliteConnectOptions::new().filename(file).create_if_missing(false).busy_timeout(Duration::from_secs(2));
    options.connect().await.with_context(|| format!("The database does not open: {}", file.display()))
}

async fn count(db: &mut SqliteConnection) -> Result<Rows> {
    let tables: Vec<String> = sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name").fetch_all(&mut *db).await?;
    let mut rows = Vec::new();
    for table in tables {
        let count = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM \"{}\"", table.replace('"', "\"\""))).fetch_one(&mut *db).await?;
        rows.push((table, count));
    }
    Ok(Rows(rows))
}

async fn check(db: &mut SqliteConnection) -> Result<Rows> {
    let found: Vec<String> = sqlx::query_scalar("PRAGMA integrity_check(1)").fetch_all(&mut *db).await?;
    if found != ["ok"] {
        bail!("The database is damaged: {}", found.join(", "));
    }
    let rows = count(db).await?;
    if !rows.0.iter().any(|(name, _)| name == "meetings") {
        bail!("This is no database of Meetily");
    }
    Ok(rows)
}

/// The whole database is read. An error says what is wrong with it.
pub fn read(folder: &Path) -> Result<Rows> {
    wait_for(async {
        let mut db = open(&folder.join(DATABASE)).await?;
        let rows = check(&mut db).await;
        db.close().await?;
        rows
    })
}

/// The number of rows without a look at the rest, which can take long
pub fn read_quickly(folder: &Path) -> Result<Rows> {
    wait_for(async {
        let mut db = open(&folder.join(DATABASE)).await?;
        let rows = count(&mut db).await;
        db.close().await?;
        rows
    })
}

/// Only what this version of Meetily can open
pub fn read_known(folder: &Path) -> Result<Rows> {
    let rows = read(folder)?;
    if !is_known(folder)? {
        bail!("The data there is from another version of Meetily, which this one cannot read. Update Meetily first.");
    }
    Ok(rows)
}

/// A newer Meetily can have changed it so that this one does not open it, for example on another Mac with the same disk.
/// The app would end at once then.
pub fn is_known(folder: &Path) -> Result<bool> {
    let changes: Vec<(i64, Vec<u8>)> = wait_for(async {
        let mut db = open(&folder.join(DATABASE)).await?;
        let changes = sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations").fetch_all(&mut db).await;
        db.close().await?;
        changes.context("This is no database of Meetily")
    })?;
    Ok(changes.iter().all(|(version, checksum)| MIGRATIONS.iter().any(|own| own.version == *version && *own.checksum == **checksum)))
}

/// The recordings can be in the folder of the data too. The meetings know their paths, which lead over the link then.
pub fn redirect(folder: &Path, from: &Path, to: &Path) -> Result<()> {
    wait_for(async {
        let mut db = open(&folder.join(DATABASE)).await?;
        let change = "UPDATE meetings SET folder_path = ?2 || substr(folder_path, length(?1) + 1)
            WHERE folder_path = ?1 OR substr(folder_path, 1, length(?1) + 1) = ?1 || '/'";
        let done = sqlx::query(change).bind(from.to_string_lossy()).bind(to.to_string_lossy()).execute(&mut db).await;
        db.close().await?;
        done?;
        Ok(())
    })
}

/// Nobody else reads or writes the data as long as this exists. A connection that is open while the folder gets another
/// name would delete or write files of the new one, see "Unlinking or renaming a database file while in use" in
/// <https://www.sqlite.org/howtocorrupt.html>. The other programs of Meetily that are asked for something meanwhile say that the database is locked.
pub struct Alone {
    /// As in `one_change` in dictation/cli.rs, for the vocabulary
    _folder: File,
    /// Copied from here. All locks end if another descriptor of this file is closed, so nothing here may open it again,
    /// see "Posix advisory locks canceled by a separate thread doing close()" on the same page.
    pub database: File,
    journal: PathBuf,
    pub rows: Rows,
}

impl Alone {
    pub fn take(folder: &Path, patience: Duration) -> Result<Self> {
        const IN_USE: &str = "Another program is using the data of Meetily at the moment, for example Claude or a command in a terminal. Close it and try again.";
        let held = File::open(folder).with_context(|| folder.display().to_string())?;
        if !wait(patience, || held.try_lock().is_ok()) {
            bail!(IN_USE);
        }
        let (path, journal) = (folder.join(DATABASE), folder.join(format!("{DATABASE}-wal")));
        let mut result = None;
        wait(patience, || {
            result = Self::attempt(&path, &journal).transpose();
            result.is_some()
        });
        let (rows, database) = result.context(IN_USE)??;
        Ok(Self { _folder: held, database, journal, rows })
    }

    /// Nothing if somebody has the database open
    fn attempt(path: &Path, journal: &Path) -> Result<Option<(Rows, File)>> {
        let rows = match wait_for(settle(path)) {
            Err(e) if is_busy(&e) => return Ok(None),
            rows => rows?,
        };
        let database = File::options().read(true).write(true).open(path)?;
        Ok((lock(&database) && is_empty(journal)).then_some((rows, database)))
    }

    /// Before the change itself: the lock is there, and nothing was written
    pub fn is_sure(&self) -> bool {
        lock(&self.database) && is_empty(&self.journal)
    }
}

/// What is only in the journal goes into the database
async fn settle(path: &Path) -> Result<Rows> {
    let mut db = open(path).await?;
    let result = async {
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(&mut db).await?;
        check(&mut db).await
    };
    let result = result.await;
    // Its descriptors are closed after this, before the lock is taken
    db.close().await?;
    result
}

fn is_busy(error: &anyhow::Error) -> bool {
    // SQLITE_BUSY: https://www.sqlite.org/rescode.html#busy
    let code = |e: &sqlx::Error| e.as_database_error().and_then(|e| e.code()?.parse::<i32>().ok());
    error.chain().filter_map(|e| e.downcast_ref::<sqlx::Error>()).filter_map(code).any(|code| code & 0xff == 5)
}

fn is_empty(journal: &Path) -> bool {
    std::fs::metadata(journal).map_or(true, |about| about.len() == 0)
}

/// As SQLite locks a database against everybody: SHARED_FIRST and SHARED_SIZE in its os.h. In WAL mode each connection has a
/// shared lock on these bytes as long as it is open, see SQLITE_LOCK_SHARED in <https://www.sqlite.org/walformat.html>.
fn lock(database: &File) -> bool {
    let bytes = libc::flock { l_start: 0x4000_0002, l_len: 510, l_pid: 0, l_type: libc::F_WRLCK as _, l_whence: libc::SEEK_SET as _ };
    unsafe { libc::fcntl(database.as_raw_fd(), libc::F_SETLK, &bytes) == 0 }
}
