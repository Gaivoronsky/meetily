//! Tells the others in a running call apart, roughly. `find_speakers` is the exact way, and needs the whole recording.
//!
//! A finished line of the others is one voice in most cases. It is compared once with the voices so far, and joins the
//! nearest or opens a new one. The recording and its text come first: this has a thread of its own, which is calm until
//! it is behind (see `effort`), and leaves lines out if that does not help.

use super::cluster::{cosine, weighted_centroid};
use super::diarizer::{DEFAULT_THRESHOLD, MIN_STRETCH_S};
use super::embedding::EmbeddingModel;
use super::models::{self, EMBEDDING};
use crate::audio::recording_preferences::load_recording_preferences;
use crate::audio::sources::Source;
use crate::audio::AudioChunk;
use crate::effort::{in_time, Backlog, Effort};
use anyhow::Result;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Runtime};

const RATE: usize = 16_000;
/// Of a shorter line nobody can tell whose voice it is
const SHORTEST: usize = (MIN_STRETCH_S * RATE as f64) as usize;
/// The start and the end of a long line are enough, and a line of minutes takes no longer than this
const LONGEST_PIECE: usize = 5 * RATE;
/// A line that is so much like a voice belongs to it
const SAME: f32 = DEFAULT_THRESHOLD;
/// One that is less like all of them is somebody new. In between it is not clear.
const OTHER: f32 = 0.35;
/// The voice has to be so much nearer than the next one
const CLEARLY: f32 = 0.05;
/// Two voices that are so much alike are one person. More than `SAME`, because the mean of many lines has less chance in it.
const ONE_PERSON: f32 = 0.7;
/// As many as have a color of their own next to "You", "Others" and "You and others"
const MOST_VOICES: usize = 7;
/// Lines that wait. A line takes a part of a second, so more of them means that the computer is busy.
const QUEUE: usize = 3;
/// On the efficiency cores of an M4 Max a line takes a second at most. One that takes so long gets hardly any time there.
const PATIENCE: Duration = Duration::from_secs(3);

/// What the interface gets about a line, by its `sequence_id`
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiveSpeaker {
    pub sequence_id: u64,
    /// From 1, in the order in which they spoke first. None if it is not clear.
    pub voice: Option<usize>,
    /// Voices that have turned out to be an older one, and that one
    pub joined: Vec<(usize, usize)>,
}

/// The start of a line and its end, or all of a short one
struct Sound(Vec<Vec<f32>>);

struct Line {
    sequence_id: u64,
    sound: Sound,
}

impl Sound {
    /// Nothing if it is not a line of the others alone, or too short
    fn of(chunk: &AudioChunk) -> Option<Self> {
        let samples = &chunk.data;
        if chunk.source != Some(Source::System) || chunk.sample_rate as usize != RATE || samples.len() < SHORTEST {
            return None;
        }
        if samples.len() < 2 * SHORTEST {
            return Some(Self(vec![samples.clone()]));
        }
        let piece = (samples.len() / 2).min(LONGEST_PIECE);
        Some(Self(vec![samples[..piece].to_vec(), samples[samples.len() - piece..].to_vec()]))
    }

    /// The voice in it, unless there is more than one
    fn voice(&self, embed: &mut impl FnMut(&[f32]) -> Result<Vec<f32>>) -> Result<Option<Vec<f32>>> {
        let voices = self.0.iter().map(|piece| embed(piece)).collect::<Result<Vec<_>>>()?;
        // The model can answer with NaN
        let is_clear = voices.iter().all(|voice| voice.iter().all(|x| x.is_finite()) && voice.iter().any(|&x| x != 0.0));
        if !is_clear || matches!(voices.as_slice(), [start, end] if cosine(start, end) < OTHER) {
            return Ok(None);
        }
        let voices: Vec<&[f32]> = voices.iter().map(Vec::as_slice).collect();
        Ok(Some(weighted_centroid(&voices, &vec![1.0; voices.len()])))
    }

    fn seconds(&self) -> f64 {
        self.0.iter().map(Vec::len).sum::<usize>() as f64 / RATE as f64
    }

    /// A short line is often not like its own voice, so it can only join one
    fn can_be_new(&self) -> bool {
        self.0.len() > 1
    }
}

