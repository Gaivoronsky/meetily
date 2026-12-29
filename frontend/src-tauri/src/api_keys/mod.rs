//! The API keys. On macOS all of them are in one item of the login keychain, as a small JSON map.
//! On other systems, in the command line and in the MCP server they stay in the database.
//!
//! `keychain` is the item, `database` the place where the keys were before, and this file what happens between them.

pub mod commands;
mod database;
#[cfg(target_os = "macos")]
mod keychain;

pub use database::{note_import, server_in_keychain, with_mark};

use crate::database::repositories::setting::SettingsRepository;
use crate::summary::CustomOpenAIConfig;
use serde::Serialize;
use sqlx::SqlitePool;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// By table and column of the database, such as `settings.openaiApiKey`
type Keys = BTreeMap<String, String>;

/// How long somebody who needs a key waits while a question of macOS is open
const ANSWER: Duration = Duration::from_secs(20);

/// The texts are for the user. None of them has a key in it.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("Meetily was not allowed to use its API keys in the macOS keychain. Choose Try again in Settings > Summary, and Always Allow when macOS asks.")]
    Refused,
    #[error("The macOS keychain is locked. Unlock the keychain “login” in the app Keychain Access, then choose Try again in Settings > Summary.")]
    Locked,
    /// These two after a change: if the keys are known, there is no Try again
    #[error("Meetily was not allowed to change its API keys in the macOS keychain. Do it again, and choose Always Allow when macOS asks.")]
    ChangeRefused,
    #[error("The macOS keychain is locked. Unlock the keychain “login” in the app Keychain Access, then do it again.")]
    ChangeLocked,
    #[error("The key is not in the database of Meetily any more, but the macOS keychain can still have one. {0}")]
    OnlyFromDatabase(String),
    #[error("macOS asks whether Meetily may use its API keys. Answer that first, then try it again.")]
    Asking,
    #[error("The item “Meetily API keys” in the macOS keychain is damaged. Delete it in the app Keychain Access, then enter the keys again.")]
    Damaged,
    #[error("The macOS keychain did not keep the API keys.")]
    NotKept,
    #[error("The macOS keychain did not answer: {0}")]
    Failed(String),
    /// Of the database, not of the keychain
    #[error("{0}")]
    Database(String),
}

impl Error {
    fn of_change(self) -> Self {
        match self {
            Error::Refused => Error::ChangeRefused,
            Error::Locked => Error::ChangeLocked,
            other => other,
        }
    }
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Error::Database(error.to_string())
    }
}

impl From<Error> for sqlx::Error {
    /// The one that shows a text as it is. The settings are read and written with errors of the database.
    fn from(error: Error) -> Self {
        sqlx::Error::InvalidArgument(error.to_string())
    }
}

/// One secret text in one place. Every call can take as long as a question to the user is open.
pub trait Store: Send + Sync + 'static {
    /// None if there is no item
    fn read(&self) -> Result<Option<Vec<u8>>, Error>;
    /// Into the item that was read last, or into a new one if there was none
    fn write(&self, secret: &[u8]) -> Result<(), Error>;
    /// Removes the item that was read last
    fn remove(&self) -> Result<(), Error>;
}

#[derive(Default)]
struct Known {
    /// What is in the item, after it was read once
    keys: Option<Keys>,
    /// The user has said no, or did not unlock the keychain. Nothing asks again until the user does something with the
    /// keys.
    refusal: Option<Error>,
}

pub struct Vault {
    store: Arc<dyn Store>,
    /// Locked during every call of the store, so that there is only one question at a time
    known: Arc<Mutex<Known>>,
    /// Since when a call of the store is running
    since: Arc<std::sync::Mutex<Option<Instant>>>,
    /// Locked while keys go from the database into the item, and while one is saved
    change: Mutex<()>,
}

static VAULT: OnceLock<Arc<Vault>> = OnceLock::new();

/// None where the keys stay in the database
pub fn vault() -> Option<Arc<Vault>> {
    #[cfg(test)]
    if let Some(vault) = tests::VAULT.with_borrow(Clone::clone) {
        return Some(vault);
    }
    VAULT.get().cloned()
}

/// Only the app itself calls this. Nothing waits for it: macOS may ask the user first.
#[cfg(target_os = "macos")]
pub fn start(app: &tauri::AppHandle, pool: &SqlitePool) {
    let vault = VAULT.get_or_init(|| Arc::new(Vault::new(keychain::Keychain::new(&app.config().identifier)))).clone();
    let pool = pool.clone();
    tauri::async_runtime::spawn(async move { vault.begin(&pool).await });
}

/// `known` is what the database has. Such a key comes first: an older version of the app has written it, or it could not
/// be moved yet.
pub async fn or_from_vault(known: Option<String>, name: &str) -> Result<Option<String>, Error> {
    match vault() {
        Some(vault) if known.as_deref().map_or(true, |key| key.trim().is_empty()) => vault.get_within(ANSWER, name).await,
        _ => Ok(known),
    }
}

