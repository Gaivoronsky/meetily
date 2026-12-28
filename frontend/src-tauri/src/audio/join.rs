//! Continues a finished meeting: the new recording is saved as a meeting of its own, and then joined to the old one.
//! Until the database has taken it, both are whole. The old files go to the Trash.

use super::ffmpeg::find_ffmpeg_path;
use super::retranscription::{find_audio_file, MeetingInUse};
use crate::database::repositories::meeting::MeetingsRepository;
use crate::state::AppState;
use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tauri::State;

/// No other recording can start meanwhile
const LONGEST_WAIT: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq, Serialize)]
pub struct Joined {
    title: String,
    folder_path: Option<String>,
    /// It is about the old part only
    has_summary: bool,
}

/// `added` becomes the end of `meeting` and does not exist after that.
#[tauri::command]
pub async fn join_meetings(state: State<'_, AppState>, meeting: String, added: String) -> Result<Joined, String> {
    // A new transcription of the old recording would replace the text without the new part
    let mut in_use = MeetingInUse::take(&meeting);
    let end = Instant::now() + LONGEST_WAIT;
    while in_use.is_none() && Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(500)).await;
        in_use = MeetingInUse::take(&meeting);
    }
    if in_use.is_none() {
        return Err("The first part is being transcribed again".into());
    }
    join(state.db_manager.pool(), &meeting, &added).await.map_err(|e| {
        log::error!("The recordings were not joined: {:#}", e);
        format!("{:#}", e)
    })
}

async fn join(pool: &SqlitePool, meeting: &str, added: &str) -> Result<Joined> {
    if meeting == added {
        bail!("These are the same meeting");
    }
    let find = |id: String| async move {
        MeetingsRepository::get_meeting_metadata(pool, &id).await?.with_context(|| "The meeting does not exist any more".to_string())
    };
    let (old, new) = (find(meeting.to_string()).await?, find(added.to_string()).await?);
    let sound = |folder: &Option<String>| folder.as_ref().map(PathBuf::from).and_then(|folder| find_audio_file(&folder).ok());
    let (old_sound, new_sound) = (sound(&old.folder_path), sound(&new.folder_path));

    let end: Option<f64> = sqlx::query_scalar("SELECT MAX(audio_end_time) FROM transcripts WHERE meeting_id = ?").bind(meeting).fetch_one(pool).await?;
    let end = end.unwrap_or(0.0);
    let (offset, files) = match (old_sound, new_sound) {
        (Some(first), Some(second)) => {
            let files = tokio::task::spawn_blocking(move || Files::prepare(first, second)).await??;
            // In a sound of hours the times of a second transcription go some seconds beyond the length in the file.
            // The lines must not mix.
            (files.length.max(end), Some(files))
        }
        (None, None) => (end, None),
        // The times of the text would not fit the sound any more
        _ => bail!("Only one of the recordings has sound, so they stay two meetings"),
    };
    if let Some(files) = &files {
        files.exchange()?;
    }
    if let Err(e) = move_text(pool, meeting, added, offset).await {
        if let Some(files) = &files {
            files.go_back();
        }
        return Err(e);
    }
    // From here on nothing can be lost any more
    let whole = files.as_ref().map(|files| files.whole);
    if let Some(files) = files {
        files.throw_away_old();
    }
    if let (Some(old), Some(new)) = (&old.folder_path, &new.folder_path) {
        if let Err(e) = join_notes(Path::new(old), Path::new(new), offset, whole) {
            log::warn!("The files next to the sound were not joined: {}", e);
        }
        put_away(Path::new(new));
    }
    let summaries: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM summary_processes WHERE meeting_id = ? AND result IS NOT NULL")
        .bind(meeting).fetch_one(pool).await.unwrap_or(0);
    Ok(Joined { title: old.title, folder_path: old.folder_path, has_summary: summaries > 0 })
}

/// The sound of the old recording, and both together
struct Files {
    old: PathBuf,
    /// Where the old one is until everything is done
    aside: PathBuf,
    joined: PathBuf,
    result: PathBuf,
    /// Seconds of the old one
    length: f64,
    /// Seconds of both
    whole: f64,
}

