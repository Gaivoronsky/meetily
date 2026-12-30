//! Tauri commands of dictation.

use super::history::{self, Dictation, Stats};
use super::modes::Modes;
use super::pictures;
use super::segments::{self, Segment};
use super::settings::Settings;
use super::vocabulary::Vocabulary;
use super::{by_claude, cloud, send, Message};
use crate::api_keys;
use crate::database::repositories::setting::SettingsRepository;
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{command, AppHandle, Emitter, Manager, Runtime, State};

/// Tells every open page to load the dictation state again
const CHANGED: &str = "dictation-changed";
/// Whether macOS let Tandem hear keys and insert text when the interface asked last
static WAS_TRUSTED: AtomicBool = AtomicBool::new(false);

fn data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| format!("Application data is unavailable: {}", e))
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Serialize)]
pub struct Overview {
    supported: bool,
    /// macOS lets Tandem insert text
    trusted: bool,
    /// macOS lets Tandem take pictures of the screen
    sees_screen: bool,
    settings: Settings,
    modes: Modes,
    vocabulary: Vocabulary,
    /// What Claude has changed in it, until the user has looked at it
    claude_changes: Vec<by_claude::Change>,
}

#[command]
pub async fn get_dictation_overview<R: Runtime>(app: AppHandle<R>) -> Result<Overview, String> {
    let dir = data_dir(&app)?;
    #[cfg(target_os = "macos")]
    let (trusted, sees_screen) = (super::macos::is_trusted(false), super::macos::may_take_pictures(false));
    #[cfg(not(target_os = "macos"))]
    let (trusted, sees_screen) = (false, false);
    // The user comes back from the system settings: the keys that work alone are heard from now on
    if !WAS_TRUSTED.swap(trusted, Ordering::Relaxed) && trusted {
        send(Message::Reload);
    }
    Ok(Overview {
        supported: cfg!(target_os = "macos"),
        trusted,
        sees_screen,
        settings: Settings::load(&dir).map_err(message)?,
        modes: Modes::load(&dir).map_err(message)?,
        vocabulary: Vocabulary::load(&dir).map_err(message)?,
        claude_changes: by_claude::changes(&dir).map_err(message)?,
    })
}

fn changed<R: Runtime>(app: &AppHandle<R>) {
    send(Message::Reload);
    let _ = app.emit(CHANGED, ());
}

#[command]
pub async fn set_dictation_settings<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<(), String> {
    let dir = data_dir(&app)?;
    settings.save(&dir).map_err(message)?;
    changed(&app);
    // A shorter time counts at once, as the settings say before
    remove_old(&app, state.db_manager.pool(), &dir, settings.keep_days).await;
    Ok(())
}

/// The answer to the question in links.rs
pub fn let_links<R: Runtime>(app: &AppHandle<R>, allowed: bool) -> Result<(), String> {
    let dir = data_dir(app)?;
    let settings = Settings { allow_links: allowed, links_asked: true, ..Settings::load(&dir).map_err(message)? };
    settings.save(&dir).map_err(message)?;
    changed(app);
    Ok(())
}

#[command]
pub async fn set_dictation_modes<R: Runtime>(app: AppHandle<R>, modes: Modes) -> Result<(), String> {
    if modes.modes.is_empty() {
        return Err("The last mode cannot be deleted.".to_string());
    }
    modes.save(&data_dir(&app)?).map_err(message)?;
    changed(&app);
    Ok(())
}

#[command]
pub async fn set_dictation_vocabulary<R: Runtime>(app: AppHandle<R>, vocabulary: Vocabulary) -> Result<(), String> {
    by_claude::save_by_user(&data_dir(&app)?, &vocabulary).map_err(message)?;
    changed(&app);
    Ok(())
}

/// A replacement is again as it was before Claude has changed it.
#[command]
pub async fn undo_claude_change<R: Runtime>(app: AppHandle<R>, word: String) -> Result<(), String> {
    let undone = by_claude::undo(&data_dir(&app)?, &word).map_err(message);
    changed(&app);
    undone
}

/// The user has seen the changes until this one.
#[command]
pub async fn keep_claude_changes<R: Runtime>(app: AppHandle<R>, until: String) -> Result<(), String> {
    by_claude::keep(&data_dir(&app)?, &until).map_err(message)?;
    changed(&app);
    Ok(())
}

