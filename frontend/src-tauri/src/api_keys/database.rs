//! The keys in the database, where every program of the user could read them.

use super::Keys;
use serde_json::Value;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection, Result, SqliteConnection, SqliteExecutor, SqlitePool};
use std::path::PathBuf;

const COLUMNS: [(&str, &str); 12] = [
    ("settings", "openaiApiKey"),
    ("settings", "anthropicApiKey"),
    ("settings", "groqApiKey"),
    ("settings", "ollamaApiKey"),
    ("settings", "openRouterApiKey"),
    ("settings", "geminiApiKey"),
    ("settings", "grokApiKey"),
    // Nothing reads this one, but there can be a key in it
    ("transcript_settings", "whisperApiKey"),
    ("transcript_settings", "deepgramApiKey"),
    ("transcript_settings", "elevenLabsApiKey"),
    ("transcript_settings", "groqApiKey"),
    ("transcript_settings", "openaiApiKey"),
];
/// The key of the custom server is a part of a JSON text. In the item its name has the address in it, so that no other
/// server gets it: the address can change alone, by an older version of the app or by a copy of the database.
const CUSTOM_SERVER: &str = "settings.customOpenAIConfig ";
/// Stands in the JSON text if the key is in the keychain. A server without a key must work without the keychain.
const IN_KEYCHAIN: &str = "keyInKeychain";

/// `PRAGMA user_version` of a file that has no old key in a free page. Any other one is cleaned once, also without a key:
/// it can have been removed before. Nothing else uses this number, and older versions of the app do not mind it, as they
/// would a migration.
const CLEAN: i64 = 1;
/// The file is a copy of a database of the first versions, and its keys were not moved yet
const IMPORTED: i64 = 2;

pub fn server_name(address: &str) -> String {
    format!("{CUSTOM_SERVER}{address}")
}

pub fn is_server(name: &str) -> bool {
    name.starts_with(CUSTOM_SERVER)
}

/// The name of the key, if this JSON text of a custom server says that it is in the keychain
pub fn server_in_keychain(config: &str) -> Option<String> {
    let config: Value = serde_json::from_str(config).ok()?;
    is_in_keychain(&config).then(|| name_of(&config))
}

/// The JSON text without the key, but with the mark that it is in the keychain
pub fn with_mark(config: &str) -> serde_json::Result<String> {
    Ok(mark(serde_json::from_str(config)?).to_string())
}

fn mark(mut config: Value) -> Value {
    config["apiKey"] = Value::Null;
    config[IN_KEYCHAIN] = true.into();
    config
}

fn is_in_keychain(config: &Value) -> bool {
    config[IN_KEYCHAIN] == true
}

fn name_of(config: &Value) -> String {
    server_name(config["endpoint"].as_str().unwrap_or_default())
}

fn key_of(config: &Value) -> Option<&str> {
    config["apiKey"].as_str().filter(|key| !key.trim().is_empty())
}

async fn server(db: impl SqliteExecutor<'_>) -> Result<Option<Value>> {
    let config: Option<Option<String>> = sqlx::query_scalar("SELECT customOpenAIConfig FROM settings WHERE id = '1'").fetch_optional(db).await?;
    Ok(config.flatten().and_then(|config| serde_json::from_str(&config).ok()).filter(Value::is_object))
}

/// The name of the key of the custom server, if it has one, here or in the keychain
pub async fn server_with_key(pool: &SqlitePool) -> Result<Option<String>> {
    Ok(server(pool).await?.filter(|config| key_of(config).is_some() || is_in_keychain(config)).map(|config| name_of(&config)))
}

