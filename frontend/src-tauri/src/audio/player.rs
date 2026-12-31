//! Plays the recordings of meetings in the window, and measures how loud they are for the wave of the player.
//!
//! The page knows a recording only by the ID of its meeting: `recording://localhost/<ID>`. No path comes from there, and
//! nothing but the sound of a meeting is given. A recording can have hundreds of MB, so an answer has at most `MOST`
//! bytes of it, see `part`.
//!
//! A file can have two tracks, see `tracks`. The web view of macOS plays the one that is enabled, which is the mix, and
//! the wave is that of the first track too.

use super::checkpoints;
use super::ffmpeg::find_ffmpeg_path;
use super::join::length;
use super::recording_commands::{self, Recording};
use super::retranscription::{find_audio_file, MeetingInUse};
use crate::database::repositories::meeting::MeetingsRepository;
use crate::state::AppState;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::UNIX_EPOCH;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{command, AppHandle, Emitter, Manager, Runtime, UriSchemeContext, UriSchemeResponder};

/// Also in `media-src` of tauri.conf.json, and in MeetingPlayer.tsx
pub const SCHEME: &str = "recording";
/// Half a minute of a recording, for a player that wants everything to the end. It asks for the next bytes itself.
const SOME: u64 = 1024 * 1024;
/// For a player that names the last byte. WebKit does not ask for the rest of such a part, and the recording does not load
/// at all then. The largest are the tables at the beginning of an MP4 file: 4 bytes for 1024 samples, 5.4 MB for eight hours.
const MOST: u64 = 16 * SOME;

async fn folder_of(pool: &SqlitePool, meeting_id: &str) -> Option<PathBuf> {
    let meeting = MeetingsRepository::get_meeting_metadata(pool, meeting_id).await.ok()??;
    Some(PathBuf::from(meeting.folder_path.filter(|folder| !folder.is_empty())?))
}

/// The recording of a meeting. Nothing if there is none, or if it is gone.
async fn recording(pool: &SqlitePool, meeting_id: &str) -> Option<PathBuf> {
    let folder = folder_of(pool, meeting_id).await?;
    tokio::task::spawn_blocking(move || find_audio_file(&folder).ok()).await.ok()?
}

/// If the sound of this meeting is still in parts, for example because the disk was full at the end of the recording, it
/// becomes one file now. Not if another task has the meeting, and not while something is recorded: that needs the room
/// itself, and can be the next part of this meeting. True if the end is missing in the new file.
async fn put_together(pool: &SqlitePool, meeting_id: &str, is_recording: impl Fn() -> bool + Send + 'static) -> bool {
    let Some(folder) = folder_of(pool, meeting_id).await else { return false };
    let place = folder.clone();
    // Most meetings do not wait for the sound of another one
    if !tokio::task::spawn_blocking(move || checkpoints::are_left(&place)).await.unwrap_or(false) {
        return false;
    }
    let id = meeting_id.to_string();
    let joined = checkpoints::in_turn(move || match MeetingInUse::take(&id) {
        Some(_meeting) if !is_recording() => checkpoints::settle(&folder, true),
        _ => Ok(false),
    });
    joined.await.inspect_err(|e| log::warn!("The sound of a meeting stays in parts: {:#}", e)).unwrap_or(false)
}

async fn recording_of<R: Runtime>(app: &AppHandle<R>, meeting_id: &str) -> Option<PathBuf> {
    recording(app.try_state::<AppState>()?.db_manager.pool(), meeting_id).await
}

/// https://docs.rs/tauri/latest/tauri/struct.Builder.html#method.register_asynchronous_uri_scheme_protocol
pub fn respond<R: Runtime>(context: UriSchemeContext<'_, R>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = context.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        let wish = request.headers().get(header::RANGE).and_then(|range| range.to_str().ok()).map(str::to_string);
        let answer = match recording_of(&app, request.uri().path().trim_start_matches('/')).await {
            Some(file) => tokio::task::spawn_blocking(move || answer(&file, wish.as_deref()).ok()).await.ok().flatten(),
            None => None,
        };
        responder.respond(answer.unwrap_or_else(|| empty(StatusCode::NOT_FOUND)));
    });
}

