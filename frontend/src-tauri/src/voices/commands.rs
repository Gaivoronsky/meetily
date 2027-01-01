//! Commands for the samples of voices: the user saves, hears and deletes them.
//!
//! A voice takes up to half a minute. Nothing is locked meanwhile, and no connection of the pool is in use: the user can
//! correct, continue or delete anything. So the transaction that saves the sample looks again, and a late result is thrown
//! away.

use super::fingerprint::{areas, model, voice_in, Ears, Models, NoVoice, Until, Voice, LEAST_SPEECH};
use super::{data_dir, erased, files, watched, Gone};
use crate::audio::recording_commands::{recording, Recording};
use crate::audio::retranscription::{find_audio_file, has_exact_times, is_in_use, lines_before};
use crate::audio::speaker_sound::{why_no_sound, MeetingSound, NO_RECORDING};
use crate::claude::meetings::parse_time;
use crate::database::repositories::meeting::MeetingsRepository;
use crate::database::repositories::person::PeopleRepository;
use crate::database::repositories::speaker::{MeetingSpeaker, Reply, Seen, SpeakersRepository};
use crate::database::repositories::voice::{AnswersRepository, KnownVoice, NewVoice, Sample, VoiceAnswer, VoicesRepository};
use crate::diarization::commands::{updated_speakers, DOES_NOT_FIT};
use crate::diarization::{models, Cancelled, Turn};
use crate::people::explain;
use crate::state::AppState;
use anyhow::anyhow;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::SqlitePool;
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{command, AppHandle, Runtime, State};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

const OLD_TIMES: &str = "The times in this transcript are from an older version of Tandem. Use Identify speakers... for this meeting, then its voices can be remembered.";
const SEVERAL_VOICES: &str = "There seems to be more than one voice here, so Tandem has not remembered it.";
const IS_RECORDED: &str = "Not while something is recorded.";
const IS_TRANSCRIBED: &str = "This meeting is being transcribed. Try again when it is done.";
const HAS_CHANGED: &str = "Something was changed meanwhile, so the voice was not remembered.";
const UNREADABLE: &str = "The recording of this meeting cannot be read.";
const FAILED: &str = "Something went wrong. Try again.";
const NO_SOUND: &str = "The sound of this sample is not there any more.";
const NO_SAMPLE: &str = "There is no such sample.";

fn too_little(name: &str) -> String {
    format!("There is too little speech of {name} in this meeting: at least {LEAST_SPEECH} seconds are needed.")
}

/// A meeting that can give a sample of a person. Whether its sound is good enough is known only after a click.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeetingForVoice {
    pub id: String,
    pub title: String,
    /// RFC 3339 in local time, or `None` if the database has no readable date
    pub started: Option<String>,
}

/// What `remember` needs of the rest of the app. Tests make it up.
trait Surroundings: Send + Sync + 'static {
    fn is_recording(&self) -> bool;
    fn is_in_use(&self, meeting_id: &str) -> bool;
    /// Downloads the models if they are missing. Ends if nobody waits for it any more.
    fn prepare(&self) -> impl Future<Output = anyhow::Result<()>> + Send;
    /// Reads the models, and blocks. The error is for the user.
    fn ears(&self) -> anyhow::Result<impl Ears>;
    /// See `watched`
    fn watch<T: Send>(&self, pool: &SqlitePool, change: impl Future<Output = T> + Send) -> impl Future<Output = T> + Send;
}

/// What all commands share
struct Desk {
    /// One voice at a time: the sound of an hour has hundreds of MB
    turn: Mutex<()>,
    /// How often all voices were deleted
    erasures: AtomicU64,
}

impl Desk {
    const fn new() -> Self {
        Self { turn: Mutex::const_new(()), erasures: AtomicU64::new(0) }
    }
}

/// Whether this is the first voice of all. The error is the reason why nothing was saved, for the user.
async fn remember(pool: &SqlitePool, data_dir: &Path, desk: &Desk, app: impl Surroundings, meeting_id: &str, person_id: &str) -> Result<bool, String> {
    // First of all: whoever deletes all voices means also this one, from the click on
    let erasures = desk.erasures.load(Ordering::SeqCst);
    let _turn = desk.turn.lock().await;
    if app.is_recording() {
        return Err(IS_RECORDED.to_string());
    }
    if app.is_in_use(meeting_id) {
        return Err(IS_TRANSCRIBED.to_string());
    }

    // Before the lines of everybody: if something changes in between, these are other ones at the end
    let own = SpeakersRepository::given_lines(pool, meeting_id, person_id).await.map_err(failed)?;
    let lines = lines_before(pool, meeting_id, 0.0).await.map_err(failed)?;
    let keys = own.iter().map(|(_, key)| key.as_str()).collect();
    let (lines, key) = as_one(lines, &keys).ok_or(HAS_CHANGED)?;
    let meeting = MeetingsRepository::get_meeting_metadata(pool, meeting_id).await.map_err(failed)?;
    let created = meeting.as_ref().map(|meeting| meeting.created_at.0).unwrap_or_default();
    let folder = meeting.and_then(|meeting| meeting.folder_path).filter(|folder| !folder.is_empty());
    let folder = PathBuf::from(folder.ok_or(NO_RECORDING)?);
    let place = folder.clone();
    if let Some(reason) = tokio::task::spawn_blocking(move || why_not(&place, created)).await.map_err(failed)? {
        return Err(reason.to_string());
    }
    tokio::select! {
        ready = app.prepare() => ready.map_err(|e| e.to_string())?,
        _ = until_recorded(&app) => return Err(IS_RECORDED.to_string()),
    }

    let app = Arc::new(app);
    let listener = app.clone();
    let voice = match tokio::task::spawn_blocking(move || listen(&*listener, &folder, lines, &key)).await.map_err(failed)? {
        Ok(Ok(voice)) => voice,
        Ok(Err(NoVoice::SeveralVoices)) => return Err(SEVERAL_VOICES.to_string()),
        Ok(Err(NoVoice::TooLittle)) => {
            let name = PeopleRepository::name_of(pool, person_id).await.map_err(failed)?;
            return Err(name.map_or(HAS_CHANGED.to_string(), |name| too_little(&name)));
        }
        Err(e) if e.is::<Cancelled>() => return Err(IS_RECORDED.to_string()),
        Err(e) => return Err(e.to_string()),
    };

    let id = files::new_id();
    let Voice { fingerprint, clip } = voice;
    let (dir, name) = (data_dir.to_path_buf(), id.clone());
    tokio::task::spawn_blocking(move || files::save(&dir, &name, &clip)).await.map_err(failed)?.map_err(failed)?;
    let voice = NewVoice { id: &id, person_id, meeting_id, fingerprint: &fingerprint, model: &model() };
    let is_current = || desk.erasures.load(Ordering::SeqCst) == erasures;
    // Only this: what others change during the half minute before has an event of its own
    let saved = app.watch(pool, save(pool, &voice, &own, is_current)).await;
    let (gone, answer) = match saved {
        Ok(Some((is_first, gone))) => (gone, Ok(is_first)),
        Ok(None) => (Gone(vec![id]), Err(HAS_CHANGED.to_string())),
        Err(e) => (Gone(vec![id]), Err(failed(e))),
    };
    erased(pool, data_dir, gone).await;
    answer
}