struct Voice {
    number: usize,
    /// The mean of its lines
    centre: Vec<f32>,
    seconds: f64,
}

impl Voice {
    fn add(&mut self, voice: &[f32], seconds: f64) {
        self.centre = weighted_centroid(&[&self.centre, voice], &[self.seconds, seconds]);
        self.seconds += seconds;
    }
}

/// The others who have spoken in this recording, the oldest first
#[derive(Default)]
struct Voices {
    known: Vec<Voice>,
    /// A number is never given again
    opened: usize,
}

impl Voices {
    /// The number of the voice that this one belongs to
    fn hear(&mut self, voice: &[f32], seconds: f64, can_be_new: bool) -> Option<usize> {
        let mut alike: Vec<(f32, usize)> = self.known.iter().map(|known| cosine(&known.centre, voice)).zip(0..).collect();
        alike.sort_by(|a, b| b.0.total_cmp(&a.0));
        let nearest = alike.first().map_or(-1.0, |nearest| nearest.0);
        if nearest >= SAME {
            let known = &mut self.known[alike[0].1];
            // Also if it is as much like another one: if both are the same person, they come nearer to each other
            known.add(voice, seconds);
            let is_clear = alike.get(1).is_none_or(|next| nearest - next.0 >= CLEARLY);
            return is_clear.then_some(known.number);
        }
        if nearest >= OTHER || !can_be_new || self.opened == MOST_VOICES {
            return None;
        }
        self.opened += 1;
        self.known.push(Voice { number: self.opened, centre: voice.to_vec(), seconds });
        Some(self.opened)
    }

    /// The older number stays. Returns which ones are gone, and what they are now.
    fn join_alike(&mut self) -> Vec<(usize, usize)> {
        let mut joined = Vec::new();
        while let Some((older, younger)) = self.alike() {
            let gone = self.known.remove(younger);
            self.known[older].add(&gone.centre, gone.seconds);
            joined.push((gone.number, self.known[older].number));
        }
        joined
    }

    fn alike(&self) -> Option<(usize, usize)> {
        let mut pairs = (0..self.known.len()).flat_map(|younger| (0..younger).map(move |older| (older, younger)));
        pairs.find(|&(older, younger)| cosine(&self.known[older].centre, &self.known[younger].centre) >= ONE_PERSON)
    }
}

/// Until the recording ends, or the model fails. Returns how many lines there were and how long they took.
fn tell_apart(lines: impl IntoIterator<Item = Line>, mut voice_of: impl FnMut(&Sound) -> Result<Option<Vec<f32>>>, tell: impl Fn(LiveSpeaker)) -> (u32, Duration) {
    let mut voices = Voices::default();
    let (mut count, mut took) = (0, Duration::ZERO);
    for Line { sequence_id, sound } in lines {
        let started = Instant::now();
        let voice = match voice_of(&sound) {
            Ok(voice) => voice.and_then(|voice| voices.hear(&voice, sound.seconds(), sound.can_be_new())),
            Err(e) => {
                log::warn!("The others are not told apart any more: {}", e);
                break;
            }
        };
        let joined = voices.join_alike();
        let now = |voice| joined.iter().fold(voice, |voice, &(gone, stays)| if voice == gone { stays } else { voice });
        let voice = voice.map(now);
        if voice.is_some() || !joined.is_empty() {
            tell(LiveSpeaker { sequence_id, voice, joined });
        }
        count += 1;
        took += started.elapsed();
    }
    (count, took)
}

/// Takes the lines of one recording. The voices are forgotten when it is dropped.
pub struct LiveSpeakers {
    lines: SyncSender<Line>,
    queue: Arc<Queue>,
}

/// What both sides of the queue know of it
#[derive(Default)]
struct Queue {
    waiting: AtomicUsize,
    /// Nothing more comes
    is_over: AtomicBool,
    left_out: AtomicUsize,
}

impl Queue {
    fn backlog(&self) -> Backlog {
        Backlog { waiting: self.waiting.load(Ordering::Relaxed), is_over: self.is_over.load(Ordering::Relaxed) }
    }
}

impl Drop for LiveSpeakers {
    fn drop(&mut self) {
        self.queue.is_over.store(true, Ordering::Relaxed);
    }
}

