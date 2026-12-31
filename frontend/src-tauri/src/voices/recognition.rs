//! Known people get their names in a meeting whose text is just being written.
//!
//! First `heard` computes the voices of the speakers. That can take half a minute, and nothing is locked meanwhile. Then
//! `name_known` compares them with the samples, in the transaction that saves the text, so whatever the user has changed
//! until then counts. Voices of others are only in memory, and only until that is done.
//!
//! Whatever goes wrong here, the text is saved with the names of before.

use super::files;
use super::fingerprint::{are_enough, areas, model, of_clip, voice_in, Ears, Fingerprint, Until};
use super::matching::{guesses, Guess};
use crate::audio::speaker_sound::MeetingSound;
use crate::database::repositories::speaker::{SpeakersRepository, Spoken};
use crate::database::repositories::voice::{Answer, AnswersRepository, State, VoicesRepository};
use crate::diarization::assign::UNKNOWN;
use crate::diarization::{Cancelled, Turn};
use anyhow::Result;
use sqlx::{SqliteConnection, SqlitePool};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::path::{Path, PathBuf};

/// What `heard` needs of the rest of the app. Tests make it up.
pub trait Job: Send + Sync + 'static {
    /// The switch in the settings
    fn is_wanted(&self) -> impl Future<Output = bool> + Send;
    /// Where the clips of the samples are
    fn data_dir(&self) -> Result<PathBuf>;
    /// Something is recorded, or the user has cancelled all of it
    fn is_over(&self) -> bool;
    /// Comes before anything is read: tells the user, and makes room in the memory
    fn begin(&self) -> impl Future<Output = ()> + Send;
    /// Reads the models, and blocks
    fn ears(&self) -> Result<impl Ears>;
}

/// A meeting after a search for speakers, before its new text is saved
pub struct Meeting {
    pub id: String,
    /// With the recording
    pub folder: PathBuf,
    /// All of the new text, with the keys that it is saved with
    pub lines: Vec<Turn>,
    /// At the microphone of a call, see `SpeakerRequest`
    pub is_user_alone: bool,
}

/// By the key of the speaker, or by the ID of a sample
pub type Voices = Vec<(String, Fingerprint)>;

/// The voices of all speakers who can still be somebody. Empty if there is nothing to compare, and after every error.
/// `None` if it was over before all of them were there, see `Job::is_over`.
pub async fn heard(pool: &SqlitePool, job: impl Job, meeting: Meeting) -> Option<Voices> {
    match compute(pool, job, meeting).await {
        Ok(voices) => Some(voices),
        Err(e) if e.is::<Cancelled>() => {
            log::info!("No voices were compared, because something is recorded or the transcription was cancelled");
            None
        }
        Err(e) => {
            log::warn!("No voices were compared: {}", e);
            Some(Voices::new())
        }
    }
}

async fn compute(pool: &SqlitePool, job: impl Job, meeting: Meeting) -> Result<Voices> {
    if !job.is_wanted().await {
        return Ok(Voices::new());
    }
    let samples = VoicesRepository::list(pool).await?;
    let known: BTreeSet<String> = samples.iter().map(|sample| sample.person_id.clone()).collect();
    if known.is_empty() {
        return Ok(Voices::new());
    }
    let wanted = wanted(pool, &meeting, &known).await?;
    if wanted.is_empty() {
        return Ok(Voices::new());
    }
    if job.is_over() {
        return Err(Cancelled.into());
    }
    let outdated = VoicesRepository::of_other_models(&mut *pool.acquire().await?, &model()).await?;
    let is_any_current = samples.len() > outdated.len();
    let data_dir = job.data_dir()?;

    job.begin().await;
    let listening = tokio::task::spawn_blocking(move || {
        let is_over = || job.is_over();
        let mut ears = Until { ears: job.ears()?, is_over };
        let (renewed, end) = renew(&data_dir, &outdated, &mut ears);
        let voices = match end {
            Ok(()) if is_any_current || !renewed.is_empty() => listen(meeting, wanted, &mut ears, &is_over),
            end => end.map(|_| Voices::new()),
        };
        anyhow::Ok((renewed, voices))
    });
    let (renewed, voices) = listening.await??;
    // Also if the rest was cancelled or has failed: the next meeting does not need to do it again
    for (id, fingerprint) in &renewed {
        if let Err(e) = keep(pool, id, fingerprint).await {
            // It still belongs to the other model, so nobody is compared with it
            log::warn!("The new fingerprint of the sample {} was not saved: {}", id, e);
        }
    }
    voices
}