/// For the log, which gets no names and no paths. Gives what the user reads.
fn failed(error: impl std::fmt::Display) -> String {
    log::error!("A voice was not remembered: {}", error);
    FAILED.to_string()
}

/// All of these speakers as one, with the key of whoever of them speaks most. Nothing without a speaker.
fn as_one(mut lines: Vec<Turn>, keys: &BTreeSet<&str>) -> Option<(Vec<Turn>, String)> {
    let seconds = |key: &str| -> f64 { lines.iter().filter(|line| line.key == key).map(|line| line.end_s - line.start_s).sum() };
    let most = keys.iter().max_by(|a, b| seconds(a).total_cmp(&seconds(b)))?.to_string();
    lines.iter_mut().filter(|line| keys.contains(line.key.as_str())).for_each(|line| line.key.clone_from(&most));
    Some((lines, most))
}

/// What can be said before the sound is read. Blocks.
fn why_not(folder: &Path, created: DateTime<Utc>) -> Option<&'static str> {
    if find_audio_file(folder).is_err() {
        return Some(why_no_sound(folder));
    }
    (!has_exact_times(folder, created)).then_some(OLD_TIMES)
}

async fn until_recorded(app: &impl Surroundings) {
    while !app.is_recording() {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// The voice of the speaker with this key. Blocks for a long time. The error is for the user, or it is `Cancelled` because
/// something is recorded.
fn listen(app: &impl Surroundings, folder: &Path, lines: Vec<Turn>, key: &str) -> anyhow::Result<Result<Voice, NoVoice>> {
    let areas = areas(&lines, key);
    let in_words = |e: anyhow::Error, text: &'static str| {
        if e.is::<Cancelled>() {
            return e;
        }
        log::warn!("The voice of a speaker was not computed: {}", e);
        anyhow!(text)
    };
    let sound = MeetingSound::read(folder, lines, &|| app.is_recording());
    // The disk can go away at any time
    let sound = sound.map_err(|e| in_words(e, if find_audio_file(folder).is_ok() { UNREADABLE } else { why_no_sound(folder) }))?;
    let Some(sound) = sound.only_of(key) else { return Ok(Err(NoVoice::TooLittle)) };
    voice_in(&sound, &areas, &mut Until { ears: app.ears()?, is_over: || app.is_recording() }).map_err(|e| in_words(e, FAILED))
}

/// Whether it is the first of all, and the samples whose place it has taken. Nothing if this person has other lines by now
/// than those that were listened to, or if `is_current` says no.
async fn save(pool: &SqlitePool, voice: &NewVoice<'_>, heard: &[(String, String)], is_current: impl Fn() -> bool) -> Result<Option<(bool, Gone)>, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    // Changes nothing. A transaction that begins with reading fails if someone else writes before it does, and from here on
    // nobody else can change anything.
    sqlx::query("UPDATE people SET updated_at = updated_at WHERE id = ?").bind(voice.person_id).execute(&mut *transaction).await?;
    let lines = SpeakersRepository::given_lines(&mut *transaction, voice.meeting_id, voice.person_id).await?;
    let is_same = lines.iter().map(|(id, _)| id).eq(heard.iter().map(|(id, _)| id));
    if !is_same || !is_current() {
        return Ok(None);
    }
    let is_first = !VoicesRepository::any(&mut *transaction).await?;
    let gone = VoicesRepository::add(&mut transaction, voice).await?;
    transaction.commit().await?;
    Ok(Some((is_first, gone)))
}

async fn reply(pool: &SqlitePool, data_dir: &Path, seen: Seen<'_>, key: &str, person_id: &str, answer: Reply) -> Result<Vec<MeetingSpeaker>, String> {
    let gone = SpeakersRepository::answer(pool, seen, key, person_id, answer).await.map_err(|e| explain(e, "The answer could not be saved."))?;
    erased(pool, data_dir, gone.ok_or(DOES_NOT_FIT)?).await;
    updated_speakers(pool, seen.meeting_id).await
}

/// Like the meetings of a person: the newest first, and those without a date last
async fn meetings_for(pool: &SqlitePool, person_id: &str) -> Result<Vec<MeetingForVoice>, String> {
    let text = "The meetings could not be loaded.";
    let mut meetings = SpeakersRepository::without_sample(pool, person_id).await.map_err(|e| explain(e, text))?;
    // There can be hundreds, on a slow disk
    let with_sound = tokio::task::spawn_blocking(move || {
        meetings.retain(|(_, _, _, folder)| find_audio_file(Path::new(folder)).is_ok());
        meetings
    });
    let mut meetings = with_sound.await.map_err(|e| {
        log::error!("The recordings of meetings were not looked for: {}", e);
        text.to_string()
    })?;
    meetings.sort_by_cached_key(|(_, _, created_at, _)| Reverse(parse_time(created_at)));
    let meeting = |(id, title, created_at, _): (String, String, String, String)| MeetingForVoice { id, title, started: parse_time(&created_at).map(|time| time.to_rfc3339()) };
    Ok(meetings.into_iter().map(meeting).collect())
}

fn check_id(id: &str) -> Result<(), String> {
    if files::is_id(id) { Ok(()) } else { Err(NO_SAMPLE.to_string()) }
}

/// One that is gone already is no error.
async fn delete(pool: &SqlitePool, data_dir: &Path, id: &str) -> Result<(), String> {
    check_id(id)?;
    let gone = VoicesRepository::delete(pool, id).await.map_err(|e| explain(e, "The sample could not be deleted."))?;
    erased(pool, data_dir, gone).await;
    Ok(())
}

async fn delete_all(pool: &SqlitePool, data_dir: &Path, desk: &Desk) -> Result<(), String> {
    // First: a voice that is saved before this is in the database, and one that comes later is thrown away
    desk.erasures.fetch_add(1, Ordering::SeqCst);
    let gone = VoicesRepository::delete_all(pool).await.map_err(|e| explain(e, "The voices could not be deleted."))?;
    erased(pool, data_dir, gone).await;
    Ok(())
}

/// The `whole` clip or its beginning, as a WAV. Not during a recording: it would be in it, on the side of the others. Not
/// during a dictation either: that can have the sound of the computer too, and a company can get it.
async fn sound(data_dir: &Path, id: &str, whole: bool, is_recording: bool, is_dictating: bool) -> Result<Vec<u8>, String> {
    check_id(id)?;
    if is_recording || is_dictating {
        return Err(IS_RECORDED.to_string());
    }
    let (dir, id) = (data_dir.to_path_buf(), id.to_string());
    let read = tokio::task::spawn_blocking(move || if whole { files::whole(&dir, &id) } else { files::beginning(&dir, &id) }).await;
    read.ok().and_then(Result::ok).ok_or_else(|| NO_SOUND.to_string())
}

static DESK: Desk = Desk::new();

fn is_recording() -> bool {
    recording() != Recording::None
}

struct App<R: Runtime>(AppHandle<R>);

impl<R: Runtime> Surroundings for App<R> {
    fn is_recording(&self) -> bool {
        is_recording()
    }

    fn is_in_use(&self, meeting_id: &str) -> bool {
        is_in_use(meeting_id)
    }

    async fn prepare(&self) -> anyhow::Result<()> {
        let dir = models::directory()?;
        let stop = CancellationToken::new();
        // The download has to end by itself, so that it removes the part of a file that it has
        let _stop = stop.clone().drop_guard();
        tokio::spawn(async move { models::ensure_installed(&dir, &stop, |_| {}).await }).await?
    }

    fn ears(&self) -> anyhow::Result<impl Ears> {
        Models::load(&models::directory()?)
    }

    async fn watch<T: Send>(&self, pool: &SqlitePool, change: impl Future<Output = T> + Send) -> T {
        watched(&self.0, pool, change).await
    }
}

/// Saves a sample of this person from this meeting, of all speakers to whom the user has given this person. True if nobody
/// had a voice before.
#[command]
pub async fn remember_voice<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, meeting_id: String, person_id: String) -> Result<bool, String> {
    let _awake = crate::audio::awake::Awake::without_nap("Remembering a voice");
    let data_dir = data_dir(&app)?;
    remember(state.db_manager.pool(), &data_dir, &DESK, App(app), &meeting_id, &person_id).await
}