/// A line that waits for its text. A noise without words is nobody.
pub struct Waiting(Sound);

impl LiveSpeakers {
    /// Nothing if the user has not switched it on, or if the model is not there. It is never downloaded here.
    pub async fn start<R: Runtime>(app: &AppHandle<R>) -> Option<Self> {
        if !load_recording_preferences(app).await.is_ok_and(|preferences| preferences.tell_others_apart) {
            return None;
        }
        let file = models::directory().ok()?.join(EMBEDDING.file_name);
        if !file.is_file() {
            log::warn!("The others are not told apart, because the speaker models are not there");
            return None;
        }
        let mut model = None;
        // Not loaded before the others say something: many meetings are in one room
        let embed = move |samples: &[f32]| {
            if model.is_none() {
                // A line is short enough for one thread, which is this one:
                // https://github.com/microsoft/onnxruntime/blob/main/docs/FAQ.md
                model = Some(EmbeddingModel::load(&file, 1)?);
            }
            model.as_mut().expect("just loaded").embed(samples)
        };
        let app = app.clone();
        Self::spawn(embed, PATIENCE, move |speaker| {
            let _ = app.emit("live-speaker", speaker);
        })
    }

    /// Needs a runtime, which looks after the line in work while the thread is busy with it
    fn spawn(mut embed: impl FnMut(&[f32]) -> Result<Vec<f32>> + Send + 'static, patience: Duration, tell: impl Fn(LiveSpeaker) + Send + 'static) -> Option<Self> {
        let runtime = tokio::runtime::Handle::current();
        let (sender, lines) = sync_channel(QUEUE);
        let queue = Arc::new(Queue::default());
        let there = queue.clone();
        let work = move || {
            let lines = lines.into_iter().inspect(|_| {
                there.waiting.fetch_sub(1, Ordering::Relaxed);
            });
            let voice_of = |sound: &Sound| {
                let (_in_work, is_done) = tokio::sync::oneshot::channel::<()>();
                let queue = there.clone();
                runtime.spawn(in_time(is_done, patience, move || queue.backlog()));
                Effort::Calm.run(|| sound.voice(&mut embed))
            };
            let (count, took) = tell_apart(lines, voice_of, tell);
            let average = took.checked_div(count).unwrap_or_default();
            log::info!("Told the others apart: {} lines, {:?} each, {} left out", count, average, there.left_out.load(Ordering::Relaxed));
        };
        let thread = std::thread::Builder::new().name("live-speakers".into()).spawn(work);
        thread.map_err(|e| log::warn!("The others are not told apart: {}", e)).ok()?;
        Some(Self { lines: sender, queue })
    }

    /// Copies what is needed of a line, before the transcription takes it
    pub fn keep(&self, chunk: &AudioChunk) -> Option<Waiting> {
        Sound::of(chunk).map(Waiting)
    }