fn empty(status: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = status;
    response
}

/// A part of the file. What WebKit asks for comes from AVFoundation, see
/// https://github.com/WebKit/WebKit/blob/main/Source/WebCore/platform/graphics/avfoundation/objc/WebCoreAVFResourceLoader.mm
fn answer(file: &Path, wish: Option<&str>) -> Result<Response<Vec<u8>>> {
    let mut sound = std::fs::File::open(file)?;
    let size = sound.metadata()?.len();
    let Some((from, to)) = part(wish, size) else {
        let mut refusal = empty(StatusCode::RANGE_NOT_SATISFIABLE);
        refusal.headers_mut().insert(header::CONTENT_RANGE, format!("bytes */{size}").parse()?);
        return Ok(refusal);
    };
    let mut bytes = Vec::with_capacity((to - from + 1) as usize);
    sound.seek(SeekFrom::Start(from))?;
    sound.take(to - from + 1).read_to_end(&mut bytes)?;
    Ok(Response::builder()
        .status(StatusCode::PARTIAL_CONTENT)
        .header(header::CONTENT_TYPE, content_type(file))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_RANGE, format!("bytes {from}-{to}/{size}"))
        .header(header::CONTENT_LENGTH, bytes.len())
        // A meeting that is continued has another sound under the same address
        .header(header::CACHE_CONTROL, "no-store")
        .body(bytes)?)
}

/// The first and the last byte that are sent.
/// https://www.rfc-editor.org/rfc/rfc9110#name-range-requests
fn part(wish: Option<&str>, size: u64) -> Option<(u64, u64)> {
    let last = size.checked_sub(1)?;
    let Some(wish) = wish else {
        // WebKit reads .webm in one go, and would take the beginning for the whole recording
        return (size <= MOST).then_some((0, last));
    };
    let (from, to, most) = match wish.strip_prefix("bytes=")?.split_once('-')? {
        ("", count) => (size.saturating_sub(count.parse().ok()?), last, MOST),
        (from, "") => (from.parse().ok()?, last, SOME),
        (from, to) => (from.parse().ok()?, to.parse::<u64>().ok()?.min(last), MOST),
    };
    (from <= to).then(|| (from, to.min(from.saturating_add(most - 1))))
}

/// Of `AUDIO_EXTENSIONS`
fn content_type(file: &Path) -> &'static str {
    let extension = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match extension.as_str() {
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "aac" => "audio/aac",
        "aiff" | "aif" => "audio/aiff",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "wma" => "audio/x-ms-wma",
        _ => "audio/mp4",
    }
}

/// Beside the recording. Without it the wave is only made again.
const WAVE_FILE: &str = ".wave.json";
/// More than any wave has lines
const PARTS: usize = 480;
/// Enough to tell how loud speech is, and quickly made
const RATE: usize = 8000;
/// Samples that are measured at once, a tenth of a second
const STEP: usize = RATE / 10;

/// Tells one recording from the next: a meeting that is continued gets another file with the same name
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Mark {
    name: String,
    size: u64,
    /// Milliseconds since 1970
    changed: u64,
}