/// Keys that are chosen for something, but do not come to Tandem
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Refused {
    keys: String,
    /// macOS uses them itself. Otherwise another program has them.
    #[serde(rename(deserialize = "byMac"))]
    by_mac: bool,
}

/// Which of these shortcuts do not work, as far as macOS tells
#[command]
pub async fn refused_shortcuts(shortcuts: Vec<String>) -> Result<Vec<Refused>, String> {
    #[cfg(target_os = "macos")]
    return tokio::task::spawn_blocking(move || super::macos::refused_keys(&shortcuts)).await.map_err(message);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = shortcuts;
        Ok(Vec::new())
    }
}

/// The settings wait for new keys. The current shortcuts must not take them.
#[command]
pub async fn pause_dictation_shortcuts(paused: bool) {
    send(Message::PauseShortcuts(paused));
}

#[command]
pub async fn toggle_dictation() {
    send(Message::Toggle);
}

#[derive(Serialize)]
pub struct VoiceModels {
    models: Vec<cloud::Model>,
    /// Companies whose key is known. The keys never leave Rust.
    with_key: Vec<&'static str>,
    keys: api_keys::Status,
}

/// The voice models of other companies
#[command]
pub async fn get_voice_models(state: State<'_, AppState>) -> Result<VoiceModels, String> {
    let pool = state.db_manager.pool();
    let known = async { (api_keys::status(pool, false).await, cloud::providers_with_key(pool).await) };
    // The list does not wait for the user if macOS asks something
    let known = tokio::time::timeout(Duration::from_secs(2), known).await;
    let (keys, with_key) = known.unwrap_or_else(|_| (api_keys::Status::asking(), Vec::new()));
    Ok(VoiceModels { models: cloud::MODELS.to_vec(), with_key, keys })
}

/// An empty key forgets the one before.
#[command]
pub async fn set_voice_model_key(state: State<'_, AppState>, provider: String, key: String) -> Result<(), String> {
    if !cloud::MODELS.iter().any(|model| model.id.split('/').next() == Some(provider.as_str())) {
        return Err("There is no such company.".to_string());
    }
    SettingsRepository::save_transcript_api_key(state.db_manager.pool(), &provider, key.trim()).await.map_err(message)
}

/// The microphones that are there, for the choice of the best ones
#[command]
pub async fn list_microphones() -> Vec<String> {
    let names = tokio::task::spawn_blocking(|| {
        use cpal::traits::{DeviceTrait, HostTrait};
        cpal::default_host().input_devices().map(|devices| devices.filter_map(|device| device.name().ok()).collect()).unwrap_or_default()
    });
    names.await.unwrap_or_default()
}

/// Several at once. Returns how many there were.
#[command]
pub async fn delete_dictations<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, ids: Vec<String>) -> Result<usize, String> {
    ids.iter().try_for_each(|id| check_id(id))?;
    let dir = data_dir(&app)?;
    let mut count = 0;
    for id in &ids {
        count += usize::from(history::delete(state.db_manager.pool(), id).await.map_err(message)?);
        remove_files(&dir, id);
    }
    let _ = app.emit("dictations-changed", ());
    Ok(count)
}

/// Words and time of each day, newest first, and the programs with the most words
#[command]
pub async fn get_dictation_report(state: State<'_, AppState>) -> Result<history::Report, String> {
    history::report(state.db_manager.pool()).await.map_err(message)
}

/// macOS asks the user itself, but only once. After that its settings page is the way.
#[command]
pub async fn ask_for_dictation_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        let trusted = super::macos::is_trusted(true);
        if !trusted {
            let page = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
            if let Err(e) = std::process::Command::new("open").arg(page).spawn() {
                log::error!("Failed to open the system settings: {}", e);
            }
        }
        trusted
    }
    #[cfg(not(target_os = "macos"))]
    false
}

#[command]
pub async fn list_dictations(
    state: State<'_, AppState>,
    query: String,
    limit: i64,
    offset: i64,
) -> Result<Vec<Dictation>, String> {
    history::list(state.db_manager.pool(), &query, limit.clamp(1, 10_000), offset.max(0)).await.map_err(message)
}

#[command]
pub async fn get_dictation_stats(state: State<'_, AppState>) -> Result<Stats, String> {
    history::stats(state.db_manager.pool()).await.map_err(message)
}

#[derive(Serialize)]
pub struct Program {
    id: String,
    name: String,
}