/// The samples of everybody, of each person the best one first
#[command]
pub async fn get_voices(state: State<'_, AppState>) -> Result<Vec<KnownVoice>, String> {
    VoicesRepository::list(state.db_manager.pool()).await.map_err(|e| explain(e, "The voices could not be loaded."))
}

/// Whom Tandem has named by the voice in a meeting, and about whom it asks. What the user has refused is there too, but the
/// page never shows it, see `Shown::Refused`.
#[command]
pub async fn get_voice_answers(state: State<'_, AppState>, meeting_id: String) -> Result<Vec<VoiceAnswer>, String> {
    AnswersRepository::of_meeting(state.db_manager.pool(), &meeting_id).await.map_err(|e| explain(e, "What Tandem knows about the voices could not be loaded."))
}

/// The user says whether Tandem is right. Gives the speakers as they are after it. `line_id`: some line that they see, see
/// `Seen`
#[command]
pub async fn answer_voice<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    meeting_id: String,
    line_id: String,
    speaker_key: String,
    person_id: String,
    answer: Reply,
) -> Result<Vec<MeetingSpeaker>, String> {
    let (pool, data_dir) = (state.db_manager.pool(), data_dir(&app)?);
    let seen = Seen { meeting_id: &meeting_id, line_id: &line_id };
    let speakers = watched(&app, pool, reply(pool, &data_dir, seen, &speaker_key, &person_id, answer)).await?;
    crate::tasks::changed(&app, Some(&meeting_id));
    Ok(speakers)
}

#[command]
pub async fn get_person_voices(state: State<'_, AppState>, id: String) -> Result<Vec<Sample>, String> {
    VoicesRepository::of_person(state.db_manager.pool(), &id).await.map_err(|e| explain(e, "The samples of this voice could not be loaded."))
}

#[command]
pub async fn get_meetings_for_voice(state: State<'_, AppState>, id: String) -> Result<Vec<MeetingForVoice>, String> {
    meetings_for(state.db_manager.pool(), &id).await
}

#[command]
pub async fn delete_voice<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, id: String) -> Result<(), String> {
    let (pool, data_dir) = (state.db_manager.pool(), data_dir(&app)?);
    watched(&app, pool, delete(pool, &data_dir, &id)).await
}

#[command]
pub async fn delete_all_voices<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>) -> Result<(), String> {
    let (pool, data_dir) = (state.db_manager.pool(), data_dir(&app)?);
    watched(&app, pool, delete_all(pool, &data_dir, &DESK)).await
}

