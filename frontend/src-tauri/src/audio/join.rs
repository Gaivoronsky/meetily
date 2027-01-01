//! Continues a finished meeting: the new recording is saved as a meeting of its own, and then joined to the old one.
//! Until the database has taken it, both are whole. The old files go to the Trash.

use super::checkpoints;
use super::ffmpeg::find_ffmpeg_path;
use super::retranscription::{find_audio_file, MeetingInUse};
use super::tracks;
use crate::database::repositories::speaker::SpeakersRepository;
use crate::database::repositories::task::TasksRepository;
use crate::database::repositories::voice::{AnswersRepository, VoicesRepository};
use crate::database::repositories::{meeting::MeetingsRepository, summary::SummaryProcessesRepository};
use crate::diarization::commands::update_transcripts_json;
use crate::state::AppState;
use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Runtime, State};

/// No other recording can start meanwhile
const LONGEST_WAIT: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq, Serialize)]
pub struct Joined {
    title: String,
    folder_path: Option<String>,
    /// Where the added part begins, in seconds
    begins_at: f64,
}

/// `added` becomes the end of `meeting` and does not exist after that.
#[tauri::command]
pub async fn join_meetings<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, meeting: String, added: String) -> Result<Joined, String> {
    let _awake = super::awake::Awake::without_nap("Putting two recordings together");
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
    let pool = state.db_manager.pool();
    let joined = crate::voices::watched(&app, pool, join(pool, &meeting, &added)).await.map_err(|e| {
        log::error!("The recordings were not joined: {:#}", e);
        format!("{:#}", e)
    })?;
    crate::tasks::find::stop(&added);
    crate::tasks::changed(&app, Some(&meeting));
    Ok(joined)
}