/// The installed programs, for the choice of a mode by program. With `markdown` only those that open such a file, for a
/// meeting.
#[command]
pub async fn list_programs(markdown: Option<bool>) -> Vec<Program> {
    #[cfg(target_os = "macos")]
    {
        let read = if markdown == Some(true) { super::macos::markdown_programs } else { super::macos::programs };
        let programs = tokio::task::spawn_blocking(read).await.unwrap_or_default();
        programs.into_iter().map(|program| Program { id: program.id, name: program.name }).collect()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = markdown;
        Vec::new()
    }
}

/// A PNG in base64, or nothing if the program is not installed any more
#[command]
pub async fn get_program_icon(id: String) -> Option<String> {
    #[cfg(target_os = "macos")]
    return tokio::task::spawn_blocking(move || super::macos::program_icon(&id)).await.ok().flatten();
    #[cfg(not(target_os = "macos"))]
    {
        let _ = id;
        None
    }
}

#[command]
pub async fn play_dictation_sound(settings: Settings) {
    #[cfg(target_os = "macos")]
    super::macos::play_effect(&settings, super::macos::Effect::Start);
    #[cfg(not(target_os = "macos"))]
    let _ = settings;
}

/// The ID becomes a file name.
fn check_id(id: &str) -> Result<(), String> {
    uuid::Uuid::parse_str(id).map(|_| ()).map_err(|_| "There is no such dictation.".to_string())
}

#[command]
pub async fn delete_dictation<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, id: String) -> Result<(), String> {
    check_id(&id)?;
    history::delete(state.db_manager.pool(), &id).await.map_err(message)?;
    remove_files(&data_dir(&app)?, &id);
    let _ = app.emit("dictations-changed", ());
    Ok(())
}

/// WAV
#[command]
pub async fn get_dictation_audio<R: Runtime>(app: AppHandle<R>, id: String) -> Result<tauri::ipc::Response, String> {
    check_id(&id)?;
    let path = history::audio_path(&data_dir(&app)?, &id);
    let audio = tokio::fs::read(path).await.map_err(|_| "The sound of this dictation is gone.".to_string())?;
    Ok(tauri::ipc::Response::new(audio))
}

/// Pictures of the screen that belong to a dictation, as PNG in base64
#[command]
pub async fn get_dictation_pictures<R: Runtime>(app: AppHandle<R>, id: String) -> Result<Vec<String>, String> {
    use base64::Engine;
    check_id(&id)?;
    let dir = data_dir(&app)?;
    let read = tokio::task::spawn_blocking(move || {
        let files = pictures::of(&dir, &id);
        files.iter().filter_map(|path| Some(base64::engine::general_purpose::STANDARD.encode(std::fs::read(path).ok()?))).collect()
    });
    read.await.map_err(message)
}

/// Selects its file in the Finder, from where it can be dragged into any program. `number` is from 1.
#[command]
pub async fn show_dictation_picture<R: Runtime>(app: AppHandle<R>, id: String, number: usize) -> Result<(), String> {
    check_id(&id)?;
    let path = pictures::path(&data_dir(&app)?, &id, number);
    if !path.is_file() {
        return Err("This picture is gone.".to_string());
    }
    let status = tokio::process::Command::new("/usr/bin/open").arg("-R").arg(path).status().await.map_err(message)?;
    if status.success() { Ok(()) } else { Err("The Finder did not open.".to_string()) }
}

/// macOS asks the user itself, but only once. After that its settings page is the way.
#[command]
pub async fn ask_for_drawing_permission() -> bool {
    #[cfg(target_os = "macos")]
    {
        let is_allowed = super::macos::may_take_pictures(false) || super::macos::may_take_pictures(true);
        if !is_allowed {
            let page = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
            if let Err(e) = std::process::Command::new("open").arg(page).spawn() {
                log::error!("Failed to open the system settings: {}", e);
            }
        }
        is_allowed
    }
    #[cfg(not(target_os = "macos"))]
    false
}

/// The loudest moment of each part of the sound, 0 to 1, for its wave
#[command]
pub async fn get_dictation_peaks<R: Runtime>(app: AppHandle<R>, id: String, bars: usize) -> Result<Vec<f32>, String> {
    check_id(&id)?;
    let path = history::audio_path(&data_dir(&app)?, &id);
    let read = tokio::task::spawn_blocking(move || std::fs::read(path).map(|wav| wav_peaks(&wav, bars.clamp(1, 1000))));
    read.await.map_err(message)?.map_err(|_| "The sound of this dictation is gone.".to_string())
}