async fn keep(pool: &SqlitePool, id: &str, fingerprint: &Fingerprint) -> sqlx::Result<()> {
    VoicesRepository::replace_fingerprint(&mut *pool.acquire().await?, id, fingerprint, &model()).await
}

/// Whoever the user has not named, as far as the names of this moment say, and where this speaker is alone. Nobody who says
/// too little for a voice.
async fn wanted(pool: &SqlitePool, meeting: &Meeting, known: &BTreeSet<String>) -> Result<Vec<(String, Vec<(f64, f64)>)>> {
    let mut before = SpeakersRepository::spoken(&mut *pool.acquire().await?, &meeting.id).await?;
    if !meeting.is_user_alone {
        SpeakersRepository::forget_user(&mut before);
    }
    let names = SpeakersRepository::names_in(&before, &meeting.lines);
    let keys: BTreeSet<&str> = meeting.lines.iter().map(|line| line.key.as_str()).filter(|key| *key != UNKNOWN).collect();
    let open = keys.into_iter().filter(|key| names.get(*key).is_none_or(|name| name.is_open(known)));
    Ok(open.map(|key| (key.to_string(), areas(&meeting.lines, key))).filter(|(_, areas)| are_enough(areas)).collect())
}

/// New fingerprints for samples of another model, from their clips. One without a clip that can be read stays as it is, and
/// is compared with nobody. The error is `Cancelled`.
fn renew(data_dir: &Path, samples: &[String], ears: &mut impl Ears) -> (Voices, Result<()>) {
    let mut renewed = Voices::new();
    for id in samples {
        let clip = files::samples(data_dir, id).map_err(anyhow::Error::from);
        match clip.and_then(|clip| of_clip(&clip, ears)) {
            Ok(Some(fingerprint)) => renewed.push((id.clone(), fingerprint)),
            Ok(None) => log::warn!("No voice is heard in the clip of the sample {}", id),
            Err(e) if e.is::<Cancelled>() => return (renewed, Err(e)),
            Err(e) => log::warn!("The sample {} cannot be compared: {}", id, e),
        }
    }
    (renewed, Ok(()))
}

fn listen(meeting: Meeting, wanted: Vec<(String, Vec<(f64, f64)>)>, ears: &mut impl Ears, is_over: &dyn Fn() -> bool) -> Result<Voices> {
    let sound = MeetingSound::read(&meeting.folder, meeting.lines, is_over)?;
    let mut voices = Voices::new();
    for (key, areas) in wanted {
        let Some(sound) = sound.of(&key) else { continue };
        if let Ok(voice) = voice_in(sound, &areas, ears)? {
            voices.push((key, voice.fingerprint));
        }
    }
    Ok(voices)
}