impl Mark {
    fn of(file: &Path) -> Option<Self> {
        let about = std::fs::metadata(file).ok()?;
        let changed = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
        Some(Self { name: file.file_name()?.to_string_lossy().into_owned(), size: about.len(), changed })
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Wave {
    mark: Mark,
    seconds: f64,
    /// Mean square of the samples in each of up to `PARTS` equal parts
    power: Vec<f32>,
}

impl Wave {
    /// Nothing if the recording is another one now
    fn kept(file: &Path) -> Option<Self> {
        let wave: Self = serde_json::from_slice(&std::fs::read(file.with_file_name(WAVE_FILE)).ok()?).ok()?;
        (Some(&wave.mark) == Mark::of(file).as_ref()).then_some(wave)
    }

    fn keep(&self, file: &Path) -> Result<()> {
        let new = file.with_file_name(format!("{WAVE_FILE}.tmp"));
        std::fs::write(&new, serde_json::to_vec(self)?)?;
        Ok(std::fs::rename(new, file.with_file_name(WAVE_FILE))?)
    }

    fn of(file: &Path) -> Result<Self> {
        if let Some(wave) = Self::kept(file) {
            return Ok(wave);
        }
        let wave = Self::measure(file)?;
        // For example on a disk that cannot be written to. The error has no path, which would have the title of the meeting.
        if let Err(e) = wave.keep(file) {
            log::warn!("The wave of a recording is not kept: {}", e);
        }
        Ok(wave)
    }

    /// Listens to the whole file, but has only a moment of it in the memory
    fn measure(file: &Path) -> Result<Self> {
        // Before, so that a file that changes meanwhile is measured again
        let mark = Mark::of(file).context("The recording is gone")?;
        let mut ffmpeg = unhurried(&find_ffmpeg_path().context("FFmpeg was not found")?)
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(file)
            .args(["-map", "0:a:0", "-ac", "1", "-ar", &RATE.to_string(), "-f", "s16le", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut sound = BufReader::with_capacity(1 << 16, ffmpeg.stdout.take().context("FFmpeg gives no sound")?);
        let (mut power, mut samples, mut step) = (Vec::new(), 0, Vec::with_capacity(STEP * 2));
        while sound.by_ref().take(STEP as u64 * 2).read_to_end(&mut step)? > 0 {
            let squares = step.chunks_exact(2).map(|s| (i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0).powi(2));
            samples += squares.len();
            power.push(squares.sum::<f32>() / STEP as f32);
            step.clear();
        }
        if !ffmpeg.wait()?.success() || samples == 0 {
            bail!("The sound could not be read");
        }
        let parts = power.len().min(PARTS);
        Ok(Self { mark, seconds: samples as f64 / RATE as f64, power: fit(&power, parts) })
    }

    /// The height of each line, 0 to 1
    fn peaks(&self, bars: usize) -> Vec<f32> {
        let levels: Vec<f32> = fit(&self.power, bars).into_iter().map(f32::sqrt).collect();
        // The noise of a silent recording is no wave
        let loudest = levels.iter().copied().fold(0.001, f32::max);
        levels.into_iter().map(|level| level / loudest).collect()
    }
}

/// So many equal parts, each with the mean of the values in it
fn fit(values: &[f32], parts: usize) -> Vec<f32> {
    (0..parts)
        .map(|part| {
            let from = part * values.len() / parts;
            let within = &values[from..((part + 1) * values.len() / parts).max(from + 1)];
            within.iter().sum::<f32>() / within.len() as f32
        })
        .collect()
}

/// FFmpeg after everything else that the computer has to do, also after a recording
fn unhurried(ffmpeg: &Path) -> Command {
    #[cfg(unix)]
    {
        let mut command = Command::new("nice");
        command.args(["-n", "10"]).arg(ffmpeg);
        command
    }
    #[cfg(not(unix))]
    super::join::quiet(ffmpeg)
}

/// The length in seconds, or nothing if there is no recording that could be played. The page of a meeting asks for it when it
/// opens. Sound that is still in parts is put together first, and the page waits for it without its player.
#[command]
pub async fn find_meeting_sound<R: Runtime>(app: AppHandle<R>, meeting_id: String) -> Option<f64> {
    let is_recording = || recording_commands::recording() != Recording::None;
    if put_together(app.try_state::<AppState>()?.db_manager.pool(), &meeting_id, is_recording).await && !is_recording() {
        // In the place of the message that the sound could not be put together, if that is still there
        let _ = app.emit("recording-storage-problem", checkpoints::without_end(&checkpoints::CutOff.into()));
    }
    let file = recording_of(&app, &meeting_id).await?;
    tokio::task::spawn_blocking(move || seconds(&file)).await.ok()?
}

fn seconds(file: &Path) -> Option<f64> {
    if let Some(wave) = Wave::kept(file) {
        return Some(wave.seconds);
    }
    // Some files do not say it
    let told = find_ffmpeg_path().and_then(|ffmpeg| length(&ffmpeg, file).ok());
    told.or_else(|| Wave::of(file).ok().map(|wave| wave.seconds)).filter(|seconds| *seconds > 0.0)
}

/// How loud each part of the recording is, 0 to 1. The first time this takes some seconds for a long one.
#[command]
pub async fn get_meeting_peaks<R: Runtime>(app: AppHandle<R>, meeting_id: String, bars: usize) -> Result<Vec<f32>, String> {
    /// A look at several meetings in a row must not start as many processes
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let file = recording_of(&app, &meeting_id).await.ok_or("This meeting has no recording.")?;
    let _one = ONE.lock().await;
    let wave = tokio::task::spawn_blocking(move || Wave::of(&file)).await.map_err(|e| e.to_string())?;
    wave.map(|wave| wave.peaks(bars.clamp(1, PARTS))).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::encode::{encode_single_audio, encode_with_tracks};
    use super::super::tracks::made_up::{silence, speech, RATE as FULL_RATE};
    use super::*;

    fn write(path: &Path, samples: &[f32]) {
        let _ = std::fs::remove_file(path);
        encode_single_audio(bytemuck::cast_slice(samples), FULL_RATE as u32, 1, &path.to_path_buf()).unwrap();
    }

    #[test]
    fn a_wish_gets_its_part_and_never_much_at_once() {
        let size = MOST + 3 * SOME;
        let last = size - 1;
        let end = |from: u64| (Some(format!("bytes={from}-")), (from, (from + SOME - 1).min(last)));
        let both = |from: u64, to: u64, sent: u64| (Some(format!("bytes={from}-{to}")), (from, sent));
        for (wish, sent) in [
            end(0), end(5), end(last - 7), end(last), (Some("bytes=-4".to_string()), (last - 3, last)),
            // Whole, or a recording of two hours would not load
            both(0, 1, 1), both(631, 1_350_634, 1_350_634), both(895, 5_400_942, 5_400_942), both(9, MOST + 8, MOST + 8),
            both(9, MOST + 9, MOST + 8), both(last - 2, u64::MAX, last),
        ] {
            assert_eq!(part(wish.as_deref(), size), Some(sent), "{wish:?}");
        }
        assert_eq!(part(Some("bytes=-99"), 10), Some((0, 9)));
        for wish in [format!("bytes={size}-").as_str(), "bytes=5-4", "bytes=-0", "bytes=0-1,4-5", "bytes=a-", "items=0-1", "", "bytes=-", "bytes=18446744073709551615-"] {
            assert_eq!(part(Some(wish), size), None, "{wish}");
        }
        assert_eq!(part(Some("bytes=0-1"), 0), None);
        // Everything or nothing
        assert_eq!([0, 1, MOST, MOST + 1].map(|size| part(None, size)), [None, Some((0, 0)), Some((0, MOST - 1)), None]);
    }

    #[test]
    fn the_answers_together_are_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("audio.mp4");
        let bytes: Vec<u8> = (0..2 * SOME + 77).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &bytes).unwrap();
        let header = |answer: &Response<Vec<u8>>, name| answer.headers().get(name).map(|value| value.to_str().unwrap().to_string());
        let mut got = Vec::new();
        while got.len() < bytes.len() {
            let answer = answer(&file, Some(&format!("bytes={}-", got.len()))).unwrap();
            assert_eq!(answer.status(), StatusCode::PARTIAL_CONTENT);
            assert_eq!(header(&answer, header::CONTENT_TYPE).unwrap(), "audio/mp4");
            assert_eq!(header(&answer, header::CONTENT_LENGTH).unwrap(), answer.body().len().to_string());
            let range = format!("bytes {}-{}/{}", got.len(), got.len() + answer.body().len() - 1, bytes.len());
            assert_eq!(header(&answer, header::CONTENT_RANGE).unwrap(), range);
            got.extend_from_slice(answer.body());
        }
        assert!(got == bytes);
        let refusal = answer(&file, Some("bytes=9999999-")).unwrap();
        assert_eq!((refusal.status(), refusal.body().len()), (StatusCode::RANGE_NOT_SATISFIABLE, 0));
        assert_eq!(header(&refusal, header::CONTENT_RANGE).unwrap(), format!("bytes */{}", bytes.len()));
        assert!(answer(&dir.path().join("gone.mp4"), None).is_err());
    }

    #[tokio::test]
    async fn only_the_id_of_a_meeting_leads_to_a_sound() {
        let dir = tempfile::tempdir().unwrap();
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let folder = dir.path().to_string_lossy().into_owned();
        for (id, folder) in [("meeting-1", Some(folder.as_str())), ("meeting-2", None), ("meeting-3", Some("")), ("meeting-4", Some("/nowhere"))] {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES (?, 'One', ?, ?, ?)")
                .bind(id).bind(chrono::Utc::now()).bind(chrono::Utc::now()).bind(folder).execute(&pool).await.unwrap();
        }
        // The folder is there, but the sound is gone
        assert_eq!(recording(&pool, "meeting-1").await, None);
        let file = dir.path().join("audio.mp4");
        std::fs::write(&file, "sound").unwrap();
        assert_eq!(recording(&pool, "meeting-1").await, Some(file.clone()));
        for id in ["meeting-2", "meeting-3", "meeting-4", "meeting-5", "", "..", &file.to_string_lossy(), &folder, "meeting-1/audio.mp4"] {
            assert_eq!(recording(&pool, id).await, None, "{id}");
        }
    }

    #[tokio::test]
    async fn an_opened_meeting_gets_its_sound_out_of_the_parts() {
        use super::super::checkpoints::{are_left, made_up::{damage, part, record}};
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES ('parts-1', 'One', ?, ?, ?)")
            .bind(chrono::Utc::now()).bind(chrono::Utc::now()).bind(folder.to_str()).execute(&pool).await.unwrap();
        // Without parts there is nothing to do, also without a folder or a meeting
        for id in ["parts-1", "parts-2"] {
            put_together(&pool, id, || false).await;
        }
        record(folder, 2);
        // What an older version has left on a full disk is no recording
        std::fs::write(folder.join("audio.mp4"), "x").unwrap();
        assert_eq!(recording(&pool, "parts-1").await, None);

        put_together(&pool, "parts-1", || true).await;
        assert!(are_left(folder) && recording(&pool, "parts-1").await.is_none());
        let transcription = MeetingInUse::take("parts-1").unwrap();
        put_together(&pool, "parts-1", || false).await;
        assert!(are_left(folder) && recording(&pool, "parts-1").await.is_none());
        drop(transcription);
        let whole = damage(folder, 0);
        put_together(&pool, "parts-1", || false).await;
        assert!(are_left(folder) && recording(&pool, "parts-1").await.is_none());

        std::fs::write(part(folder, 0), whole).unwrap();
        // Also if two pages ask at once
        tokio::join!(put_together(&pool, "parts-1", || false), put_together(&pool, "parts-1", || false));
        assert!(!are_left(folder));
        let file = recording(&pool, "parts-1").await.unwrap();
        assert!((seconds(&file).unwrap() - 6.0).abs() < 0.1);
        // The end was cut off by a power failure
        std::fs::remove_file(&file).unwrap();
        record(folder, 2);
        damage(folder, 1);
        assert!(put_together(&pool, "parts-1", || false).await && !are_left(folder));
        assert!((seconds(&file).unwrap() - 3.0).abs() < 0.1);
        assert!(!put_together(&pool, "parts-1", || false).await);
        // Nobody has the meeting any more
        assert!(MeetingInUse::take("parts-1").is_some());
    }

    #[test]
    fn the_wave_is_that_of_the_mix() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("audio.mp4");
        // Quiet, loud, silent. The second track has something else, which nobody hears.
        let mix: Vec<f32> = [speech(4.0, 1).iter().map(|s| s * 0.2).collect(), speech(4.0, 1), silence(4.0)].concat();
        let other = [silence(8.0), speech(4.0, 2)].concat();
        let all: Vec<f32> = mix.iter().zip(&other).flat_map(|(mix, other)| [*mix, *other, *other]).collect();
        encode_with_tracks(bytemuck::cast_slice(&all), FULL_RATE as u32, &file).unwrap();
        let wave = Wave::of(&file).unwrap();
        assert!((wave.seconds - 12.0).abs() < 0.1, "{}", wave.seconds);
        let peaks = wave.peaks(3);
        assert_eq!(peaks[1], 1.0);
        assert!((peaks[0] - 0.2).abs() < 0.03 && peaks[2] < 0.03, "{peaks:?}");
        // Also more lines than there are parts
        for bars in [1, 56, PARTS] {
            let peaks = wave.peaks(bars);
            assert_eq!(peaks.len(), bars);
            assert!(peaks.iter().all(|peak| (0.0..=1.0).contains(peak)) && peaks.contains(&1.0));
        }
        assert!((seconds(&file).unwrap() - 12.0).abs() < 0.1);
    }

    #[test]
    fn a_wave_is_kept_until_the_recording_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("audio.mp4");
        write(&file, &speech(2.0, 1));
        assert_eq!(Wave::kept(&file), None);
        let first = Wave::of(&file).unwrap();
        assert_eq!(Wave::kept(&file).as_ref(), Some(&first));
        // What is kept is used, and the sound is not listened to again
        let kept = Wave { seconds: 99.0, ..first };
        kept.keep(&file).unwrap();
        assert_eq!((Wave::of(&file).unwrap().seconds, seconds(&file)), (99.0, Some(99.0)));
        // As after another part of the meeting
        write(&file, &speech(5.0, 1));
        assert_eq!(Wave::kept(&file), None);
        assert!((Wave::of(&file).unwrap().seconds - 5.0).abs() < 0.1);
        assert!(Wave::kept(&file).is_some());
        // A damaged one does no harm
        std::fs::write(dir.path().join(WAVE_FILE), "{").unwrap();
        assert!((Wave::of(&file).unwrap().seconds - 5.0).abs() < 0.1);
        let mut names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, [WAVE_FILE, "audio.mp4"]);
    }

    #[test]
    fn what_is_no_sound_has_no_wave_and_no_length() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("audio.mp4");
        std::fs::write(&file, "no sound").unwrap();
        assert!(Wave::of(&file).is_err());
        assert_eq!(seconds(&file), None);
        assert_eq!(seconds(&dir.path().join("gone.mp4")), None);
        assert!(!dir.path().join(WAVE_FILE).exists());
    }

    #[test]
    fn a_silent_recording_has_a_flat_wave() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("audio.mp4");
        write(&file, &silence(1.0));
        assert!(Wave::of(&file).unwrap().peaks(56).iter().all(|peak| *peak < 0.1));
    }

    #[test]
    fn every_format_of_a_recording_has_its_type() {
        use super::super::constants::AUDIO_EXTENSIONS;
        for extension in AUDIO_EXTENSIONS {
            let kind = content_type(&PathBuf::from(format!("audio.{}", extension.to_uppercase())));
            assert_eq!(kind == "audio/mp4", ["mp4", "m4a", "m4b"].contains(extension), "{extension}");
        }
    }
}