/// Of a 16-bit WAV with the header of `super::wav`
fn wav_peaks(wav: &[u8], bars: usize) -> Vec<f32> {
    let samples = wav.get(44..).unwrap_or_default();
    let size = (samples.len() / 2).div_ceil(bars).max(1) * 2;
    let mut peaks: Vec<f32> = samples
        .chunks(size)
        .map(|part| part.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs()).max().unwrap_or(0) as f32)
        .collect();
    peaks.resize(bars, 0.0);
    let loudest = peaks.iter().copied().fold(1.0, f32::max);
    peaks.iter().map(|peak| peak / loudest).collect()
}

/// The saved sound once more, in any mode. The text only goes into the history.
#[command]
pub async fn process_dictation_again(app: AppHandle, id: String, mode_id: String) -> Result<Dictation, String> {
    check_id(&id)?;
    #[cfg(target_os = "macos")]
    {
        let modes = Modes::load(&data_dir(&app)?).map_err(message)?;
        let mode = modes.modes.into_iter().find(|mode| mode.id == mode_id).ok_or("This mode does not exist any more.")?;
        super::process::again(&app, &id, mode).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, mode_id);
        Err("Dictation needs macOS.".to_string())
    }
}

async fn change_speakers<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, id: String, change: impl FnOnce(&mut [Segment])) -> Result<Dictation, String> {
    check_id(&id)?;
    let changed = history::change_speakers(state.db_manager.pool(), &id, change).await.map_err(message)?;
    let _ = app.emit("dictations-changed", ());
    changed.ok_or_else(|| "The speakers of this dictation have changed meanwhile.".to_string())
}

/// An empty name brings the number of the speaker back.
#[command]
pub async fn rename_dictation_speaker<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, id: String, speaker: String, name: String) -> Result<Dictation, String> {
    change_speakers(app, state, id, |segments| segments::rename(segments, &speaker, &name)).await
}

/// One person was taken for two.
#[command]
pub async fn merge_dictation_speakers<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, id: String, from: String, into: String) -> Result<Dictation, String> {
    change_speakers(app, state, id, |segments| segments::merge(segments, &from, &into)).await
}

/// The sound and the pictures
pub fn remove_files(data_dir: &std::path::Path, id: &str) {
    let pictures = pictures::all_files(data_dir, id).into_iter().map(std::fs::remove_file);
    for removed in pictures.chain([history::remove_audio(data_dir, id)]) {
        if let Err(e) = removed {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::error!("A file of a dictation was not deleted: {}", e);
            }
        }
    }
}

/// What was dictated before this is deleted.
pub fn oldest_kept(keep_days: Option<u32>) -> Option<String> {
    keep_days.filter(|days| *days > 0).map(|days| (chrono::Utc::now() - chrono::Duration::days(days as i64)).to_rfc3339())
}

/// Delete what is older than the user wants to keep.
pub async fn remove_old<R: Runtime>(app: &AppHandle<R>, pool: &sqlx::SqlitePool, data_dir: &std::path::Path, keep_days: Option<u32>) {
    let Some(limit) = oldest_kept(keep_days) else { return };
    match history::delete_before(pool, &limit).await {
        Ok(ids) if ids.is_empty() => {}
        Ok(ids) => {
            ids.iter().for_each(|id| remove_files(data_dir, id));
            let _ = app.emit("dictations-changed", ());
        }
        Err(e) => log::error!("Old dictations were not deleted: {}", e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wave_of_a_sound() {
        let mut wav = vec![0; 44];
        [100i16, -200, 0, 50].iter().for_each(|sample| wav.extend_from_slice(&sample.to_le_bytes()));
        assert_eq!(wav_peaks(&wav, 2), [1.0, 0.25]);
        assert_eq!(wav_peaks(&wav[..44], 2), [0.0, 0.0]);
        assert_eq!(wav_peaks(&[], 2), [0.0, 0.0]);
        assert_eq!(wav_peaks(&wav, 6), [0.5, 1.0, 0.0, 0.25, 0.0, 0.0]);
    }

    #[test]
    fn an_id_cannot_lead_to_other_files() {
        assert!(check_id("../../meeting_minutes").is_err() && check_id("").is_err());
        assert!(check_id(&uuid::Uuid::new_v4().to_string()).is_ok());
    }
}