/// A WAV with the `whole` sample or with its first 8 seconds
#[command]
pub async fn get_voice_sound<R: Runtime>(app: AppHandle<R>, id: String, whole: bool) -> Result<tauri::ipc::Response, String> {
    sound(&data_dir(&app)?, &id, whole, is_recording(), crate::dictation::is_listening()).await.map(tauri::ipc::Response::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::decoder::decode_audio_file;
    use crate::audio::encode::wav;
    use crate::database::manager::{DatabaseManager, MIGRATIONS};
    use crate::database::repositories::speaker::Who;
    use crate::database::repositories::voice::made_up::{add_answers, add_names, add_people, add_sample, answers, one, put_together, samples, say_who};
    use crate::diarization::assign::UNKNOWN;
    use crate::voices::fingerprint::{Fingerprint, NUMBERS};
    use crate::voices::{compared, promise, recognition};
    use futures_util::future::{BoxFuture, FutureExt};
    use std::ops::Range;
    use sqlx::ConnectOptions;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    const RATE: usize = 16_000;

    /// Seconds in which a speaker is one of the made-up people. Person 1 has the loudness 0.1, person 2 has 0.2 and so on.
    type Part<'a> = (&'a str, usize, f64);

    fn who_is_in(sound: &[f32]) -> usize {
        (sound[0] * 10.0).round() as usize
    }

    /// The data of the app, with Anna and Boris
    #[derive(Clone)]
    struct Place {
        /// It has only one connection, so nothing would go on if somebody kept it
        pool: SqlitePool,
        dir: Arc<tempfile::TempDir>,
        desk: Arc<Desk>,
    }

    impl Place {
        async fn new() -> Self {
            let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
            MIGRATIONS.run(&pool).await.unwrap();
            add_people(&pool, &["anna", "boris"]).await;
            Self { pool, dir: Arc::new(tempfile::tempdir().unwrap()), desk: Arc::new(Desk::new()) }
        }

        /// With the meeting `m` of these parts and names
        async fn with(parts: &[Part<'_>], names: &[(&str, &str)]) -> Self {
            let place = Self::new().await;
            place.add_meeting("m", parts, names).await;
            place
        }

        /// With `BOTH` and `NAMES`, and a connection for everybody who needs one
        async fn with_connections() -> Self {
            let mut place = Self::new().await;
            let file = place.dir.path().join("meeting_minutes.sqlite");
            let options = DatabaseManager::new(file.to_str().unwrap(), "").await.unwrap().pool().connect_options();
            place.pool = SqlitePool::connect_with(options.as_ref().clone().busy_timeout(Duration::from_secs(120))).await.unwrap();
            add_people(&place.pool, &["anna", "boris"]).await;
            place.add_meeting("m", &BOTH, &NAMES).await;
            place
        }

        /// What the user says to Tandem about spk_0 and Anna: who the speakers are after it
        async fn reply(&self, answer: Reply) -> Result<Vec<String>, String> {
            let speakers = reply(&self.pool, self.dir.path(), Seen { meeting_id: "m", line_id: "m-0" }, "spk_0", "anna", answer).await?;
            Ok(speakers.iter().map(MeetingSpeaker::label).collect())
        }

        fn folder(&self, meeting: &str) -> PathBuf {
            self.dir.path().join("recordings").join(meeting)
        }

        /// One line for each part, one after the other: "m-0", "m-1" and so on
        async fn add_meeting(&self, id: &str, parts: &[Part<'_>], names: &[(&str, &str)]) {
            let folder = self.folder(id);
            std::fs::create_dir_all(&folder).unwrap();
            let sound: Vec<f32> = parts.iter().flat_map(|(_, who, seconds)| vec![*who as f32 / 10.0; (seconds * RATE as f64) as usize]).collect();
            std::fs::write(folder.join("audio.wav"), wav(&sound)).unwrap();
            std::fs::write(folder.join("metadata.json"), r#"{"retranscribed_at": "2026-12-31T09:00:00Z"}"#).unwrap();
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES (?1, 'About ' || ?1, '2026-12-20T09:00:00+00:00', '2026-12-20T09:00:00+00:00', ?2)")
                .bind(id).bind(folder.to_str()).execute(&self.pool).await.unwrap();
            let mut start = 0.0;
            for (i, (key, _, seconds)) in parts.iter().enumerate() {
                sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, ?, 'text', '', ?, ?, ?, ?)")
                    .bind(format!("{id}-{i}")).bind(id).bind(start).bind(start + seconds).bind(seconds).bind(key).execute(&self.pool).await.unwrap();
                start += seconds;
            }
            add_names(&self.pool, id, names).await;
        }

        async fn change(&self, sql: &str) {
            sqlx::query(sql).execute(&self.pool).await.unwrap();
        }

        async fn name(&self, key: &str, who: Who) {
            let _ = say_who(&self.pool, "m", key, &who).await.unwrap();
        }

        async fn remember(&self, app: &MadeUp, meeting: &str) -> Result<bool, String> {
            remember(&self.pool, self.dir.path(), &self.desk, app.clone(), meeting, "anna").await
        }

        /// Of each sample the person, the meeting and who is heard. Every sample has a clip, and there are no others.
        async fn kept(&self) -> Vec<(String, String, Vec<usize>)> {
            let voices = VoicesRepository::list(&self.pool).await.unwrap();
            let heard = |id: &str| {
                let mut heard: Vec<usize> = decode_audio_file(&files::path(self.dir.path(), id).unwrap()).unwrap().samples.chunks(RATE / 10).map(who_is_in).collect();
                heard.dedup();
                heard
            };
            let kept: Vec<_> = voices.iter().map(|voice| (voice.person_id.clone(), voice.meeting_id.clone().unwrap_or_default(), heard(&voice.id))).collect();
            let clips = std::fs::read_dir(self.dir.path().join("voices")).map_or(0, |files| files.count());
            assert_eq!(clips, samples(&self.pool).await.len());
            assert_eq!(clips, kept.len());
            kept
        }
    }

    fn kept(all: &[(&str, &str, &[usize])]) -> Vec<(String, String, Vec<usize>)> {
        all.iter().map(|(person, meeting, heard)| (person.to_string(), meeting.to_string(), heard.to_vec())).collect()
    }

    #[derive(Clone, Copy, Default, PartialEq)]
    enum Download {
        #[default]
        Done,
        Failed,
        /// Something is recorded before it ends
        TooLate,
    }

    /// The rest of the app, and what it was asked
    #[derive(Clone, Default)]
    struct MadeUp {
        is_recording: Arc<AtomicBool>,
        is_in_use: bool,
        download: Download,
        has_no_models: bool,
        /// Happens when the sound was read, before the voice is computed
        meanwhile: Arc<std::sync::Mutex<Option<BoxFuture<'static, ()>>>>,
        /// A recording begins while this piece is listened to, from 1
        recorded_at: Option<usize>,
        models_were_read: Arc<AtomicBool>,
        pieces: Arc<AtomicUsize>,
        /// How often the pages were told
        told: Arc<AtomicUsize>,
    }

    impl MadeUp {
        fn meanwhile(change: impl Future<Output = ()> + Send + 'static) -> Self {
            Self { meanwhile: Arc::new(std::sync::Mutex::new(Some(change.boxed()))), ..Self::default() }
        }
    }

    impl Surroundings for MadeUp {
        fn is_recording(&self) -> bool {
            self.is_recording.load(Ordering::SeqCst)
        }

        fn is_in_use(&self, meeting_id: &str) -> bool {
            assert_eq!(meeting_id, "m");
            self.is_in_use
        }

        async fn prepare(&self) -> anyhow::Result<()> {
            match self.download {
                Download::Done => Ok(()),
                Download::Failed => Err(anyhow!("There is no internet.")),
                Download::TooLate => {
                    self.is_recording.store(true, Ordering::SeqCst);
                    std::future::pending().await
                }
            }
        }

        fn ears(&self) -> anyhow::Result<impl Ears> {
            self.models_were_read.store(true, Ordering::SeqCst);
            if let Some(change) = self.meanwhile.lock().unwrap().take() {
                tokio::runtime::Handle::current().block_on(change);
            }
            if self.has_no_models { Err(anyhow!("The models cannot be used.")) } else { Ok(MadeUpEars(self.clone())) }
        }

        async fn watch<T: Send>(&self, pool: &SqlitePool, change: impl Future<Output = T> + Send) -> T {
            let (result, is_changed) = compared(pool, change).await;
            self.told.fetch_add(is_changed.into(), Ordering::SeqCst);
            result
        }
    }

    /// Tells the made-up people apart
    struct MadeUpEars(MadeUp);

    impl Ears for MadeUpEars {
        fn alone(&mut self, sound: &[f32]) -> anyhow::Result<Vec<Range<usize>>> {
            Ok(vec![0..sound.len()])
        }

        fn embed(&mut self, sound: &[f32]) -> anyhow::Result<Vec<f32>> {
            let asked = self.0.pieces.fetch_add(1, Ordering::SeqCst) + 1;
            if self.0.recorded_at == Some(asked) {
                self.0.is_recording.store(true, Ordering::SeqCst);
            }
            Ok(match who_is_in(sound) {
                promise::SPEAKER => promise::voice(promise::SPEAKER).numbers,
                who => one(who).numbers,
            })
        }
    }

    const BOTH: [Part; 2] = [("spk_0", 1, 12.0), ("spk_1", 2, 12.0)];
    const NAMES: [(&str, &str); 2] = [("spk_0", "anna"), ("spk_1", "boris")];

    #[tokio::test]
    async fn a_meeting_gives_one_sample_of_a_person() {
        let place = Place::with(&BOTH, &NAMES).await;
        place.add_meeting("n", &[("spk_0", 3, 12.0)], &[("spk_0", "anna")]).await;
        let app = MadeUp::default();
        assert_eq!(place.remember(&app, "m").await, Ok(true));
        let first = VoicesRepository::ids(&place.pool).await.unwrap();
        // The next one is not the first voice any more, and neither is one that takes the place of the only one
        assert_eq!(place.remember(&app, "m").await, Ok(false));
        assert_eq!(place.kept().await, kept(&[("anna", "m", &[1])]));
        assert!(first.len() == 1 && VoicesRepository::ids(&place.pool).await.unwrap() != first);
        let other = remember(&place.pool, place.dir.path(), &place.desk, app.clone(), "m", "boris").await;
        assert_eq!(other, Ok(false));
        assert_eq!(place.kept().await, kept(&[("anna", "m", &[1]), ("boris", "m", &[2])]));

        // The fingerprint belongs to the model of now, and its seconds are those of the speech without that of others
        let all = VoicesRepository::all(&mut *place.pool.acquire().await.unwrap(), &model()).await.unwrap();
        let heard: Vec<_> = all.iter().map(|(person, voice)| (person.as_str(), voice.numbers.iter().position(|number| *number > 0.9), (voice.seconds * 10.0).round())).collect();
        assert_eq!(heard, [("anna", Some(1), 117.0), ("boris", Some(2), 117.0)]);
        assert_eq!(VoicesRepository::of_person(&place.pool, "anna").await.unwrap()[0].title, "About m");
    }

    #[tokio::test]
    async fn all_speakers_whom_the_user_has_named_so_are_heard() {
        // Each of them has too little, and they talk to each other
        let parts = [("spk_0", 1, 6.0), ("spk_2", 1, 6.0), ("spk_1", 2, 12.0)];
        let place = Place::with(&parts, &[("spk_0", "anna"), ("spk_1", "boris"), ("spk_2", "anna")]).await;
        assert_eq!(place.remember(&MadeUp::default(), "m").await, Ok(true));
        assert_eq!(place.kept().await, kept(&[("anna", "m", &[1])]));
        assert!((VoicesRepository::list(&place.pool).await.unwrap()[0].seconds - 11.7).abs() < 0.01);

        // A name of Tandem can be wrong
        let place = Place::with(&BOTH, &[("spk_0", "anna"), ("spk_1", "anna")]).await;
        add_answers(&place.pool, &["m spk_1 named anna"]).await;
        assert_eq!(place.remember(&MadeUp::default(), "m").await, Ok(true));
        assert_eq!(place.kept().await, kept(&[("anna", "m", &[1])]));
        add_answers(&place.pool, &["m spk_0 named anna"]).await;
        assert_eq!(place.remember(&MadeUp::default(), "m").await, Err(HAS_CHANGED.into()));
    }

    #[test]
    fn several_speakers_become_whoever_speaks_most() {
        let lines = |lines: &[(&str, f64, f64)]| -> Vec<Turn> { lines.iter().map(|&(key, start_s, end_s)| Turn { start_s, end_s, key: key.to_string() }).collect() };
        let meeting = lines(&[("spk_0", 0.0, 3.0), ("spk_2", 3.0, 5.0), ("spk_1", 5.0, 30.0), ("spk_2", 30.0, 32.0), (UNKNOWN, 32.0, 90.0)]);
        let (found, key) = as_one(meeting.clone(), &BTreeSet::from(["spk_0", "spk_2"])).unwrap();
        assert_eq!(key, "spk_2");
        assert_eq!(found, lines(&[("spk_2", 0.0, 3.0), ("spk_2", 3.0, 5.0), ("spk_1", 5.0, 30.0), ("spk_2", 30.0, 32.0), (UNKNOWN, 32.0, 90.0)]));
        assert!(as_one(meeting, &BTreeSet::new()).is_none());
    }

    #[tokio::test]
    async fn the_oldest_of_ten_makes_room() {
        let place = Place::with(&BOTH, &NAMES).await;
        let mut ids = Vec::new();
        for day in 1..=10 {
            let (id, meeting) = (files::new_id(), format!("m{day}"));
            place.add_meeting(&meeting, &[], &[]).await;
            files::save(place.dir.path(), &id, &[0.1; RATE]).unwrap();
            add_sample(&place.pool, &id, "anna", &meeting, if day == 7 { 1 } else { day + 10 }).await;
            ids.push(id);
        }
        assert_eq!(place.remember(&MadeUp::default(), "m").await, Ok(false));
        assert_eq!(place.kept().await.len(), 10);
        let left = VoicesRepository::ids(&place.pool).await.unwrap();
        assert_eq!(ids.iter().map(|id| left.contains(id)).collect::<Vec<_>>(), [&[true; 6][..], &[false], &[true; 3]].concat());
    }

    type Change = fn(Place) -> BoxFuture<'static, ()>;

    #[tokio::test]
    async fn a_late_result_is_thrown_away() {
        let changes: [(&str, Change); 10] = [
            ("not Anna", |place| async move { place.name("spk_0", Who::Nobody).await }.boxed()),
            ("somebody else", |place| async move { place.name("spk_0", Who::New { name: "Anna".into() }).await }.boxed()),
            ("moved", |place| async move {
                place.name("spk_0", Who::Nobody).await;
                place.name("spk_1", Who::Person { id: "anna".into() }).await;
            }.boxed()),
            ("more of her", |place| async move { let _ = put_together(&place.pool, "m", "spk_1", "spk_0").await.unwrap(); }.boxed()),
            ("deleted", |place| async move { let _ = PeopleRepository::delete(&place.pool, "anna").await.unwrap(); }.boxed()),
            ("put together with somebody", |place| async move { let _ = PeopleRepository::merge(&place.pool, "anna", "boris").await.unwrap(); }.boxed()),
            ("somebody put together with her", |place| async move { let _ = PeopleRepository::merge(&place.pool, "boris", "anna").await.unwrap(); }.boxed()),
            ("other lines", |place| async move { place.change("UPDATE transcripts SET id = 'new' WHERE id = 'm-0'").await }.boxed()),
            ("no meeting", |place| async move { assert!(MeetingsRepository::delete_meeting(&place.pool, "m").await.unwrap()); }.boxed()),
            ("no voices", |place| async move { delete_all(&place.pool, place.dir.path(), &place.desk).await.unwrap() }.boxed()),
        ];
        for (name, change) in changes {
            let place = Place::with(&BOTH, &NAMES).await;
            let result = place.remember(&MadeUp::meanwhile(change(place.clone())), "m").await;
            assert_eq!(result, Err(HAS_CHANGED.into()), "{name}");
            assert!(place.kept().await.is_empty(), "{name}");
        }
    }

    #[tokio::test]
    async fn other_changes_do_not_matter() {
        let changes: [(&str, Change); 4] = [
            ("another name", |place| async move { place.change("UPDATE people SET name = 'Maria' WHERE id = 'anna'").await }.boxed()),
            ("Boris is nobody", |place| async move { place.name("spk_1", Who::Nobody).await }.boxed()),
            ("one speaker of two who are Anna", |place| async move { let _ = put_together(&place.pool, "m", "spk_0", "spk_2").await.unwrap(); }.boxed()),
            ("other lines of others", |place| async move { place.change("UPDATE transcripts SET id = 'new' WHERE id = 'm-1'").await }.boxed()),
        ];
        for (name, change) in changes {
            let place = Place::with(&[BOTH[0], BOTH[1], ("spk_2", 1, 3.0)], &[NAMES[0], NAMES[1], ("spk_2", "anna")]).await;
            assert_eq!(place.remember(&MadeUp::meanwhile(change(place.clone())), "m").await, Ok(true), "{name}");
            assert_eq!(place.kept().await, kept(&[("anna", "m", &[1])]), "{name}");
        }
    }

    #[tokio::test]
    async fn nobody_can_change_a_name_between_the_look_and_the_sample() {
        let place = Place::with_connections().await;
        let heard = SpeakersRepository::given_lines(&place.pool, "m", "anna").await.unwrap();
        assert_eq!(heard, [("m-0".to_string(), "spk_0".to_string())]);
        let fingerprint = Fingerprint { numbers: vec![0.5; NUMBERS], seconds: 12.0 };
        let id = files::new_id();
        let voice = NewVoice { id: &id, person_id: "anna", meeting_id: "m", fingerprint: &fingerprint, model: "made-up" };
        let no_name = "DELETE FROM meeting_speakers WHERE speaker_key = 'spk_0'";

        // Somebody has begun to change it, and the saving waits for the end of that
        let mut other = place.pool.begin().await.unwrap();
        sqlx::query(no_name).execute(&mut *other).await.unwrap();
        let mut saving = Box::pin(save(&place.pool, &voice, &heard, || true));
        for _ in 0..50 {
            tokio::select! {
                biased;
                saved = &mut saving => panic!("{:?}", saved.map(|saved| saved.is_some())),
                _ = place.change("SELECT 1") => {}
            }
        }
        other.commit().await.unwrap();
        assert!(saving.await.unwrap().is_none());
        assert!(samples(&place.pool).await.is_empty());

        // After the look it is too late for a change
        add_names(&place.pool, "m", &NAMES[..1]).await;
        let options = place.pool.connect_options().as_ref().clone().busy_timeout(Duration::ZERO);
        let was_refused = AtomicBool::new(false);
        let try_to_change = || {
            let options = options.clone();
            // On a thread of its own, because this one waits
            let refused = std::thread::spawn(move || {
                tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
                    let mut other = options.connect().await.unwrap();
                    sqlx::query(no_name).execute(&mut other).await.is_err()
                })
            });
            was_refused.store(refused.join().unwrap(), Ordering::SeqCst);
            true
        };
        let (is_first, _) = save(&place.pool, &voice, &heard, try_to_change).await.unwrap().unwrap();
        assert!(is_first && was_refused.load(Ordering::SeqCst));
        assert_eq!(samples(&place.pool).await, [format!("anna: {id}")]);
    }

    #[tokio::test]
    async fn the_pages_are_told_only_what_this_has_changed() {
        let place = Place::with(&BOTH, &NAMES).await;
        let app = MadeUp::default();
        assert_eq!(place.remember(&app, "m").await, Ok(true));
        assert_eq!(app.told.load(Ordering::SeqCst), 1);
        // All voices are deleted meanwhile, and that has an event of its own
        let other = place.clone();
        let app = MadeUp::meanwhile(async move { delete_all(&other.pool, other.dir.path(), &other.desk).await.unwrap() });
        assert_eq!(place.remember(&app, "m").await, Err(HAS_CHANGED.into()));
        assert_eq!(app.told.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn one_voice_is_computed_after_the_other() {
        let place = Place::with(&BOTH, &NAMES).await;
        let (begun, is_begun) = tokio::sync::oneshot::channel();
        let (go_on, may_go_on) = tokio::sync::oneshot::channel::<()>();
        let first = MadeUp::meanwhile(async move {
            begun.send(()).unwrap();
            may_go_on.await.unwrap();
        });
        let second = MadeUp::default();
        let start = |app: &MadeUp| tokio::spawn({ let (place, app) = (place.clone(), app.clone()); async move { place.remember(&app, "m").await } });
        let (mut one, mut other) = (start(&first), start(&second));
        tokio::select! {
            begun = is_begun => begun.unwrap(),
            ended = &mut one => panic!("{ended:?}"),
        }
        // As far as it can go by itself
        for _ in 0..50 {
            place.change("UPDATE people SET updated_at = ''").await;
        }
        assert!(!second.models_were_read.load(Ordering::SeqCst) && (&mut other).now_or_never().is_none());
        go_on.send(()).unwrap();
        assert_eq!((one.await.unwrap(), other.await.unwrap()), (Ok(true), Ok(false)));
        assert_eq!(place.kept().await.len(), 1);
    }

    #[tokio::test]
    async fn deleting_all_voices_counts_for_those_who_wait_too() {
        let place = Place::with(&BOTH, &NAMES).await;
        let turn = place.desk.turn.lock().await;
        let app = MadeUp::default();
        let mut waiting = Box::pin(place.remember(&app, "m"));
        assert!((&mut waiting).now_or_never().is_none());
        delete_all(&place.pool, place.dir.path(), &place.desk).await.unwrap();
        drop(turn);
        assert_eq!(waiting.await, Err(HAS_CHANGED.into()));
        // The next click is a new one
        assert_eq!(place.remember(&app, "m").await, Ok(true));
    }

    #[tokio::test]
    async fn the_user_reads_why_a_voice_is_not_remembered() {
        let little = [("spk_0", 1, 9.0), ("spk_1", 2, 12.0)];
        let two = [("spk_0", 1, 12.0), ("spk_0", 2, 12.0)];
        let app = MadeUp::default;
        let renamed = |place: Place| MadeUp::meanwhile(async move { let _ = PeopleRepository::rename(&place.pool, "anna", "Maria").await.unwrap(); });
        let place = Place::with(&little, &NAMES).await;
        assert_eq!(place.remember(&app(), "m").await.unwrap_err(), "There is too little speech of Anna in this meeting: at least 10 seconds are needed.");
        assert_eq!(place.remember(&renamed(place.clone()), "m").await.unwrap_err(), "There is too little speech of Maria in this meeting: at least 10 seconds are needed.");
        // Nobody can say how she is called now
        let deleted = place.clone();
        let deleted = MadeUp::meanwhile(async move { let _ = PeopleRepository::delete(&deleted.pool, "anna").await.unwrap(); });
        assert_eq!(place.remember(&deleted, "m").await.unwrap_err(), "Something was changed meanwhile, so the voice was not remembered.");
        assert!(place.kept().await.is_empty());

        let place = Place::with(&two, &NAMES[..1]).await;
        assert_eq!(place.remember(&app(), "m").await.unwrap_err(), "There seems to be more than one voice here, so Tandem has not remembered it.");
        assert_eq!(place.remember(&MadeUp { has_no_models: true, ..app() }, "m").await.unwrap_err(), "The models cannot be used.");
        assert_eq!(place.remember(&MadeUp { download: Download::Failed, ..app() }, "m").await.unwrap_err(), "There is no internet.");
        assert!(place.kept().await.is_empty());
    }

    #[tokio::test]
    async fn nothing_is_read_if_the_reason_is_known_before() {
        let place = Place::with(&BOTH, &NAMES).await;
        let refused = |app: MadeUp, reason: &'static str| {
            let place = &place;
            async move {
                assert_eq!(place.remember(&app, "m").await.unwrap_err(), reason);
                assert!(!app.models_were_read.load(Ordering::SeqCst), "{reason}");
                assert!(place.kept().await.is_empty(), "{reason}");
            }
        };
        let app = || MadeUp { download: Download::Failed, ..MadeUp::default() };
        refused(MadeUp { is_in_use: true, ..app() }, "This meeting is being transcribed. Try again when it is done.").await;
        refused(MadeUp { is_recording: Arc::new(AtomicBool::new(true)), ..app() }, "Not while something is recorded.").await;

        std::fs::write(place.folder("m").join("metadata.json"), r#"{"retranscribed_at": "2026-12-30T12:16:32Z"}"#).unwrap();
        refused(app(), "The times in this transcript are from an older version of Tandem. Use Identify speakers... for this meeting, then its voices can be remembered.").await;

        let no_recording = "The recording of this meeting is not there any more.";
        std::fs::remove_file(place.folder("m").join("audio.wav")).unwrap();
        refused(app(), no_recording).await;
        crate::audio::checkpoints::made_up::record(&place.folder("m"), 1);
        refused(app(), crate::audio::checkpoints::IN_PARTS).await;
        // The disk is away
        std::fs::remove_dir_all(place.folder("m")).unwrap();
        refused(app(), no_recording).await;
        // There was never one
        for folder in ["''", "NULL"] {
            place.change(&format!("UPDATE meetings SET folder_path = {folder}")).await;
            refused(app(), no_recording).await;
        }
        place.name("spk_0", Who::Nobody).await;
        refused(app(), "Something was changed meanwhile, so the voice was not remembered.").await;
    }

    #[tokio::test]
    async fn the_text_of_the_recording_is_enough_in_a_new_meeting() {
        // Its speakers were looked for, but the new text had less
        for (created, result) in [("2026-12-31T09:00:00+00:00", Ok(true)), ("2026-12-20T09:00:00+00:00", Err(OLD_TIMES.to_string()))] {
            let place = Place::with(&BOTH, &NAMES).await;
            std::fs::write(place.folder("m").join("metadata.json"), r#"{"status": "completed"}"#).unwrap();
            place.change(&format!("UPDATE meetings SET created_at = '{created}'")).await;
            assert_eq!(place.remember(&MadeUp::default(), "m").await, result, "{created}");
        }
    }

    #[tokio::test]
    async fn a_recording_that_cannot_be_read_is_told_without_its_place() {
        let place = Place::with(&BOTH, &NAMES).await;
        std::fs::write(place.folder("m").join("audio.wav"), "No sound at all").unwrap();
        assert_eq!(place.remember(&MadeUp::default(), "m").await.unwrap_err(), "The recording of this meeting cannot be read.");
        assert!(place.kept().await.is_empty());
    }

    #[tokio::test]
    async fn a_recording_that_begins_ends_the_computation() {
        let place = Place::with(&BOTH, &NAMES).await;
        for (app, pieces) in [(MadeUp { download: Download::TooLate, ..MadeUp::default() }, 0), (MadeUp { recorded_at: Some(1), ..MadeUp::default() }, 1), (MadeUp { recorded_at: Some(2), ..MadeUp::default() }, 2)] {
            assert_eq!(place.remember(&app, "m").await.unwrap_err(), "Not while something is recorded.");
            // The voice has three
            assert_eq!(app.pieces.load(Ordering::SeqCst), pieces);
            assert!(place.kept().await.is_empty());
        }
        // While the sound was read
        let app = MadeUp::default();
        let is_recording = app.is_recording.clone();
        *app.meanwhile.lock().unwrap() = Some(async move { is_recording.store(true, Ordering::SeqCst) }.boxed());
        assert_eq!(place.remember(&app, "m").await.unwrap_err(), "Not while something is recorded.");
        assert_eq!(app.pieces.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_clip_that_cannot_be_saved_leaves_no_sample() {
        let place = Place::with(&BOTH, &NAMES).await;
        // No folder can take this name
        std::fs::write(place.dir.path().join("voices"), "").unwrap();
        assert_eq!(place.remember(&MadeUp::default(), "m").await.unwrap_err(), FAILED);
        assert!(samples(&place.pool).await.is_empty());
    }

    #[tokio::test]
    async fn an_answer_changes_the_file_and_the_samples_too() {
        let place = Place::with(&BOTH, &[]).await;
        let file = place.folder("m").join("transcripts.json");
        let first_speaker = || serde_json::from_slice::<serde_json::Value>(&std::fs::read(&file).unwrap()).unwrap()["segments"][0]["speaker"].clone();
        add_answers(&place.pool, &["m spk_0 ask anna"]).await;
        assert_eq!(place.remember(&MadeUp::default(), "m").await, Err(HAS_CHANGED.into()));
        assert_eq!(place.reply(Reply::Yes).await.unwrap(), ["Anna", "Speaker 2"]);
        assert_eq!(first_speaker(), "Anna");
        // The name is one of the user now, so it is enough for a sample
        assert_eq!(place.remember(&MadeUp::default(), "m").await, Ok(true));
        assert_eq!(place.kept().await, kept(&[("anna", "m", &[1])]));

        // As if Tandem had given it
        add_answers(&place.pool, &["m spk_0 named anna"]).await;
        assert_eq!(place.reply(Reply::No).await.unwrap(), ["Speaker 1", "Speaker 2"]);
        assert_eq!(first_speaker(), "Speaker 1");
        assert!(place.kept().await.is_empty());

        // From a window that shows what was there before
        std::fs::remove_file(&file).unwrap();
        for answer in [Reply::Yes, Reply::Both, Reply::No] {
            assert_eq!(place.reply(answer).await.unwrap_err(), "This was changed meanwhile. Look at the speakers again.");
        }
        assert!(!file.exists());
        // Nothing about the database
        place.change("DROP TABLE voice_answers").await;
        assert_eq!(place.reply(Reply::Yes).await.unwrap_err(), "The answer could not be saved.");
    }

    #[tokio::test]
    async fn an_answer_waits_for_a_change_that_has_begun() {
        let place = Place::with_connections().await;
        add_answers(&place.pool, &["m spk_0 named anna"]).await;
        let mut other = place.pool.begin().await.unwrap();
        sqlx::query("DELETE FROM voice_answers").execute(&mut *other).await.unwrap();
        let mut answering = Box::pin(place.reply(Reply::No));
        for _ in 0..50 {
            tokio::select! {
                biased;
                answered = &mut answering => panic!("{answered:?}"),
                _ = place.change("SELECT 1") => {}
            }
        }
        other.commit().await.unwrap();
        assert_eq!(answering.await.unwrap_err(), DOES_NOT_FIT);
        assert_eq!(SpeakersRepository::given(&mut *place.pool.acquire().await.unwrap(), "m", "anna").await.unwrap(), ["spk_0"]);
    }

    #[tokio::test]
    async fn meetings_with_a_recording_and_a_name_of_the_user_can_give_a_sample() {
        let place = Place::new().await;
        let anna = [("spk_0", "anna")];
        for (id, names) in [("m", &anna[..]), ("later", &anna), ("old", &anna), ("has", &anna), ("away", &anna), ("text", &anna), ("undated", &anna), ("other", &[("spk_0", "boris")]), ("guess", &anna), ("silent", &[("spk_7", "anna")])] {
            place.add_meeting(id, &[("spk_0", 1, 1.0), ("spk_1", 1, 1.0)], names).await;
        }
        // Twice in one meeting
        add_names(&place.pool, "m", &[("spk_1", "anna")]).await;
        add_answers(&place.pool, &["guess spk_0 named anna", "m spk_1 refused boris"]).await;
        add_sample(&place.pool, "a", "anna", "has", 1).await;
        add_sample(&place.pool, "b", "boris", "m", 1).await;
        std::fs::write(place.folder("old").join("metadata.json"), "{}").unwrap();
        std::fs::remove_dir_all(place.folder("away")).unwrap();
        place.change("UPDATE meetings SET folder_path = NULL WHERE id = 'text'").await;
        place.change("UPDATE meetings SET created_at = '2026-12-21 09:00:00' WHERE id = 'later'").await;
        place.change("UPDATE meetings SET created_at = '2026-12-19T09:00:00Z' WHERE id = 'old'").await;
        place.change("UPDATE meetings SET created_at = 'yesterday' WHERE id = 'undated'").await;

        let local = |time: &str| Some(chrono::DateTime::parse_from_rfc3339(time).unwrap().with_timezone(&chrono::Local).to_rfc3339());
        let meeting = |id: &str, started: Option<String>| MeetingForVoice { id: id.into(), title: format!("About {id}"), started };
        assert_eq!(
            meetings_for(&place.pool, "anna").await.unwrap(),
            [
                meeting("later", local("2026-12-21T09:00:00Z")),
                meeting("m", local("2026-12-20T09:00:00Z")),
                // Why it gives none comes with the click
                meeting("old", local("2026-12-19T09:00:00Z")),
                meeting("undated", None),
            ]
        );
        assert!(meetings_for(&place.pool, "gone").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_deleted_sample_takes_its_clip_along() {
        let place = Place::with(&BOTH, &NAMES).await;
        for person in ["anna", "boris"] {
            remember(&place.pool, place.dir.path(), &place.desk, MadeUp::default(), "m", person).await.unwrap();
        }
        add_answers(&place.pool, &["m spk_1 refused anna"]).await;
        for wrong in ["../x", "", "anna"] {
            assert_eq!(delete(&place.pool, place.dir.path(), wrong).await.unwrap_err(), "There is no such sample.");
        }
        let id = VoicesRepository::of_person(&place.pool, "anna").await.unwrap()[0].id.clone();
        // The second click comes too late, and that is no error
        for _ in 0..2 {
            delete(&place.pool, place.dir.path(), &id).await.unwrap();
            assert_eq!(place.kept().await, kept(&[("boris", "m", &[2])]));
        }
        delete_all(&place.pool, place.dir.path(), &place.desk).await.unwrap();
        assert!(place.kept().await.is_empty());
        assert_eq!(answers(&place.pool).await, ["m spk_1 refused anna"]);
        assert_eq!(SpeakersRepository::list(&place.pool, "m").await.unwrap().iter().map(|speaker| speaker.label()).collect::<Vec<_>>(), ["Anna", "Boris"]);
    }

    #[tokio::test]
    async fn a_sample_is_not_played_into_a_recording_or_a_dictation() {
        let dir = tempfile::tempdir().unwrap();
        let id = files::new_id();
        files::save(dir.path(), &id, &vec![0.1; 9 * RATE]).unwrap();
        // All of it, so that somebody else in it is heard, or enough to know the voice again
        for (whole, seconds) in [(true, 9), (false, 8)] {
            assert_eq!(sound(dir.path(), &id, whole, false, false).await.unwrap(), wav(&vec![0.1; seconds * RATE]));
            // A dictation can have the sound of the computer, and a company can write it
            for (is_recording, is_dictating) in [(true, false), (false, true), (true, true)] {
                assert_eq!(sound(dir.path(), &id, whole, is_recording, is_dictating).await.unwrap_err(), "Not while something is recorded.");
            }
            assert_eq!(sound(dir.path(), "../x", whole, false, false).await.unwrap_err(), "There is no such sample.");
            assert_eq!(sound(dir.path(), &files::new_id(), whole, false, false).await.unwrap_err(), "The sound of this sample is not there any more.");
        }
    }

    #[tokio::test]
    async fn the_log_of_a_whole_run_tells_nothing_about_voices() {
        promise::listen();
        // The log is searched for her name and her ID too, so she is the one who is remembered, asked about and refused
        let martha = &promise::ASKED.to_lowercase();
        let place = Place::new().await;
        let dir = place.dir.path();
        add_people(&place.pool, &[martha]).await;
        place.add_meeting("m", &[("spk_0", promise::SPEAKER, 12.0), BOTH[1]], &[("spk_0", martha), NAMES[1]]).await;
        assert_eq!(remember(&place.pool, dir, &place.desk, MadeUp::default(), "m", martha).await, Ok(true));
        let id = VoicesRepository::ids(&place.pool).await.unwrap().remove(0);
        sound(dir, &id, true, false, false).await.unwrap();

        // In the next meeting she is taken for two speakers, and the user says that she is neither of them
        place.add_meeting("n", &[("spk_0", promise::SPEAKER, 12.0), ("spk_1", promise::SPEAKER, 12.0)], &[]).await;
        let hear = || async {
            let lines = lines_before(&place.pool, "n", 0.0).await.unwrap();
            let job = recognition::made_up::MadeUp { data_dir: dir.into(), ..Default::default() };
            recognition::heard(&place.pool, job, recognition::Meeting { id: "n".into(), folder: place.folder("n"), lines, is_user_alone: true }).await.unwrap()
        };
        let voices = hear().await;
        recognition::name_known(&mut *place.pool.acquire().await.unwrap(), "n", voices, None).await.unwrap();
        assert_eq!(answers(&place.pool).await, ["n spk_0 named martha", "n spk_1 ask martha"]);
        for key in ["spk_0", "spk_1"] {
            reply(&place.pool, dir, Seen { meeting_id: "n", line_id: "n-0" }, key, martha, Reply::No).await.unwrap();
        }
        assert_eq!(answers(&place.pool).await, ["n spk_0 refused martha", "n spk_1 refused martha"]);
        let clips = dir.join("voices").display().to_string();
        assert_eq!(promise::told_in_log(&[id.clone(), clips.clone()]), [""; 0]);

        // If something is wrong with a sample, the log names it by its ID, and has nothing else of it
        place.change("UPDATE voices SET model = 'older'").await;
        std::fs::write(files::path(dir, &id).unwrap(), "No sound at all").unwrap();
        assert!(hear().await.is_empty());
        delete_all(&place.pool, dir, &place.desk).await.unwrap();
        let told = promise::told_in_log(&[id.clone()]);
        assert!(told.len() == 1 && told[0].starts_with(&format!("The sample {id} cannot be compared: ")), "{told:?}");
        assert_eq!(promise::told_in_log(&[clips]), [""; 0]);
    }
}