async fn join(pool: &SqlitePool, meeting: &str, added: &str) -> Result<Joined> {
    if meeting == added {
        bail!("These are the same meeting");
    }
    let find = |id: String| async move {
        MeetingsRepository::get_meeting_metadata(pool, &id).await?.with_context(|| "The meeting does not exist any more".to_string())
    };
    let (old, new) = (find(meeting.to_string()).await?, find(added.to_string()).await?);
    // Sound that is still in parts would be missing in the meeting, and that of the new part would go to the Trash
    for folder in [&old.folder_path, &new.folder_path].into_iter().flatten().filter(|folder| !folder.is_empty()).map(PathBuf::from) {
        checkpoints::in_turn(move || checkpoints::settle(&folder, true)).await.map_err(|e| {
            log::error!("The parts of a recording were not joined: {:#}", e);
            anyhow!("The sound of one of the recordings is still in parts{}, so they stay two meetings", checkpoints::because(&e))
        })?;
    }
    let sound = |folder: &Option<String>| folder.as_ref().map(PathBuf::from).and_then(|folder| find_audio_file(&folder).ok());
    let (old_sound, new_sound) = (sound(&old.folder_path), sound(&new.folder_path));

    let end: Option<f64> = sqlx::query_scalar("SELECT MAX(audio_end_time) FROM transcripts WHERE meeting_id = ?").bind(meeting).fetch_one(pool).await?;
    let end = end.unwrap_or(0.0);
    let (offset, files) = match (old_sound, new_sound) {
        (Some(first), Some(second)) => {
            let files = tokio::task::spawn_blocking(move || Files::prepare(first, second, end)).await??;
            (files.begins_at, Some(files))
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
    // From the database, and not from both files: in those the speakers have other numbers, and maybe older names
    if let Err(e) = update_transcripts_json(pool, meeting).await {
        log::warn!("The text next to the sound was not joined: {}", e);
    }
    if let (Some(old), Some(new)) = (&old.folder_path, &new.folder_path) {
        if let Err(e) = join_notes(Path::new(old), Path::new(new), whole) {
            log::warn!("What is known about the sound was not joined: {}", e);
        }
        match checkpoints::move_ends(Path::new(new), Path::new(old)) {
            Ok(()) if !checkpoints::are_left(Path::new(new)) => put_away(Path::new(new)),
            result => log::warn!("The folder of the new part stays, because what is left of its end was not moved: {:?}", result),
        }
    }
    Ok(Joined { title: old.title, folder_path: old.folder_path, begins_at: offset })
}

/// The sound of the old recording, and both together
struct Files {
    old: PathBuf,
    /// Where the old one is until everything is done
    aside: PathBuf,
    joined: PathBuf,
    result: PathBuf,
    /// Where the new one begins, in seconds
    begins_at: f64,
    /// Seconds of both
    whole: f64,
}

impl Files {
    /// Writes both into a new file. Nothing else changes yet.
    fn prepare(first: PathBuf, second: PathBuf, end: f64) -> Result<Self> {
        let folder = first.parent().context("The recording has no folder")?.to_path_buf();
        let ffmpeg = find_ffmpeg_path().context("FFmpeg was not found")?;
        // The text can be longer than the sound: a power failure or a full disk has cost the sound its end, or, in a sound of
        // hours, the times of a second transcription go some seconds beyond the length in the file. The lines of both parts
        // must not mix, and each must stay where it is heard, so there is silence in between.
        let length = length(&ffmpeg, &first)?;
        let begins_at = length.max(end);
        let joined = folder.join(".joined.mp4");
        let has_tracks = [&first, &second].map(|file| tracks::are_in(file));
        // Written anew, because an imported file can have another format
        let output = quiet(&ffmpeg)
            .args(["-hide_banner", "-nostdin", "-y", "-i"])
            .arg(&first)
            .arg("-i")
            .arg(&second)
            .args(["-filter_complex", &filter(has_tracks, begins_at - length), "-map", "[mix]"])
            .args(if has_tracks.contains(&true) { &["-map", "[apart]"][..] } else { &[] })
            .args(["-c:a", "aac", "-b:a", "192k"])
            .args(if has_tracks.contains(&true) { &tracks::OPTIONS[..] } else { &[] })
            .args(["-movflags", "+faststart"])
            .arg(&joined)
            .output()?;
        if !output.status.success() {
            let _ = std::fs::remove_file(&joined);
            bail!("The sound could not be joined");
        }
        let lengths = self::length(&ffmpeg, &second).and_then(|added| Ok((added, self::length(&ffmpeg, &joined)?)));
        let whole = match lengths {
            Ok((added, whole)) if (whole - begins_at - added).abs() < 2.0 => whole,
            _ => {
                let _ = std::fs::remove_file(&joined);
                bail!("The joined sound has not the right length");
            }
        };
        let extension = first.extension().map(|extension| extension.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(Self { aside: folder.join(format!(".before-joining.{extension}")), result: folder.join("audio.mp4"), joined, old: first, begins_at, whole })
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

/// For FFmpeg: one file after the other. `has_tracks` tells which of them have the microphone and the system apart
/// in a second track, see `tracks`. If only one has, that track is silent as long as the other one lasts. After
/// the first one there are so many seconds of silence. It is not filled up to a length: that would hide that FFmpeg has not
/// read all of it, which does not count as a failure there. The length of the whole shows it, see `prepare`.
fn filter(has_tracks: [bool; 2], silence: f64) -> String {
    let silence = |file: usize| if file == 0 && silence > 0.0 { format!(",apad=pad_dur={silence:.6}") } else { String::new() };
    let mix = |file: usize| format!("[{file}:a:0]aresample=48000,aformat=channel_layouts=mono{}", silence(file));
    if has_tracks == [false; 2] {
        return format!("{}[a];{}[b];[a][b]concat=n=2:v=0:a=1[mix]", mix(0), mix(1));
    }
    let part = |file: usize| match has_tracks[file] {
        true => format!("{}[m{file}];[{file}:a:1]aresample=48000,aformat=channel_layouts=stereo{}[t{file}];", mix(file), silence(file)),
        false => format!("{},asplit[m{file}][n{file}];[n{file}]pan=stereo|c0=0*c0|c1=0*c0[t{file}];", mix(file)),
    };
    format!("{}{}[m0][t0][m1][t1]concat=n=2:v=0:a=2[mix][apart]", part(0), part(1))
}

/// Into the Trash. If that does not work, it stays where it is.
fn put_away(path: &Path) {
    // Tests must not fill the Trash of whoever runs them
    if cfg!(test) {
        return;
    }
    #[cfg(target_os = "macos")]
    if let Err(e) = super::recording_saver::move_to_trash(path) {
        log::warn!("{} stays where it is: {}", path.display(), e);
    }
    #[cfg(not(target_os = "macos"))]
    log::info!("{} is not needed any more", path.display());
}

/// Without a window on Windows
pub(super) fn quiet(ffmpeg: &Path) -> Command {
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
pub(super) fn length(ffmpeg: &Path, file: &Path) -> Result<f64> {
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
    // Speakers of the added part can get the numbers of those who have no line any more, but not their names
    for id in [meeting, added] {
        SpeakersRepository::drop_unused(&mut transaction, id).await?;
    }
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
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id) SELECT ?, ?, display_name, person_id FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?")
            .bind(meeting).bind(&new).bind(added).bind(key).execute(&mut *transaction).await?;
        AnswersRepository::move_to_meeting(&mut transaction, added, key, meeting, &new).await?;
        TasksRepository::move_key(&mut transaction, added, key, &new).await?;
    }
    VoicesRepository::move_to_meeting(&mut transaction, added, meeting).await?;
    TasksRepository::move_to_meeting(&mut transaction, added, meeting, offset).await?;
    crate::meeting_notes::join(&mut transaction, meeting, added, offset).await?;
    let moved = sqlx::query("UPDATE transcripts SET meeting_id = ?, audio_start_time = audio_start_time + ?, audio_end_time = audio_end_time + ? WHERE meeting_id = ?")
        .bind(meeting).bind(offset).bind(offset).bind(added).execute(&mut *transaction).await?;
    if moved.rows_affected() > 0 {
        SummaryProcessesRepository::mark_first_part_only(&mut transaction, meeting).await?;
    }
    crate::meeting_events::join(&mut transaction, meeting, added).await?;
    crate::meeting_program::join(&mut transaction, meeting, added).await?;
    for table in ["transcript_chunks", "summary_processes", "meeting_speakers"] {
        sqlx::query(&format!("DELETE FROM {table} WHERE meeting_id = ?")).bind(added).execute(&mut *transaction).await?;
    }
    sqlx::query("DELETE FROM meetings WHERE id = ?").bind(added).execute(&mut *transaction).await?;
    transaction.commit().await?;
    Ok(())
}

/// What is known about the sound, in the file next to it
fn join_notes(old: &Path, new: &Path, length: Option<f64>) -> Result<()> {
    let file = old.join("metadata.json");
    let Some(mut about) = std::fs::read(&file).ok().and_then(|text| serde_json::from_slice::<Value>(&text).ok()) else { return Ok(()) };
    if let Some(length) = length {
        about["duration_seconds"] = json!(length);
        about["audio_file"] = json!("audio.mp4");
    }
    if let (None, Some(program)) = (about.get("program"), crate::meeting_program::of_recording(new)) {
        about["program"] = json!(program);
    }
    let unfinished = old.join(".metadata.json.tmp");
    std::fs::write(&unfinished, serde_json::to_vec_pretty(&about)?)?;
    Ok(std::fs::rename(unfinished, file)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::speaker::{Seen, Who};
    use crate::database::repositories::voice::made_up;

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
        sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES ('person-a', 'Anna', '', ''), ('person-b', 'Boris', '', '')").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id) VALUES ('old', 'spk_0', 'Anna', 'person-a'), ('new', 'spk_1', 'Boris', 'person-b')")
            .execute(&pool).await.unwrap();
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
        sqlx::query("UPDATE meetings SET app_id = 'us.zoom.xos', app_name = 'Zoom' WHERE id = 'new'").execute(&pool).await.unwrap();
        // Without sound the end of the text counts
        let joined = join(&pool, "old", "new").await.unwrap();
        assert_eq!(joined, Joined { title: "Planning".into(), folder_path: None, begins_at: 6.0 });
        let line = |text: &str, start: f64, speaker: Option<&str>, name: Option<&str>| (text.to_string(), start, speaker.map(str::to_string), name.map(str::to_string));
        let expected = [
            line("One", 1.0, Some("spk_0"), Some("Anna")), line("Two", 5.0, Some("spk_1"), None), line("Three", 8.0, Some("spk_2"), None),
            line("Four", 10.0, Some("spk_3"), Some("Boris")), line("Five", 12.0, None, None),
        ];
        assert_eq!(lines(&pool).await, expected);
        // They are still the same people
        let people: Vec<(String, String)> = sqlx::query_as("SELECT speaker_key, person_id FROM meeting_speakers ORDER BY speaker_key").fetch_all(&pool).await.unwrap();
        assert_eq!(people, [("spk_0", "person-a"), ("spk_3", "person-b")].map(|(key, person)| (key.to_string(), person.to_string())));
        let left: Vec<(String, Option<String>)> = sqlx::query_as("SELECT id, app_name FROM meetings").fetch_all(&pool).await.unwrap();
        assert_eq!(left, [("old".to_string(), Some("Zoom".to_string()))]);
        assert!(join(&pool, "old", "new").await.is_err() && join(&pool, "old", "old").await.is_err());
        // Whoever still sees only the first part can name its speakers: nobody has another key
        let seen = Seen { meeting_id: "old", line_id: "a" };
        assert!(SpeakersRepository::name(&pool, seen, "spk_1", &Who::Name { name: "Carol".into() }).await.unwrap().is_some());
        // Not those of the part that was a meeting of its own
        let seen = Seen { meeting_id: "new", line_id: "c" };
        assert_eq!(SpeakersRepository::name(&pool, seen, "spk_1", &Who::Nobody).await.unwrap(), None);
    }

    #[tokio::test]
    async fn samples_and_answers_go_on_with_the_meeting() {
        let pool = database().await;
        // Two of Boris from one meeting are no reason to stop, and the first part has one of him too
        for (id, person, meeting) in [("a", "person-a", "old"), ("b", "person-b", "old"), ("c", "person-b", "new"), ("d", "person-b", "new")] {
            made_up::add_sample(&pool, id, person, meeting, 1).await;
        }
        // Nobody has a line as spk_2, spk_3 or spk_9, but the added part gets these numbers
        made_up::add_answers(&pool, &[
            "old spk_0 named person-a", "old spk_1 refused person-b", "old spk_3 ask person-a", "old spk_2 refused person-b",
            "new spk_0 refused person-b", "new spk_0 ask person-a", "new spk_1 named person-b user", "new spk_9 ask person-a",
        ]).await;
        join(&pool, "old", "new").await.unwrap();
        let expected = ["old spk_0 named person-a", "old spk_1 refused person-b", "old spk_2 ask person-a", "old spk_2 refused person-b", "old spk_3 named person-b user"];
        assert_eq!(made_up::answers(&pool).await, expected);
        let samples = VoicesRepository::of_person(&pool, "person-b").await.unwrap();
        assert_eq!(samples.len(), 3);
        assert!(samples.iter().all(|sample| sample.meeting_id.as_deref() == Some("old") && sample.title == "Planning"));
    }

    #[tokio::test]
    async fn tasks_go_on_with_the_meeting() {
        use crate::database::repositories::task::made_up::{owners, put_task};
        let pool = database().await;
        // Nobody has a line as spk_2, but the added part gets this number
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES ('old', 'spk_2', 'Carol')").execute(&pool).await.unwrap();
        for (id, meeting, key, said_at) in [("a", "old", "spk_0", 1.0), ("b", "old", "spk_2", 5.0), ("c", "new", "spk_0", 2.0), ("d", "new", "spk_1", 4.0)] {
            put_task(&pool, id, meeting, key).await;
            sqlx::query("UPDATE tasks SET said_at = ? WHERE id = ?").bind(said_at).bind(id).execute(&pool).await.unwrap();
            TasksRepository::search_ended(&mut *pool.acquire().await.unwrap(), meeting, Some(meeting)).await.unwrap();
        }
        // Six seconds later, as the text
        join(&pool, "old", "new").await.unwrap();
        assert_eq!(owners(&pool).await, ["a spk_0 Anna (person-a)", "b Carol", "c spk_2 Speaker 3", "d spk_3 Boris (person-b)"]);
        let mut connection = pool.acquire().await.unwrap();
        let tasks = TasksRepository::of_meeting(&mut connection, "old").await.unwrap();
        let places: Vec<_> = tasks.iter().map(|task| (task.id.as_str(), task.said_at, task.line_id.as_deref())).collect();
        assert_eq!(places, [("a", Some(1.0), Some("a")), ("b", Some(5.0), Some("b")), ("c", Some(8.0), Some("c")), ("d", Some(10.0), Some("d"))]);
        assert_eq!(sqlx::query_scalar::<_, String>("SELECT error FROM task_searches").fetch_all(&mut *connection).await.unwrap(), ["old"]);
    }

    #[tokio::test]
    async fn the_notes_lead_to_the_same_lines_after_joining() {
        let pool = database().await;
        sqlx::query("INSERT INTO meeting_notes (meeting_id, notes_markdown, created_at, updated_at) VALUES ('old', 'Two [00:05]', '', ''), ('new', 'Three [00:02]\nLater', '', '')")
            .execute(&pool).await.unwrap();
        join(&pool, "old", "new").await.unwrap();
        assert_eq!(crate::meeting_notes::read(&pool, "old").await.unwrap(), "Two [00:05]\n\nThree [00:08]\nLater");
        assert_eq!(lines(&pool).await[2].1, 8.0);

        // Also if the second part does not begin at a whole second
        let pool = database().await;
        sqlx::query("UPDATE transcripts SET audio_end_time = 6.8 WHERE id = 'b'").execute(&pool).await.unwrap();
        sqlx::query("UPDATE transcripts SET audio_start_time = 2.3 WHERE id = 'c'").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO meeting_notes (meeting_id, notes_markdown, created_at, updated_at) VALUES ('new', 'Three [00:02]', '', '')").execute(&pool).await.unwrap();
        join(&pool, "old", "new").await.unwrap();
        assert_eq!((crate::meeting_notes::read(&pool, "old").await.unwrap().as_str(), lines(&pool).await[2].1.floor()), ("Three [00:09]", 9.0));
    }

    /// A name of the first part whose speaker has no line any more, and the names in the whole meeting after it goes on
    async fn names_after_joining(pool: &SqlitePool, leftover: &str) -> Vec<(String, String)> {
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES ('old', ?, 'Carol')").bind(leftover).execute(pool).await.unwrap();
        join(pool, "old", "new").await.unwrap();
        sqlx::query_as("SELECT speaker_key, display_name FROM meeting_speakers WHERE meeting_id = 'old' ORDER BY speaker_key").fetch_all(pool).await.unwrap()
    }

    #[tokio::test]
    async fn a_name_without_a_line_does_not_stop_the_joining() {
        // Boris gets this number
        let names = names_after_joining(&database().await, "spk_3").await;
        assert_eq!(names, [("spk_0", "Anna"), ("spk_3", "Boris")].map(|(key, name)| (key.to_string(), name.to_string())));
    }

    #[tokio::test]
    async fn an_added_speaker_does_not_get_a_name_without_a_line() {
        // Somebody without a name gets this number
        let pool = database().await;
        let names = names_after_joining(&pool, "spk_2").await;
        assert_eq!(names, [("spk_0", "Anna"), ("spk_3", "Boris")].map(|(key, name)| (key.to_string(), name.to_string())));
        assert_eq!(lines(&pool).await[2].3, None);
    }

    #[tokio::test]
    async fn the_old_summary_is_kept_and_marked_as_that_of_the_first_part() {
        let pool = database().await;
        sqlx::query("INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result, metadata) VALUES ('old', 'completed', '', '', '{\"markdown\":\"Plan\"}', '{\"template_id\":\"retro\"}')")
            .execute(&pool).await.unwrap();
        join(&pool, "old", "new").await.unwrap();
        let (result, metadata): (String, String) = sqlx::query_as("SELECT result, metadata FROM summary_processes").fetch_one(&pool).await.unwrap();
        assert!(result == r#"{"markdown":"Plan"}"# && metadata.starts_with(r#"{"template_id":"retro","first_part_only":""#), "{metadata}");
    }

    #[tokio::test]
    async fn a_new_part_without_words_leaves_the_summary_complete() {
        let pool = database().await;
        sqlx::query("DELETE FROM transcripts WHERE meeting_id = 'new'").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result) VALUES ('old', 'completed', '', '', '{}')").execute(&pool).await.unwrap();
        join(&pool, "old", "new").await.unwrap();
        let metadata: Option<String> = sqlx::query_scalar("SELECT metadata FROM summary_processes").fetch_one(&pool).await.unwrap();
        assert_eq!(metadata, None);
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
        let files = Files::prepare(first.clone(), second.clone(), 2.0).unwrap();
        assert!((files.begins_at - 3.0).abs() < 0.1);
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
    fn a_call_keeps_both_sounds_when_it_goes_on() {
        use super::super::encode::{encode_single_audio, encode_with_tracks};
        use super::super::tracks::{are_in, made_up::*};
        /// The user, and then the others. Without tracks only the mix is saved.
        fn write(path: &Path, seconds: f64, has_tracks: bool) {
            let (microphone, system) = ([speech(seconds, 1), silence(seconds)].concat(), [silence(seconds), speech(seconds, 2)].concat());
            let mix = mix(&microphone, &system);
            if has_tracks {
                let all: Vec<f32> = (0..mix.len()).flat_map(|i| [mix[i], microphone[i], system[i]]).collect();
                encode_with_tracks(bytemuck::cast_slice(&all), RATE as u32, &path.to_path_buf()).unwrap();
            } else {
                encode_single_audio(bytemuck::cast_slice(&mix), RATE as u32, 1, &path.to_path_buf()).unwrap();
            }
        }
        for has_tracks in [[true, true], [false, true], [true, false], [false, false]] {
            let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let (first, second) = (old.path().join("audio.mp4"), new.path().join("audio.mp4"));
            // Not whole frames of the format
            write(&first, 3.0123, has_tracks[0]);
            write(&second, 4.0, has_tracks[1]);
            let files = Files::prepare(first, second, 0.0).unwrap();
            assert!((files.whole - 14.02).abs() < 0.1, "{}", files.whole);
            assert_eq!(are_in(&files.joined), has_tracks != [false, false]);
            if has_tracks == [false, false] {
                continue;
            }
            let [mix, microphone, system] = decoded(&files.joined);
            // One channel, so it is the mix and not the second track
            assert!((played(&files.joined).len() / 4).abs_diff(mix.len()) < RATE / 10);
            assert_eq!((microphone.len(), system.len()), (mix.len(), mix.len()));
            let part = |samples: &[f32], from: f64| samples[(from * RATE as f64) as usize..][..RATE * 2].to_vec();
            for (from, is_first, is_microphone) in [(0.6, true, true), (3.6, true, false), (7.5, false, true), (11.5, false, false)] {
                let sides = if is_microphone { [&microphone, &system] } else { [&system, &microphone] };
                assert!(loudness(&part(&mix, from)) > 0.05);
                assert!(loudness(&part(sides[1], from)) < 0.0001, "{has_tracks:?} {from}");
                if has_tracks[usize::from(!is_first)] {
                    let (samples, likeness) = delay(&part(&mix, from), &part(sides[0], from));
                    assert!(samples == 0 && likeness > 0.95, "{has_tracks:?} {from}: {samples} {likeness}");
                } else {
                    // What is not known is silent
                    assert!(loudness(&part(sides[0], from)) < 0.0001, "{has_tracks:?} {from}");
                }
            }
        }
    }

    #[tokio::test]
    async fn a_meeting_that_goes_on_is_as_old_as_its_first_part() {
        use super::super::retranscription::has_exact_times;
        // When the first part was saved, what is known about its text, and whether both parts have the times of the sound then
        let cases = [
            ("2026-12-20T09:00:00+00:00", r#"{"status": "completed"}"#, false),
            ("2026-12-20T09:00:00+00:00", r#"{"retranscribed_at": "2026-12-20T09:05:00Z"}"#, false),
            ("2026-12-20T09:00:00+00:00", r#"{"retranscribed_at": "2026-12-31T08:00:00Z"}"#, true),
            ("2026-12-31T09:00:00+00:00", r#"{"status": "completed"}"#, true),
        ];
        for (created, about, expected) in cases {
            let pool = database().await;
            let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            std::fs::write(old.path().join("metadata.json"), about).unwrap();
            // The new part has no folder in the database, because that would go to the Trash
            sqlx::query("UPDATE meetings SET created_at = iif(id = 'old', ?, '2026-12-31T10:00:00+00:00')").bind(created).execute(&pool).await.unwrap();
            join(&pool, "old", "new").await.unwrap();
            join_notes(old.path(), new.path(), Some(60.0)).unwrap();
            let whole = MeetingsRepository::get_meeting_metadata(&pool, "old").await.unwrap().unwrap();
            assert_eq!(has_exact_times(old.path(), whole.created_at.0), expected, "{created} {about}");
        }
    }

    #[tokio::test]
    async fn the_sound_of_both_parts_stays_at_the_times_of_their_lines() {
        use super::super::incremental_saver::IncrementalAudioSaver;
        use super::super::recording_state::{AudioChunk, DeviceType};
        use super::super::tracks::made_up::{decoded, delay, speech, RATE};
        /// As the recorder saves it: in parts of half a minute, each with some silence of the format around it
        async fn record(folder: &Path, sound: &[f32]) -> PathBuf {
            std::fs::create_dir(folder.join(".checkpoints")).unwrap();
            let mut saver = IncrementalAudioSaver::new(folder.to_path_buf(), RATE as u32).unwrap();
            for part in sound.chunks(RATE * 6 / 10) {
                let apart = Some(part.iter().flat_map(|sample| [*sample, *sample * 0.5]).collect());
                saver.add_chunk(AudioChunk { data: part.to_vec(), sample_rate: RATE as u32, timestamp: 0.0, chunk_id: 0, device_type: DeviceType::Microphone, source: None, apart }).unwrap();
            }
            saver.finalize().await.unwrap()
        }
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (one, two) = (speech(64.0, 1), speech(4.0, 2));
        let files = Files::prepare(record(old.path(), &one).await, record(new.path(), &two).await, 60.0).unwrap();
        let [whole, ..] = decoded(&files.joined);
        // Encoded twice, all of it is about 0.04 s late. Each border would add 1792 samples, if its silence counted.
        const LATE: usize = 2048;
        for (sound, begin, second) in [(&one, 0.0, 5.0), (&one, 0.0, 61.0), (&two, files.begins_at, 1.0)] {
            let part = |samples: &[f32], second: f64| samples[(second * RATE as f64) as usize..][..2 * RATE].to_vec();
            let (samples, likeness) = delay(&part(sound, second), &part(&whole[LATE..], begin + second));
            assert!(samples.abs() < 1000 && likeness > 0.95, "{begin} {second}: {samples} {likeness}");
        }
    }

    /// A power failure or a full disk has cost the first part the end of its sound, but not of its text
    #[test]
    fn silence_takes_the_place_of_a_lost_end() {
        use super::super::encode::{encode_single_audio, encode_with_tracks};
        use super::super::tracks::made_up::{decoded, delay, loudness, speech, RATE};
        const END: f64 = 12.345;
        // The format begins with some silence of its own
        const LATE: usize = 1024;
        for has_tracks in [[true, true], [false, true], [true, false], [false, false]] {
            let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let (first, second) = (old.path().join("audio.mp4"), new.path().join("audio.mp4"));
            let (one, two) = (speech(5.0, 1), speech(4.0, 2));
            for (path, sound, has_tracks) in [(&first, &one, has_tracks[0]), (&second, &two, has_tracks[1])] {
                if has_tracks {
                    let all: Vec<f32> = sound.iter().flat_map(|sample| [*sample, *sample, *sample * 0.5]).collect();
                    encode_with_tracks(bytemuck::cast_slice(&all), RATE as u32, path).unwrap();
                } else {
                    encode_single_audio(bytemuck::cast_slice(sound), RATE as u32, 1, path).unwrap();
                }
            }
            let files = Files::prepare(first, second, END).unwrap();
            assert_eq!(files.begins_at, END);
            assert!((files.whole - END - 4.0).abs() < 0.1, "{has_tracks:?}: {}", files.whole);
            let whole = match has_tracks {
                [false, false] => vec![crate::audio::decoder::decode_audio_file(&files.joined).unwrap().samples],
                _ => decoded(&files.joined).to_vec(),
            };
            assert!(whole.iter().all(|sound| sound.len() == whole[0].len()));
            let part = |samples: &[f32], from: f64| samples[(from * RATE as f64) as usize..][..RATE * 2].to_vec();
            for (sound, begin) in [(&one, 0.0), (&two, END)] {
                let (samples, likeness) = delay(&part(sound, 1.0), &part(&whole[0][LATE..], begin + 1.0));
                assert!(samples.abs() < 1000 && likeness > 0.95, "{has_tracks:?} {begin}: {samples} {likeness}");
            }
            assert!(whole.iter().all(|sound| loudness(&part(sound, 6.0)) < 0.0001 && loudness(&part(sound, 9.0)) < 0.0001), "{has_tracks:?}");
        }
    }

    #[tokio::test]
    async fn the_file_with_the_text_has_the_names_and_the_new_part() {
        let pool = database().await;
        let folder = tempfile::tempdir().unwrap();
        // The new part has no folder here, because that would go to the Trash
        sqlx::query("UPDATE meetings SET folder_path = ? WHERE id = 'old'").bind(folder.path().to_str()).execute(&pool).await.unwrap();
        let file = folder.path().join("transcripts.json");
        std::fs::write(&file, json!({"segments": [{"text": "One", "speaker": "Ana"}], "total_segments": 1}).to_string()).unwrap();
        join(&pool, "old", "new").await.unwrap();
        let text: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let lines: Vec<_> = text["segments"].as_array().unwrap().iter().map(|line| (line["text"].as_str().unwrap(), line["audio_start_time"].as_f64().unwrap(), line["speaker"].as_str())).collect();
        assert_eq!(lines, [("One", 1.0, Some("Anna")), ("Two", 5.0, Some("Speaker 2")), ("Three", 8.0, Some("Speaker 3")), ("Four", 10.0, Some("Boris")), ("Five", 12.0, None)]);
    }

    #[tokio::test]
    async fn sound_that_is_still_in_parts_is_never_left_out() {
        use super::super::checkpoints::{are_left, made_up::{damage, part, record}};
        // Which of both could not be put together at its end
        for in_parts in [[true, false], [false, true], [true, true]] {
            let pool = database().await;
            let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
            for ((id, folder), in_parts) in ["old", "new"].into_iter().zip(&folders).zip(in_parts) {
                sqlx::query("UPDATE meetings SET folder_path = ? WHERE id = ?").bind(folder.path().to_str()).bind(id).execute(&pool).await.unwrap();
                record(folder.path(), 3);
                if !in_parts {
                    checkpoints::settle(folder.path(), true).unwrap();
                }
            }
            let last = in_parts.iter().rposition(|in_parts| *in_parts).unwrap();
            let whole = damage(folders[last].path(), 1);
            let error = join(&pool, "old", "new").await.unwrap_err().to_string();
            assert_eq!(error, "The sound of one of the recordings is still in parts, so they stay two meetings");
            assert!(are_left(folders[last].path()));
            assert_eq!(lines(&pool).await.len(), 2);

            // There is room again
            std::fs::write(part(folders[last].path(), 1), whole).unwrap();
            let joined = join(&pool, "old", "new").await.unwrap();
            assert!((joined.begins_at - 9.0).abs() < 0.1, "{}", joined.begins_at);
            let sound = find_audio_file(folders[0].path()).unwrap();
            assert!((length(&find_ffmpeg_path().unwrap(), &sound).unwrap() - 18.0).abs() < 0.2);
            assert_eq!(lines(&pool).await.len(), 5);
        }
    }

    #[tokio::test]
    async fn what_is_left_of_an_end_does_not_go_to_the_trash() {
        use super::super::checkpoints::made_up::{damage, record};
        let pool = database().await;
        let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let ends = |folder: usize| ["end-of-the-sound.mp4", "end-of-the-sound 2.mp4"].map(|name| folders[folder].path().join(name).exists());
        for (id, folder) in ["old", "new"].into_iter().zip(&folders) {
            sqlx::query("UPDATE meetings SET folder_path = ? WHERE id = ?").bind(folder.path().to_str()).bind(id).execute(&pool).await.unwrap();
            record(folder.path(), 2);
            damage(folder.path(), 1);
        }
        join(&pool, "old", "new").await.unwrap();
        // Both are in the folder of the meeting, and the other folder can go
        assert_eq!([ends(0), ends(1)], [[true, true], [false, false]]);
        assert_eq!(find_audio_file(folders[0].path()).unwrap(), folders[0].path().join("audio.mp4"));
    }

    #[test]
    fn what_is_known_about_the_sound_is_joined() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for folder in [&old, &new] {
            std::fs::write(folder.path().join("metadata.json"), json!({"meeting_name": "Plan", "duration_seconds": 3.0, "audio_file": "audio.m4a"}).to_string()).unwrap();
        }
        join_notes(old.path(), new.path(), Some(5.0)).unwrap();
        let read = |name: &str| -> Value { serde_json::from_slice(&std::fs::read(old.path().join(name)).unwrap()).unwrap() };
        assert_eq!(read("metadata.json"), json!({"meeting_name": "Plan", "duration_seconds": 5.0, "audio_file": "audio.mp4"}));
        // The first program stays, also in meetings without sound
        for name in ["Zoom", "Slack"] {
            std::fs::write(new.path().join("metadata.json"), json!({"program": {"id": "x", "name": name}}).to_string()).unwrap();
            join_notes(old.path(), new.path(), None).unwrap();
            assert_eq!(read("metadata.json"), json!({"meeting_name": "Plan", "duration_seconds": 5.0, "audio_file": "audio.mp4", "program": {"id": "x", "name": "Zoom"}}));
        }
    }

    #[test]
    fn silence_does_not_hide_a_sound_that_is_not_read_to_its_end() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("audio.mp4"), dir.path().join("new.mp4"));
        tone(&first, 20, 48_000);
        tone(&second, 2, 48_000);
        let whole = std::fs::read(&first).unwrap();
        // It still says that it has 20 seconds
        std::fs::write(&first, &whole[..whole.len() / 2]).unwrap();
        for end in [0.0, 20.5, 40.0] {
            assert!(Files::prepare(first.clone(), second.clone(), end).is_err(), "{end}");
        }
        std::fs::write(&first, &whole).unwrap();
        assert!(Files::prepare(first, second, 40.0).is_ok());
    }

    #[test]
    fn a_damaged_file_changes_nothing() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (first, second) = (old.path().join("audio.mp4"), new.path().join("audio.mp4"));
        std::fs::write(&first, "x").unwrap();
        std::fs::write(&second, "x").unwrap();
        assert!(Files::prepare(first, second, 0.0).is_err());
        assert_eq!(std::fs::read_dir(old.path()).unwrap().count(), 1);
    }
}