impl Files {
    /// Writes both into a new file. Nothing else changes yet.
    fn prepare(first: PathBuf, second: PathBuf) -> Result<Self> {
        let folder = first.parent().context("The recording has no folder")?.to_path_buf();
        let ffmpeg = find_ffmpeg_path().context("FFmpeg was not found")?;
        let length = length(&ffmpeg, &first)?;
        let joined = folder.join(".joined.mp4");
        // Written anew, because an imported file can have another format
        let output = quiet(&ffmpeg)
            .args(["-hide_banner", "-nostdin", "-y", "-i"])
            .arg(&first)
            .arg("-i")
            .arg(&second)
            .args(["-filter_complex", "[0:a:0]aresample=48000,aformat=channel_layouts=mono[a];[1:a:0]aresample=48000,aformat=channel_layouts=mono[b];[a][b]concat=n=2:v=0:a=1[out]"])
            .args(["-map", "[out]", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"])
            .arg(&joined)
            .output()?;
        if !output.status.success() {
            let _ = std::fs::remove_file(&joined);
            bail!("The sound could not be joined");
        }
        let lengths = self::length(&ffmpeg, &second).and_then(|added| Ok((added, self::length(&ffmpeg, &joined)?)));
        let whole = match lengths {
            Ok((added, whole)) if (whole - length - added).abs() < 2.0 => whole,
            _ => {
                let _ = std::fs::remove_file(&joined);
                bail!("The joined sound has not the right length");
            }
        };
        let extension = first.extension().map(|extension| extension.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(Self { aside: folder.join(format!(".before-joining.{extension}")), result: folder.join("audio.mp4"), joined, old: first, length, whole })
    }

    fn exchange(&self) -> Result<()> {
        std::fs::rename(&self.old, &self.aside).inspect_err(|_| drop(std::fs::remove_file(&self.joined)))?;
        std::fs::rename(&self.joined, &self.result).inspect_err(|_| self.go_back()).context("The sound could not be exchanged")
    }

    fn go_back(&self) {
        let _ = std::fs::remove_file(&self.joined);
        if self.aside.exists() {
            if let Err(e) = std::fs::rename(&self.aside, &self.old) {
                log::error!("The old sound is at {}: {}", self.aside.display(), e);
            } else if self.result != self.old {
                let _ = std::fs::remove_file(&self.result);
            }
        }
    }

    fn throw_away_old(&self) {
        // With a name that one can recognize in the Trash
        let named = self.aside.with_file_name(format!("audio before joining.{}", self.aside.extension().unwrap_or_default().to_string_lossy()));
        let file = if std::fs::rename(&self.aside, &named).is_ok() { named } else { self.aside.clone() };
        put_away(&file);
    }
}

/// Into the Trash. If that does not work, it stays where it is.
fn put_away(path: &Path) {
    #[cfg(target_os = "macos")]
    if let Err(e) = super::recording_saver::move_to_trash(path) {
        log::warn!("{} stays where it is: {}", path.display(), e);
    }
    #[cfg(not(target_os = "macos"))]
    log::info!("{} is not needed any more", path.display());
}

/// Without a window on Windows
fn quiet(ffmpeg: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(ffmpeg);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Seconds, as the file says itself
fn length(ffmpeg: &Path, file: &Path) -> Result<f64> {
    let output = quiet(ffmpeg).args(["-hide_banner", "-nostdin", "-i"]).arg(file).output()?;
    // It complains that nothing is written, after it has told everything
    parse_length(&String::from_utf8_lossy(&output.stderr)).ok_or_else(|| anyhow!("The length of the sound is not known"))
}

fn parse_length(about: &str) -> Option<f64> {
    let (_, rest) = about.split_once("Duration: ")?;
    let mut parts = rest.split(',').next()?.split(':');
    let mut next = || parts.next()?.trim().parse::<f64>().ok();
    let (hours, minutes, seconds) = (next()?, next()?, next()?);
    Some(hours * 3600.0 + minutes * 60.0 + seconds)
}

/// The text of `added` comes after that of `meeting`, and its speakers after the speakers there.
async fn move_text(pool: &SqlitePool, meeting: &str, added: &str, offset: f64) -> Result<()> {
    let mut transaction = pool.begin().await?;
    // First, because a transaction that begins with reading fails if someone else writes before it does
    sqlx::query("UPDATE meetings SET updated_at = ? WHERE id = ?").bind(chrono::Utc::now()).bind(meeting).execute(&mut *transaction).await?;
    let keys = |id: String| sqlx::query_scalar::<_, String>("SELECT DISTINCT speaker FROM transcripts WHERE meeting_id = ? AND speaker LIKE 'spk_%'").bind(id);
    let number = |key: &String| key.strip_prefix("spk_").and_then(|number| number.parse::<usize>().ok());
    let known = keys(meeting.to_string()).fetch_all(&mut *transaction).await?;
    let first_free = known.iter().filter_map(number).max().map_or(0, |last| last + 1);
    let mut added_keys = keys(added.to_string()).fetch_all(&mut *transaction).await?;
    // From the last one, so that no key is taken twice on the way
    added_keys.sort_by_key(|key| std::cmp::Reverse(number(key)));
    for key in &added_keys {
        let Some(number) = number(key) else { continue };
        let new = format!("spk_{}", number + first_free);
        sqlx::query("UPDATE transcripts SET speaker = ? WHERE meeting_id = ? AND speaker = ?").bind(&new).bind(added).bind(key).execute(&mut *transaction).await?;
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) SELECT ?, ?, display_name FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?")
            .bind(meeting).bind(&new).bind(added).bind(key).execute(&mut *transaction).await?;
    }
    sqlx::query("UPDATE transcripts SET meeting_id = ?, audio_start_time = audio_start_time + ?, audio_end_time = audio_end_time + ? WHERE meeting_id = ?")
        .bind(meeting).bind(offset).bind(offset).bind(added).execute(&mut *transaction).await?;
    sqlx::query("UPDATE meeting_chat SET meeting_id = ? WHERE meeting_id = ?").bind(meeting).bind(added).execute(&mut *transaction).await?;
    crate::meeting_notes::join(&mut transaction, meeting, added).await?;
    for table in ["transcript_chunks", "summary_processes", "meeting_speakers"] {
        sqlx::query(&format!("DELETE FROM {table} WHERE meeting_id = ?")).bind(added).execute(&mut *transaction).await?;
    }
    sqlx::query("DELETE FROM meetings WHERE id = ?").bind(added).execute(&mut *transaction).await?;
    transaction.commit().await?;
    Ok(())
}

/// The copy of the text next to the sound, and what is known about it
fn join_notes(old: &Path, new: &Path, offset: f64, length: Option<f64>) -> Result<()> {
    let read = |folder: &Path, name: &str| -> Result<Value> { Ok(serde_json::from_slice(&std::fs::read(folder.join(name))?)?) };
    let write = |name: &str, value: &Value| -> Result<()> {
        let file = old.join(format!(".{name}.tmp"));
        std::fs::write(&file, serde_json::to_vec_pretty(value)?)?;
        Ok(std::fs::rename(file, old.join(name))?)
    };
    if let (Some(length), Ok(mut about)) = (length, read(old, "metadata.json")) {
        about["duration_seconds"] = json!(length);
        about["audio_file"] = json!("audio.mp4");
        write("metadata.json", &about)?;
    }
    let (mut whole, added) = (read(old, "transcripts.json")?, read(new, "transcripts.json")?);
    let segments = whole["segments"].as_array_mut().context("The file has an unknown form")?;
    for mut segment in added["segments"].as_array().cloned().unwrap_or_default() {
        for time in ["audio_start_time", "audio_end_time"] {
            if let Some(seconds) = segment[time].as_f64() {
                segment[time] = json!(seconds + offset);
            }
        }
        segments.push(segment);
    }
    let count = segments.len();
    whole["total_segments"] = json!(count);
    write("transcripts.json", &whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_length_is_read_from_what_ffmpeg_tells() {
        assert_eq!(parse_length("Input #0\n  Duration: 01:02:03.50, start: 0.0, bitrate"), Some(3723.5));
        assert_eq!(parse_length("Duration: N/A, bitrate"), None);
    }

    async fn database() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for (id, title) in [("old", "Planning"), ("new", "Meeting 2")] {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, ?, ?, ?)")
                .bind(id).bind(title).bind(chrono::Utc::now()).bind(chrono::Utc::now()).execute(&pool).await.unwrap();
        }
        for (id, meeting, text, start, speaker) in
            [("a", "old", "One", 1.0, Some("spk_0")), ("b", "old", "Two", 5.0, Some("spk_1")), ("c", "new", "Three", 2.0, Some("spk_0")), ("d", "new", "Four", 4.0, Some("spk_1")), ("e", "new", "Five", 6.0, None)]
        {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, ?, ?, '', ?, ?, 1, ?)")
                .bind(id).bind(meeting).bind(text).bind(start).bind(start + 1.0).bind(speaker).execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO meeting_speakers VALUES ('old', 'spk_0', 'Anna'), ('new', 'spk_1', 'Boris')").execute(&pool).await.unwrap();
        pool
    }

    async fn lines(pool: &SqlitePool) -> Vec<(String, f64, Option<String>, Option<String>)> {
        sqlx::query_as(
            "SELECT t.transcript, t.audio_start_time, t.speaker, s.display_name FROM transcripts t
             LEFT JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             WHERE t.meeting_id = 'old' ORDER BY t.audio_start_time",
        )
        .fetch_all(pool).await.unwrap()
    }

    #[tokio::test]
    async fn the_new_text_comes_after_the_old_one() {
        let pool = database().await;
        // Without sound the end of the text counts
        let joined = join(&pool, "old", "new").await.unwrap();
        assert_eq!(joined, Joined { title: "Planning".into(), folder_path: None, has_summary: false });
        let line = |text: &str, start: f64, speaker: Option<&str>, name: Option<&str>| (text.to_string(), start, speaker.map(str::to_string), name.map(str::to_string));
        let expected = [
            line("One", 1.0, Some("spk_0"), Some("Anna")), line("Two", 5.0, Some("spk_1"), None), line("Three", 8.0, Some("spk_2"), None),
            line("Four", 10.0, Some("spk_3"), Some("Boris")), line("Five", 12.0, None, None),
        ];
        assert_eq!(lines(&pool).await, expected);
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM meetings").fetch_one(&pool).await.unwrap();
        assert_eq!(left, 1);
        assert!(join(&pool, "old", "new").await.is_err() && join(&pool, "old", "old").await.is_err());
    }

    fn tone(path: &Path, seconds: u32, rate: u32) {
        let samples: Vec<f32> = (0..seconds * rate).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        super::super::encode::encode_single_audio(bytemuck::cast_slice(&samples), rate, 1, &path.to_path_buf()).unwrap();
    }

    #[test]
    fn the_sound_is_exchanged_and_can_go_back() {
        if find_ffmpeg_path().is_none() {
            return;
        }
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        // An imported file has another name and another rate
        let (first, second) = (old.path().join("audio.m4a"), new.path().join("audio.mp4"));
        tone(&first, 3, 44_100);
        tone(&second, 2, 48_000);
        let before = std::fs::read(&first).unwrap();
        let files = Files::prepare(first.clone(), second.clone()).unwrap();
        assert!((files.length - 3.0).abs() < 0.1);
        files.exchange().unwrap();
        let whole = crate::audio::decoder::decode_audio_file(&old.path().join("audio.mp4")).unwrap();
        assert!((whole.duration_seconds - 5.0).abs() < 0.2, "{}", whole.duration_seconds);
        assert!(!first.exists());
        files.go_back();
        assert_eq!(std::fs::read(&first).unwrap(), before);
        assert_eq!(std::fs::read_dir(old.path()).unwrap().count(), 1);
        assert!(second.exists());
    }

    #[test]
    fn the_files_next_to_the_sound_are_joined() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for (folder, start) in [(&old, 1.0), (&new, 2.0)] {
            let text = json!({"segments": [{"text": "x", "audio_start_time": start, "audio_end_time": start + 1.0}], "total_segments": 1});
            std::fs::write(folder.path().join("transcripts.json"), text.to_string()).unwrap();
            std::fs::write(folder.path().join("metadata.json"), json!({"meeting_name": "Plan", "duration_seconds": 3.0, "audio_file": "audio.m4a"}).to_string()).unwrap();
        }
        join_notes(old.path(), new.path(), 3.0, Some(5.0)).unwrap();
        let read = |name: &str| -> Value { serde_json::from_slice(&std::fs::read(old.path().join(name)).unwrap()).unwrap() };
        assert_eq!(read("metadata.json"), json!({"meeting_name": "Plan", "duration_seconds": 5.0, "audio_file": "audio.mp4"}));
        let text = read("transcripts.json");
        assert_eq!((&text["total_segments"], &text["segments"][1]["audio_start_time"], &text["segments"][1]["audio_end_time"]), (&json!(2), &json!(5.0), &json!(6.0)));
    }

    #[test]
    fn a_damaged_file_changes_nothing() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (first, second) = (old.path().join("audio.mp4"), new.path().join("audio.mp4"));
        std::fs::write(&first, "x").unwrap();
        std::fs::write(&second, "x").unwrap();
        assert!(Files::prepare(first, second).is_err());
        assert_eq!(std::fs::read_dir(old.path()).unwrap().count(), 1);
    }
}