/// Writes who the speakers with these voices are, and whom to ask about. `user` is the one of a call. In the transaction that
/// saves the new lines, after `carry_names` and before `name_user`: a name of the user is there already, and "You" is only
/// for somebody without a name.
pub async fn name_known(connection: &mut SqliteConnection, meeting_id: &str, mut voices: Voices, user: Option<&str>) -> Result<(), sqlx::Error> {
    let mut known: BTreeMap<String, Vec<Fingerprint>> = BTreeMap::new();
    for (person, sample) in VoicesRepository::all(connection, &model()).await? {
        known.entry(person).or_default().push(sample);
    }
    let people = known.keys().cloned().collect();
    let known: Vec<_> = known.into_iter().collect();
    let names: BTreeMap<String, Spoken> = SpeakersRepository::spoken(connection, meeting_id).await?.into_iter().map(|line| (line.key.clone(), line)).collect();
    voices.retain(|(key, _)| names.get(key).is_some_and(|name| name.is_open(&people)));

    let compared: BTreeSet<&String> = voices.iter().map(|(key, _)| key).collect();
    let here = names.values().filter(|name| !compared.contains(&name.key)).filter_map(|name| name.person_id.clone()).collect();
    let is_user = |key: &str| user == Some(key) || names.get(key).is_some_and(Spoken::is_user);
    let users: BTreeSet<&String> = compared.iter().copied().filter(|key| is_user(key)).collect();
    let refused = AnswersRepository::refused(connection, meeting_id).await?;
    // Only the voice counts now, and not what Tandem has said before
    for key in &compared {
        SpeakersRepository::forget_name(connection, meeting_id, key).await?;
    }
    for (key, person, guess) in guesses(&voices, &known, &here, &refused) {
        let is_user = users.contains(&key);
        let state = match guess {
            Guess::Named => {
                SpeakersRepository::add_name(connection, meeting_id, &key, "", Some(&person)).await?;
                State::Named
            }
            // "You" is right in any case
            Guess::Ask | Guess::Also if is_user => continue,
            Guess::Ask | Guess::Also => State::Ask,
        };
        AnswersRepository::add(connection, meeting_id, &Answer { speaker_key: key, person_id: person, state, is_user }).await?;
    }
    for key in &users {
        SpeakersRepository::name_user(connection, meeting_id, key).await?;
    }
    Ok(())
}

/// What tests of several modules need
#[cfg(test)]
pub(crate) mod made_up {
    use super::*;
    use crate::audio::encode::wav;
    use crate::database::repositories::voice::made_up::one;
    use crate::voices::promise;
    use std::ops::Range;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    const RATE: usize = 16_000;

    /// A sound in which these voices speak one after the other, each for so many seconds. The loudness tells them apart: the
    /// first one is 1.
    pub fn speech(parts: &[(usize, f64)]) -> Vec<f32> {
        parts.iter().flat_map(|(voice, seconds)| vec![*voice as f32 / 10.0; (seconds * RATE as f64) as usize]).collect()
    }