    /// The text of the line is there. Never waits.
    pub fn hear(&self, sequence_id: u64, Waiting(sound): Waiting) {
        self.queue.waiting.fetch_add(1, Ordering::Relaxed);
        if self.lines.try_send(Line { sequence_id, sound }).is_err() {
            self.queue.waiting.fetch_sub(1, Ordering::Relaxed);
            self.queue.left_out.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::recording_state::DeviceType;
    use crate::diarization::user::tests::voice;
    use std::sync::Mutex;

    fn line(source: Option<Source>, data: Vec<f32>) -> AudioChunk {
        AudioChunk { data, sample_rate: RATE as u32, timestamp: 0.0, chunk_id: 0, device_type: DeviceType::Microphone, source, apart: None }
    }

    /// A line of the others in which one sample is as good as all: everybody has a direction, with some `chance` in it
    fn said(sequence_id: u64, seconds: f64, person: f32) -> Line {
        let sound = Sound::of(&line(Some(Source::System), vec![person; (seconds * RATE as f64) as usize])).unwrap();
        Line { sequence_id, sound }
    }

    /// The angle in degrees is the voice
    fn direction(samples: &[f32]) -> Result<Vec<f32>> {
        let angle = samples[0].to_radians();
        Ok(vec![angle.cos(), angle.sin()])
    }

    fn told(lines: Vec<Line>) -> Vec<(u64, Option<usize>, Vec<(usize, usize)>)> {
        let (sender, receiver) = sync_channel(lines.len());
        lines.into_iter().for_each(|line| sender.send(line).unwrap());
        drop(sender);
        let told = Mutex::new(Vec::new());
        tell_apart(receiver, |sound| sound.voice(&mut direction), |speaker| told.lock().unwrap().push((speaker.sequence_id, speaker.voice, speaker.joined)));
        told.into_inner().unwrap()
    }

    fn numbers(lines: Vec<Line>) -> Vec<(u64, usize)> {
        told(lines).into_iter().filter_map(|(line, voice, _)| Some((line, voice?))).collect()
    }

    #[test]
    fn everybody_has_a_number_in_the_order_of_the_first_words() {
        let lines = vec![said(3, 4.0, 10.0), said(4, 4.0, 100.0), said(6, 2.0, 15.0), said(7, 9.0, 95.0), said(9, 4.0, 190.0)];
        assert_eq!(numbers(lines), [(3, 1), (4, 2), (6, 1), (7, 2), (9, 3)]);
    }

    #[test]
    fn a_line_that_is_not_clear_has_no_number() {
        // 65 degrees are not enough for somebody new, and too much for the same voice
        assert_eq!(numbers(vec![said(1, 4.0, 0.0), said(2, 4.0, 65.0), said(3, 4.0, 5.0)]), [(1, 1), (3, 1)]);
        // Between two voices
        assert_eq!(numbers(vec![said(1, 4.0, 0.0), said(2, 4.0, 72.0), said(3, 2.0, 36.0)]), [(1, 1), (2, 2)]);
        // A short line opens no voice, but finds one
        assert_eq!(numbers(vec![said(1, 2.0, 0.0), said(2, 4.0, 90.0), said(3, 2.0, 92.0)]), [(2, 1), (3, 1)]);
    }

    #[test]
    fn a_line_with_two_voices_is_nobody() {
        let mut two = vec![0.0; 4 * RATE];
        two[2 * RATE..].fill(90.0);
        let two = Line { sequence_id: 2, sound: Sound::of(&line(Some(Source::System), two)).unwrap() };
        assert_eq!(numbers(vec![said(1, 4.0, 0.0), two, said(3, 4.0, 90.0)]), [(1, 1), (3, 2)]);
        // The model gives no answer
        assert_eq!(numbers(vec![said(1, 4.0, f32::NAN), said(2, 4.0, 90.0)]), [(2, 1)]);
    }

    #[test]
    fn two_voices_that_are_one_person_get_the_older_number() {
        // The second voice comes nearer with every line
        let lines = vec![said(1, 4.0, 0.0), said(2, 4.0, 72.0), said(3, 10.0, 40.0), said(4, 10.0, 40.0), said(5, 4.0, 72.0)];
        let expected = [(1, Some(1), vec![]), (2, Some(2), vec![]), (3, Some(2), vec![]), (4, Some(1), vec![(2, 1)]), (5, Some(1), vec![])];
        assert_eq!(told(lines), expected);
    }

    #[test]
    fn a_number_is_not_given_again() {
        let mut voices = Voices::default();
        let of = |angle: f32| direction(&[angle]).unwrap();
        assert_eq!([0.0, 80.0, 160.0].map(|angle| voices.hear(&of(angle), 4.0, true)), [Some(1), Some(2), Some(3)]);
        voices.known[2].centre = of(85.0);
        assert_eq!(voices.join_alike(), [(3, 2)]);
        assert_eq!(voices.hear(&of(240.0), 4.0, true), Some(4));
        // Nobody gets a color that another one has
        voices.opened = MOST_VOICES;
        assert_eq!(voices.hear(&of(160.0), 4.0, true), None);
    }

    #[test]
    fn only_lines_of_the_others_alone_are_compared() {
        let long = vec![0.1; 12 * RATE];
        for source in [None, Some(Source::Microphone), Some(Source::Both)] {
            assert!(Sound::of(&line(source, long.clone())).is_none());
        }
        assert!(Sound::of(&line(Some(Source::System), vec![0.1; RATE])).is_none());
        // The work for a line has an end
        let sound = Sound::of(&line(Some(Source::System), [long.clone(), vec![0.2; 60 * RATE]].concat())).unwrap();
        assert_eq!(sound.0.iter().map(|piece| (piece.len(), piece[0])).collect::<Vec<_>>(), [(LONGEST_PIECE, 0.1), (LONGEST_PIECE, 0.2)]);
    }

    #[tokio::test]
    async fn lines_are_left_out_if_it_is_behind() {
        let (go_on, wait) = std::sync::mpsc::channel::<()>();
        let (tell, told) = std::sync::mpsc::channel();
        let slow = move |samples: &[f32]| {
            let _ = wait.recv();
            direction(samples)
        };
        let speakers = LiveSpeakers::spawn(slow, PATIENCE, move |speaker| tell.send(speaker.sequence_id).unwrap()).unwrap();
        let queue = speakers.queue.clone();
        assert_eq!(queue.backlog(), Backlog::default());
        // If it waited for the voices, this would never end
        for id in 0..20 {
            speakers.hear(id, speakers.keep(&line(Some(Source::System), vec![0.0; 4 * RATE])).unwrap());
        }
        assert!(queue.backlog().waiting > 0);
        let left_out = speakers.queue.left_out.load(Ordering::Relaxed);
        drop((speakers, go_on));
        // One is being compared, unless the thread has not begun yet
        let told: Vec<u64> = told.iter().collect();
        assert!((QUEUE..=QUEUE + 1).contains(&told.len()) && told.len() + left_out == 20, "{told:?} {left_out}");
        assert_eq!(queue.backlog(), Backlog { waiting: 0, is_over: true });
    }

    /// Otherwise a computer with a lot to do would leave out all lines behind the first one
    #[cfg(target_os = "macos")]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_line_in_work_becomes_fast() {
        let _alone = crate::effort::alone().await;
        for reason in ["it takes too long", "another one waits", "the recording is over"] {
            let (begin, begun) = std::sync::mpsc::channel();
            let (tell, told) = std::sync::mpsc::channel();
            let slow = move |samples: &[f32]| {
                let _ = begin.send(());
                anyhow::ensure!(crate::effort::is_lifted(), "It stays calm");
                direction(samples)
            };
            let patience = if reason == "it takes too long" { Duration::ZERO } else { Duration::MAX };
            let tell = move |speaker: LiveSpeaker| {
                let _ = tell.send(speaker.sequence_id);
            };
            let speakers = LiveSpeakers::spawn(slow, patience, tell).unwrap();
            let hear = |id| speakers.hear(id, speakers.keep(&line(Some(Source::System), vec![90.0; 4 * RATE])).unwrap());
            hear(1);
            begun.recv().unwrap();
            if reason == "another one waits" {
                hear(2);
            }
            let goes_on = (reason != "the recording is over").then_some(speakers);
            assert_eq!(told.recv(), Ok(1), "{reason}");
            // The thread ends, and needs nothing any more
            drop(goes_on);
            told.iter().for_each(drop);
        }
    }

    /// Prints how long a line takes on a thread as in the app:
    /// `DIARIZATION_REF_DIR=<folder of the models> cargo test --release --lib the_time_for_a_line -- --ignored --nocapture`
    #[test]
    #[ignore = "needs DIARIZATION_REF_DIR with models"]
    fn the_time_for_a_line() {
        let dir = std::path::PathBuf::from(std::env::var("DIARIZATION_REF_DIR").expect("DIARIZATION_REF_DIR"));
        let measure = move || {
            let started = Instant::now();
            let mut model = EmbeddingModel::load(&dir.join(EMBEDDING.file_name), 1).unwrap();
            println!("Loading: {:?}", started.elapsed());
            for seconds in [2, 4, 8, 30] {
                let sound = Sound::of(&line(Some(Source::System), voice(seconds, 205.0, 0.05, &[(0.0, seconds as f64)]))).unwrap();
                let started = Instant::now();
                let found = sound.voice(&mut |samples| model.embed(samples)).unwrap();
                println!("{seconds} s: {:?}, one voice: {}", started.elapsed(), found.is_some());
            }
        };
        for effort in [Effort::Fast, Effort::Calm] {
            println!("{effort:?}");
            effort.run(&measure);
        }
    }
}