fn load(store: &dyn Store) -> Result<Keys, Error> {
    let Some(secret) = store.read()? else { return Ok(Keys::new()) };
    // Without the reason: it can have a part of the text in it
    serde_json::from_slice(&secret).map_err(|_| Error::Damaged)
}

/// Reads the whole item first and fails if that fails, so that nothing is overwritten that is not known. Returns what was
/// in it before.
fn edit(store: &dyn Store, known: &mut Known, change: impl FnOnce(&mut Keys)) -> Result<Keys, Error> {
    let before = load(store)?;
    let mut keys = before.clone();
    change(&mut keys);
    let is_changed = keys != before;
    known.keys = Some(before.clone());
    if is_changed {
        if keys.is_empty() {
            store.remove()?;
        } else {
            store.write(&serde_json::to_vec(&keys).map_err(|_| Error::NotKept)?)?;
        }
        known.keys = Some(keys);
    }
    Ok(before)
}

/// From the database. Its file is cleaned in the background: that can take seconds, and nobody has to wait for it.
async fn remove_and_clean(pool: &SqlitePool, keys: &Keys) -> Result<(), Error> {
    database::remove(pool, keys).await?;
    let (pool, keys) = (pool.clone(), keys.clone());
    tokio::spawn(async move {
        database::clean(&pool).await;
        database::clean_copy(&pool, &keys).await;
    });
    Ok(())
}

impl Vault {
    pub fn new(store: impl Store) -> Self {
        Self { store: Arc::new(store), known: Default::default(), since: Default::default(), change: Default::default() }
    }

    async fn begin(&self, pool: &SqlitePool) {
        let change = self.change.lock().await;
        let moved = self.move_in(pool).await;
        // The settings wait for this, but not for the cleaning
        drop(change);
        match moved {
            Ok(true) => {}
            Ok(false) => {
                database::clean(pool).await;
                // From an import before the keys were in the keychain
                if database::has_copy(pool) {
                    if let Ok(keys) = self.read().await {
                        database::clean_copy(pool, &keys).await;
                    }
                }
            }
            Err(e) => log::warn!("The API keys stay in the database until the next start: {}", e),
        }
    }

    /// A dictation or a summary must not hang because of an open question. `time` counts from the question: a dictation
    /// can need two keys, and the next one comes while it is still open.
    async fn get_within(&self, time: Duration, name: &str) -> Result<Option<String>, Error> {
        let since = *self.since.lock().unwrap_or_else(|e| e.into_inner());
        let time = time.saturating_sub(since.map_or(Duration::ZERO, |since| since.elapsed()));
        let keys = tokio::time::timeout(time, self.read()).await.unwrap_or(Err(Error::Asking))?;
        Ok(keys.get(name).cloned())
    }

    async fn read(&self) -> Result<Keys, Error> {
        if let Some(keys) = &self.known.lock().await.keys {
            return Ok(keys.clone());
        }
        self.call(|store, known| {
            if known.keys.is_none() {
                known.keys = Some(load(store)?);
            }
            Ok(known.keys.clone().unwrap_or_default())
        })
        .await
    }