pub async fn keys(pool: &SqlitePool) -> Result<Keys> {
    let mut keys = Keys::new();
    for (table, column) in COLUMNS {
        let query = format!(r#"SELECT "{column}" FROM {table} WHERE id = '1'"#);
        let key: Option<Option<String>> = sqlx::query_scalar(&query).fetch_optional(pool).await?;
        if let Some(key) = key.flatten().filter(|key| !key.trim().is_empty()) {
            keys.insert(format!("{table}.{column}"), key);
        }
    }
    if let Some(config) = server(pool).await? {
        keys.extend(key_of(&config).map(|key| (name_of(&config), key.to_string())));
    }
    Ok(keys)
}

/// Removes these keys, but not one that was written since. Nothing of them stays in the file or in its log.
pub async fn remove(pool: &SqlitePool, keys: &Keys) -> Result<()> {
    let mut db = pool.acquire().await?;
    sqlx::query("PRAGMA secure_delete = ON").execute(&mut *db).await?;
    let mut change = db.begin().await?;
    for (table, column) in COLUMNS {
        if let Some(key) = keys.get(&format!("{table}.{column}")) {
            let query = format!(r#"UPDATE {table} SET "{column}" = NULL WHERE id = '1' AND "{column}" = $1"#);
            sqlx::query(&query).bind(key).execute(&mut *change).await?;
        }
    }
    if let Some(config) = server(&mut *change).await? {
        if key_of(&config).is_some_and(|key| keys.get(&name_of(&config)).is_some_and(|removed| removed == key)) {
            sqlx::query("UPDATE settings SET customOpenAIConfig = $1 WHERE id = '1'").bind(mark(config).to_string()).execute(&mut *change).await?;
        }
    }
    sqlx::query("PRAGMA user_version = 0").execute(&mut *change).await?;
    change.commit().await?;
    Ok(())
}

/// The app's own copy of a database of the first versions, which stays after the import
fn copy_of_first_versions(pool: &SqlitePool) -> Option<PathBuf> {
    Some(pool.connect_options().get_filename().with_file_name("meeting_minutes.db")).filter(|file| file.is_file())
}

pub fn has_copy(pool: &SqlitePool) -> bool {
    copy_of_first_versions(pool).is_some()
}

/// Removes the keys of that copy, but only those with a name in `known`: they were moved, or a newer one has taken their
/// place. Of any other key this can be the only one. The meetings stay, and a failure is tried again by the next start.
pub async fn clean_copy(pool: &SqlitePool, known: &Keys) {
    if let Some(file) = copy_of_first_versions(pool) {
        if let Err(e) = try_to_clean_copy(file, known).await {
            log::warn!("The copy of the first database can still have API keys: {}", e);
        }
    }
}

async fn try_to_clean_copy(file: PathBuf, known: &Keys) -> Result<()> {
    // What SQLite needs for a moment is in memory, so that no old page with a key gets into a file of the temporary folder
    let mut db = SqliteConnectOptions::new().filename(file).pragma("temp_store", "MEMORY").connect().await?;
    sqlx::query("PRAGMA secure_delete = ON").execute(&mut db).await?;
    let mut removed = 0;
    for (table, column) in COLUMNS {
        if known.contains_key(&format!("{table}.{column}")) && has_column(&mut db, table, column).await? {
            let query = format!(r#"UPDATE {table} SET "{column}" = NULL WHERE "{column}" IS NOT NULL"#);
            removed += sqlx::query(&query).execute(&mut db).await?.rows_affected();
        }
    }
    if has_column(&mut db, "settings", "customOpenAIConfig").await? {
        let config = server(&mut db).await?;
        if let Some(config) = config.filter(|config| key_of(config).is_some() && known.contains_key(&name_of(config))) {
            sqlx::query("UPDATE settings SET customOpenAIConfig = $1 WHERE id = '1'").bind(mark(config).to_string()).execute(&mut db).await?;
            removed += 1;
        }
    }
    let version: i64 = sqlx::query_scalar("PRAGMA user_version").fetch_one(&mut db).await?;
    if removed > 0 || version != CLEAN {
        // As in `try_to_clean`: a key can have been there before
        sqlx::query("VACUUM").execute(&mut db).await?;
        sqlx::query(&format!("PRAGMA user_version = {CLEAN}")).execute(&mut db).await?;
    }
    // The last one takes the log with it
    db.close().await
}

/// The first versions did not have all of them, and SQLite takes an unknown name in quotation marks for a text.
async fn has_column(db: &mut SqliteConnection, table: &str, column: &str) -> Result<bool> {
    let query = "SELECT COUNT(*) > 0 FROM pragma_table_info($1) WHERE name = $2 COLLATE NOCASE";
    sqlx::query_scalar(query).bind(table).bind(column).fetch_one(db).await
}

pub async fn note_import(pool: &SqlitePool) -> Result<()> {
    sqlx::query(&format!("PRAGMA user_version = {IMPORTED}")).execute(pool).await?;
    Ok(())
}

pub async fn is_imported(pool: &SqlitePool) -> Result<bool> {
    let version: i64 = sqlx::query_scalar("PRAGMA user_version").fetch_one(pool).await?;
    Ok(version == IMPORTED)
}

/// Pages that were freed before can have older keys: SQLite does not overwrite them by itself. Without a new file made of
/// what is there now, they would stay. If this fails, such as while another program reads, the next start tries again.
pub async fn clean(pool: &SqlitePool) {
    if let Err(e) = try_to_clean(pool).await {
        log::warn!("Old pages of the database are not cleaned yet: {}", e);
    }
}

async fn try_to_clean(pool: &SqlitePool) -> Result<()> {
    let mut db = pool.acquire().await?;
    let version: i64 = sqlx::query_scalar("PRAGMA user_version").fetch_one(&mut *db).await?;
    if version == CLEAN {
        return Ok(());
    }
    // The order of the row numbers, which transcripts are sorted by, stays the same
    let made_anew = sqlx::query("VACUUM").execute(&mut *db).await;
    // Also after a failure: the log still has the pages with the keys
    let (is_busy, _, _): (i64, i64, i64) = sqlx::query_as("PRAGMA wal_checkpoint(TRUNCATE)").fetch_one(&mut *db).await?;
    made_anew?;
    if is_busy != 0 {
        return Err(sqlx::Error::InvalidArgument("another program reads it".to_string()));
    }
    sqlx::query(&format!("PRAGMA user_version = {CLEAN}")).execute(&mut *db).await?;
    Ok(())
}