    pub fn record(folder: &Path, parts: &[(usize, f64)]) {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("audio.wav"), wav(&speech(parts))).unwrap();
    }

    /// The rest of the app, and what it was asked
    #[derive(Clone, Default)]
    pub struct MadeUp {
        pub data_dir: PathBuf,
        pub is_off: bool,
        pub has_no_models: bool,
        pub is_over: Arc<AtomicBool>,
        /// A recording begins while this piece is listened to, from 1. With 0 it is while the sound is read.
        pub recorded_at: Option<usize>,
        pub is_begun: Arc<AtomicBool>,
        pub pieces: Arc<AtomicUsize>,
    }

    impl Job for MadeUp {
        async fn is_wanted(&self) -> bool {
            !self.is_off
        }

        fn data_dir(&self) -> Result<PathBuf> {
            Ok(self.data_dir.clone())
        }

        fn is_over(&self) -> bool {
            self.is_over.load(Ordering::SeqCst)
        }

        async fn begin(&self) {
            assert!(!self.is_begun.swap(true, Ordering::SeqCst));
        }

        fn ears(&self) -> Result<impl Ears> {
            assert!(self.is_begun.load(Ordering::SeqCst));
            if self.has_no_models {
                anyhow::bail!("The models cannot be used.");
            }
            if self.recorded_at == Some(0) {
                self.is_over.store(true, Ordering::SeqCst);
            }
            Ok(MadeUpEars(self.clone()))
        }
    }

    struct MadeUpEars(MadeUp);

    impl Ears for MadeUpEars {
        fn alone(&mut self, sound: &[f32]) -> Result<Vec<Range<usize>>> {
            Ok(vec![0..sound.len()])
        }

        fn embed(&mut self, sound: &[f32]) -> Result<Vec<f32>> {
            let asked = self.0.pieces.fetch_add(1, Ordering::SeqCst) + 1;
            if self.0.recorded_at == Some(asked) {
                self.0.is_over.store(true, Ordering::SeqCst);
            }
            Ok(match (sound[0] * 10.0).round() as usize {
                promise::SPEAKER => promise::voice(promise::SPEAKER).numbers,
                voice => one(voice).numbers,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::made_up::{record, speech, MadeUp};
    use super::*;
    use crate::audio::encode::{wav, wav_header};
    use crate::database::manager::MIGRATIONS;
    use crate::database::repositories::voice::made_up::{add_answers, add_meeting, add_names, add_people, add_sample, add_voice, one, samples};
    use std::sync::atomic::Ordering;

    /// The key of a speaker, the voice and the seconds
    type Part<'a> = (&'a str, usize, f64);

    /// The data of the app with Anna, Boris and Vera, and the meeting `m`
    struct Place {
        /// It has only one connection, so nothing would go on if somebody kept it
        pool: SqlitePool,
        dir: tempfile::TempDir,
        parts: Vec<(String, usize, f64)>,
    }

    impl Place {
        /// Each part is a line, one after the other. Before the search the keys of these speakers were `old_0`, `old_1`...
        async fn new(parts: &[Part<'_>]) -> Self {
            let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
            MIGRATIONS.run(&pool).await.unwrap();
            add_people(&pool, &["anna", "boris", "vera"]).await;
            add_meeting(&pool, "m").await;
            let dir = tempfile::tempdir().unwrap();
            record(&dir.path().join("recording"), &parts.iter().map(|(_, voice, seconds)| (*voice, *seconds)).collect::<Vec<_>>());
            let place = Self { pool, dir, parts: parts.iter().map(|(key, voice, seconds)| (key.to_string(), *voice, *seconds)).collect() };
            for (index, line) in place.lines().iter().enumerate() {
                sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, speaker) VALUES (?, 'm', 'Old', '', ?, ?, ?)")
                    .bind(index.to_string()).bind(line.start_s).bind(line.end_s).bind((line.key != UNKNOWN).then(|| line.key.replace("spk", "old"))).execute(&place.pool).await.unwrap();
            }
            place
        }

        /// In which Anna has the voice 1, and is known
        async fn with_anna(parts: &[Part<'_>]) -> Self {
            let place = Self::new(parts).await;
            add_voice(&place.pool, "a", "anna", "m", &one(1)).await;
            place
        }

        fn lines(&self) -> Vec<Turn> {
            let mut end = 0.0;
            self.parts.iter().map(|(key, _, seconds)| { end += seconds; Turn { start_s: end - seconds, end_s: end, key: key.clone() } }).collect()
        }

        fn job(&self) -> MadeUp {
            MadeUp { data_dir: self.dir.path().into(), ..MadeUp::default() }
        }

        async fn listen(&self, job: &MadeUp, is_user_alone: bool) -> Option<Voices> {
            heard(&self.pool, job.clone(), Meeting { id: "m".into(), folder: self.dir.path().join("recording"), lines: self.lines(), is_user_alone }).await
        }

        /// The speakers whose voice was computed, and which one it is
        async fn heard(&self, job: &MadeUp, is_user_alone: bool) -> Vec<(String, usize)> {
            let voices = self.listen(job, is_user_alone).await.expect("nothing has ended it");
            voices.into_iter().map(|(key, voice)| (key, voice.numbers.iter().position(|number| *number > 0.9).unwrap())).collect()
        }

        async fn models(&self) -> Vec<(String, String)> {
            sqlx::query_as("SELECT id, model FROM voices ORDER BY id").fetch_all(&self.pool).await.unwrap()
        }
    }

    fn all(voices: &[(&str, usize)]) -> Vec<(String, usize)> {
        voices.iter().map(|(key, voice)| (key.to_string(), *voice)).collect()
    }

    fn was_begun(job: &MadeUp) -> bool {
        job.is_begun.load(Ordering::SeqCst)
    }

    #[tokio::test]
    async fn everybody_who_can_still_be_somebody_is_heard() {
        let place = Place::with_anna(&[
            ("spk_5", 1, 12.0), ("spk_4", 2, 12.0), ("spk_3", 3, 12.0), ("spk_2", 4, 12.0), ("spk_1", 5, 12.0), ("spk_0", 6, 9.0), (UNKNOWN, 7, 12.0),
        ]).await;
        // Boris has his name from the user. Those of Anna and Vera are from Tandem, and there is no sample of Vera any more
        add_names(&place.pool, "m", &[("old_5", "boris"), ("old_4", "anna"), ("old_3", "vera")]).await;
        add_answers(&place.pool, &["m old_4 named anna", "m old_3 named vera user"]).await;
        SpeakersRepository::name_user(&mut *place.pool.acquire().await.unwrap(), "m", "old_2").await.unwrap();
        let job = place.job();
        assert_eq!(place.heard(&job, true).await, all(&[("spk_1", 5), ("spk_2", 4), ("spk_4", 2)]));
        assert!(was_begun(&job));
        // Several people were at the microphone, so nobody knows any more whom the name in place of "You" means
        assert_eq!(place.heard(&place.job(), false).await, all(&[("spk_1", 5), ("spk_2", 4), ("spk_3", 3), ("spk_4", 2)]));
    }

    #[tokio::test]
    async fn nothing_is_read_without_a_reason() {
        let one_speaker = [("spk_0", 1, 12.0)];
        let place = Place::with_anna(&one_speaker).await;
        let job = MadeUp { is_off: true, ..place.job() };
        assert!(place.heard(&job, true).await.is_empty() && !was_begun(&job), "the switch is off");

        let job = place.job();
        job.is_over.store(true, Ordering::SeqCst);
        assert!(place.listen(&job, true).await.is_none() && !was_begun(&job), "something is recorded");

        add_names(&place.pool, "m", &[("old_0", "boris")]).await;
        let job = place.job();
        assert!(place.heard(&job, true).await.is_empty() && !was_begun(&job), "the user has named everybody");

        let place = Place::new(&one_speaker).await;
        let job = place.job();
        assert!(place.heard(&job, true).await.is_empty() && !was_begun(&job), "no sample");

        // Boris speaks into the lines of the other one
        let place = Place::with_anna(&[("spk_0", 1, 9.0), ("spk_1", 2, 1.0), ("spk_0", 1, 1.4)]).await;
        let job = place.job();
        assert!(place.heard(&job, true).await.is_empty() && !was_begun(&job), "too little speech");
    }

    #[tokio::test]
    async fn a_speaker_with_several_voices_does_not_hide_the_others() {
        let place = Place::with_anna(&[("spk_0", 1, 8.0), ("spk_0", 2, 12.0), ("spk_1", 1, 12.0)]).await;
        assert_eq!(place.heard(&place.job(), true).await, all(&[("spk_1", 1)]));
    }

    #[tokio::test]
    async fn a_recording_or_the_user_can_end_it() {
        let place = Place::with_anna(&[("spk_0", 1, 12.0), ("spk_1", 2, 12.0)]).await;
        // While the sound is read, and at a piece of the first speaker and of the second one. Each has three
        for recorded_at in [0, 2, 4] {
            let job = MadeUp { recorded_at: Some(recorded_at), ..place.job() };
            assert!(place.listen(&job, true).await.is_none(), "{recorded_at}");
            assert!(was_begun(&job));
            assert_eq!(job.pieces.load(Ordering::SeqCst), recorded_at);
        }
    }

    #[tokio::test]
    async fn an_error_gives_no_voices() {
        let place = Place::with_anna(&[("spk_0", 1, 12.0)]).await;
        assert!(place.heard(&MadeUp { has_no_models: true, ..place.job() }, true).await.is_empty());
        let sound = place.dir.path().join("recording").join("audio.wav");
        std::fs::write(&sound, "No sound at all").unwrap();
        assert!(place.heard(&place.job(), true).await.is_empty());
        std::fs::remove_file(&sound).unwrap();
        assert!(place.heard(&place.job(), true).await.is_empty());
        sqlx::query("DROP TABLE voices").execute(&place.pool).await.unwrap();
        assert!(place.heard(&place.job(), true).await.is_empty());
    }

    #[tokio::test]
    async fn samples_of_another_model_are_computed_anew_from_their_clips() {
        let place = Place::new(&[("spk_0", 1, 12.0)]).await;
        let [clip, other, missing, damaged, strange] = [1, 2, 3, 4, 5].map(|number| format!("voice-{number:032}"));
        for (id, person) in [(&clip, "anna"), (&other, "anna"), (&missing, "boris"), (&damaged, "vera"), (&strange, "vera")] {
            add_sample(&place.pool, id, person, "m", 1).await;
        }
        // It has less than a new voice needs, and two people. That was looked at when it was saved
        files::save(place.dir.path(), &clip, &speech(&[(1, 4.0), (2, 4.0)])).unwrap();
        files::save(place.dir.path(), &other, &speech(&[(2, 12.0)])).unwrap();
        std::fs::write(files::path(place.dir.path(), &damaged).unwrap(), "No sound at all").unwrap();
        // Tandem can play it, but has not made it. Whatever decodes such a sound can write it into another file on the way
        let sound = wav(&speech(&[(1, 12.0)]));
        std::fs::write(files::path(place.dir.path(), &strange).unwrap(), [&wav_header(8_000, sound.len() as u32 - 44)[..], &sound[44..]].concat()).unwrap();

        // What is done is saved, also if a recording begins then
        let job = MadeUp { recorded_at: Some(4), ..place.job() };
        assert!(place.listen(&job, true).await.is_none());
        let older = |id: &String| (id.clone(), "made-up".to_string());
        let newer = |id: &String| (id.clone(), model());
        let expected = [newer(&clip), older(&other), older(&missing), older(&damaged), older(&strange)];
        assert_eq!(place.models().await, expected);

        // What cannot be saved costs only this sample, and not the voices of the meeting
        sqlx::query("CREATE TRIGGER broken BEFORE UPDATE ON voices BEGIN SELECT RAISE(ABORT, 'broken'); END").execute(&place.pool).await.unwrap();
        assert_eq!(place.heard(&place.job(), true).await, all(&[("spk_0", 1)]));
        assert_eq!(place.models().await, expected);
        sqlx::query("DROP TRIGGER broken").execute(&place.pool).await.unwrap();

        assert_eq!(place.heard(&place.job(), true).await, all(&[("spk_0", 1)]));
        assert_eq!(place.models().await, [newer(&clip), newer(&other), older(&missing), older(&damaged), older(&strange)]);
        assert_eq!(samples(&place.pool).await.len(), 5);
        let known = VoicesRepository::all(&mut *place.pool.acquire().await.unwrap(), &model()).await.unwrap();
        let known: Vec<_> = known.iter().map(|(person, voice)| (person.as_str(), voice.seconds, (voice.numbers[1] * 100.0).round())).collect();
        assert_eq!(known, [("anna", 8.0, 71.0), ("anna", 12.0, 0.0)]);
    }

    #[tokio::test]
    async fn the_meeting_is_not_read_if_no_sample_can_be_compared() {
        let place = Place::new(&[("spk_0", 1, 12.0)]).await;
        add_sample(&place.pool, "voice-00000000000000000000000000000001", "anna", "m", 1).await;
        let job = place.job();
        assert!(place.heard(&job, true).await.is_empty());
        assert!(was_begun(&job));
        assert_eq!(job.pieces.load(Ordering::SeqCst), 0);
    }
}