    /// The only way to the store: one call at a time, and never on a thread that others need. A call goes on if nobody
    /// waits for it any more.
    async fn call<T: Send + 'static>(&self, work: impl FnOnce(&dyn Store, &mut Known) -> Result<T, Error> + Send + 'static) -> Result<T, Error> {
        let mut known = self.known.clone().lock_owned().await;
        if let Some(refusal) = &known.refusal {
            return Err(refusal.clone());
        }
        let (store, since) = (self.store.clone(), self.since.clone());
        *since.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        let done = tokio::task::spawn_blocking(move || {
            let done = work(&*store, &mut known);
            known.refusal = match &done {
                Err(refusal @ (Error::Refused | Error::Locked)) => Some(refusal.clone()),
                _ => None,
            };
            *since.lock().unwrap_or_else(|e| e.into_inner()) = None;
            done
        });
        done.await.unwrap_or_else(|_| Err(Error::Failed("the call has crashed".to_string())))
    }

    /// The user does something with the keys, so macOS may ask again.
    async fn may_ask(&self) {
        self.known.lock().await.refusal = None;
    }

    /// Returns what was in the item before.
    async fn edit(&self, change: impl FnOnce(&mut Keys) + Send + 'static) -> Result<Keys, Error> {
        self.call(|store, known| edit(store, known, change)).await.map_err(Error::of_change)
    }

    /// An empty key removes the one that is there.
    pub async fn save(&self, pool: &SqlitePool, name: &str, key: &str) -> Result<(), Error> {
        let _change = self.change.lock().await;
        if self.can_change(pool, name, key).await? {
            let (name, key) = (name.to_string(), key.to_string());
            let change = |keys: &mut Keys| {
                keys.remove(&name);
                if !key.trim().is_empty() {
                    keys.insert(name, key);
                }
            };
            self.edit(change).await?;
        }
        Ok(())
    }

    /// Before a key is saved or removed. An old one that stays in the database would replace it at the next start, so all
    /// are moved first. If the keychain fails, two things are still possible: the same key can be saved again, as the
    /// settings do with every change of the model (then this is false), and one can be removed from the database.
    async fn can_change(&self, pool: &SqlitePool, name: &str, key: &str) -> Result<bool, Error> {
        self.may_ask().await;
        let Err(e) = self.move_in(pool).await else { return Ok(true) };
        let mut stored = database::keys(pool).await?;
        stored.retain(|other, _| other == name);
        match stored.get(name) {
            Some(stored) if stored == key => Ok(false),
            Some(_) if key.trim().is_empty() => {
                remove_and_clean(pool, &stored).await?;
                Err(Error::OnlyFromDatabase(e.of_change().to_string()))
            }
            _ => Err(e.of_change()),
        }
    }

    /// The custom server and its key
    pub async fn save_server(&self, pool: &SqlitePool, config: &CustomOpenAIConfig) -> Result<(), Error> {
        let _change = self.change.lock().await;
        let key = config.api_key.as_deref().filter(|key| !key.trim().is_empty());
        let stored = database::server_with_key(pool).await?;
        let as_it_is = || SettingsRepository::write_custom_openai_config(pool, config, false);
        if key.is_none() && stored.is_none() {
            // It works without the keychain
            return Ok(as_it_is().await?);
        }
        match self.can_change(pool, &stored.unwrap_or_default(), key.unwrap_or_default()).await {
            Ok(true) => self.replace_server(pool, config, key).await,
            // This key was in the database before too
            Ok(false) => Ok(as_it_is().await?),
            Err(e) => {
                if matches!(e, Error::OnlyFromDatabase(_)) {
                    as_it_is().await?;
                }
                Err(e)
            }
        }
    }

    /// First the new key, so that nothing has changed if the keychain refuses it. The one of the address before goes last:
    /// until then the database can still have that address.
    async fn replace_server(&self, pool: &SqlitePool, config: &CustomOpenAIConfig, key: Option<&str>) -> Result<(), Error> {
        let name = database::server_name(&config.endpoint);
        let new = key.map(|key| (name.clone(), key.to_string()));
        let change = |keys: &mut Keys| match new {
            Some(new) => keys.extend([new]),
            None => keys.retain(|name, _| !database::is_server(name)),
        };
        let before = self.edit(change).await?;
        let has_others = before.keys().any(|other| database::is_server(other) && *other != name);
        if let Err(e) = SettingsRepository::write_custom_openai_config(pool, config, key.is_some()).await {
            self.edit(|keys| *keys = before).await?;
            return Err(e.into());
        }
        if key.is_some() && has_others {
            if let Err(e) = self.edit(move |keys| keys.retain(|other, _| *other == name || !database::is_server(other))).await {
                log::warn!("The key of the custom server before is still in the keychain: {}", e);
            }
        }
        Ok(())
    }

    /// Moves the keys of the database into the item, and tells whether there were any. If anything fails they stay in the
    /// database too, where they are still found, and the next time tries it again.
    async fn move_in(&self, pool: &SqlitePool) -> Result<bool, Error> {
        let keys = database::keys(pool).await?;
        if keys.is_empty() {
            return Ok(false);
        }
        self.take(keys.clone(), database::is_imported(pool).await?).await?;
        remove_and_clean(pool, &keys).await?;
        log::info!("{} API keys were moved from the database into the keychain", keys.len());
        Ok(true)
    }

    /// Only what can be read again counts as kept. `is_older`: a key that the item already has stays as it is there.
    async fn take(&self, new: Keys, is_older: bool) -> Result<(), Error> {
        self.call(move |store, known| {
            edit(store, known, |keys| {
                let before = keys.clone();
                keys.extend(new);
                if is_older {
                    keys.extend(before);
                }
            })?;
            let expected = known.keys.take();
            known.keys = Some(load(store)?);
            if known.keys == expected { Ok(()) } else { Err(Error::NotKept) }
        })
        .await
    }

    async fn status(&self, pool: &SqlitePool, again: bool) -> Status {
        let _change = self.change.lock().await;
        if again {
            self.may_ask().await;
        }
        let error = match self.move_in(pool).await {
            Ok(_) => self.read().await.err(),
            Err(e) => Some(e),
        };
        let error = error.map(|e| e.to_string());
        let is_moved = database::keys(pool).await.map_or(true, |keys| keys.is_empty());
        Status { place: if is_moved { Place::Keychain } else { Place::Database }, error }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Keychain,
    /// As plain text
    Database,
}

/// What the settings say about the keys
#[derive(Debug, PartialEq, Serialize)]
pub struct Status {
    pub place: Place,
    /// Why they are not known, or not moved
    pub error: Option<String>,
}

impl Status {
    pub fn asking() -> Self {
        Self { place: Place::Keychain, error: Some(Error::Asking.to_string()) }
    }
}

/// Waits until macOS has an answer, if it asks. `again`: also if the user has refused it before.
pub async fn status(pool: &SqlitePool, again: bool) -> Status {
    match vault() {
        Some(vault) => vault.status(pool, again).await,
        None => Status { place: Place::Database, error: None },
    }
}

#[cfg(test)]
pub(crate) mod tests;
