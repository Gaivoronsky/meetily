//! The microphone during a dictation.

use crate::audio::devices::{get_device_and_config, AudioDevice};
use crate::audio::encode::{to_i16, wav_header};
use crate::audio::recording_state::DeviceType;
use crate::recording_window::levels::TAP;
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::future::Future;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

pub const SAMPLE_RATE: u32 = 16_000;
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// A forgotten dictation ends here
pub const LONGEST_SECONDS: usize = 30 * 60;

/// The copy on the disk is at most so much behind
const COPY_PAUSE: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 4000 });

/// The start sound is heard before the headset changes to the quality of calls, and a key that was pressed by mistake
/// does not change it at all
const BEFORE_SLOW: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 500 });
/// A headset that runs, but sends only zeros for so long, is not used
const SILENT_LIMIT: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 5000 });
/// Until then a pause is looked for, so that the change cuts no word
const PAUSE_LIMIT: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 1500 });
const LOOK: Duration = Duration::from_millis(if cfg!(test) { 5 } else { 50 });
/// The last word is still on its way when the user lets go
const TAIL: Duration = Duration::from_millis(200);

#[derive(Default)]
struct Sound {
    samples: Vec<f32>,
    /// Another microphone still listens, and nothing is kept of this one
    is_waiting: bool,
    /// More than zeros has come, so the device is ready
    is_alive: bool,
    /// Nothing more is wanted, even if the device still sends
    is_closed: bool,
    /// The device has gone, so nothing more comes
    is_lost: bool,
    /// So many samples are in the copy on the disk
    copied: usize,
    /// Gives it the rest at the end
    copy: Option<mpsc::Sender<Vec<f32>>>,
}

impl Sound {
    /// Returns whether it belongs to the dictation.
    fn add(&mut self, mono: &[f32], most: usize) -> bool {
        self.is_alive = self.is_alive || mono.iter().any(|sample| *sample != 0.0);
        if self.is_closed || self.is_waiting {
            return false;
        }
        if self.samples.len() < most {
            self.samples.extend_from_slice(mono);
        }
        true
    }

    /// The last moment is much quieter than the voice in the `seconds` before. So many moments with `knocks` are not taken
    /// for the voice.
    fn is_quiet(&self, rate: u32, seconds: f64, knocks: usize) -> bool {
        const MOMENT: f64 = 0.15;
        const QUIET: f32 = 0.1;
        let count = |seconds: f64| (seconds * rate as f64) as usize;
        let from = self.samples.len().saturating_sub(count(seconds));
        // The last moment comes first
        let moments = self.samples[from..].rchunks(count(MOMENT).max(1));
        let mut loudest: Vec<f32> = moments.map(|moment| moment.iter().fold(0.0f32, |loudest, sample| loudest.max(sample.abs()))).collect();
        let Some(last) = loudest.first().copied() else { return false };
        loudest.sort_by(|one, other| other.total_cmp(one));
        loudest.get(knocks).is_some_and(|voice| last < QUIET * voice)
    }
}

/// How many microphones were asked to start behind another one, and have not taken over yet
static WAITING: AtomicUsize = AtomicUsize::new(0);

/// Counts as long as it lives.
struct Waiting;

impl Waiting {
    fn begin() -> Self {
        WAITING.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        WAITING.fetch_sub(1, Ordering::Relaxed);
    }
}

/// macOS says that a device runs as soon as it was asked to, also while it hears nothing yet. This tells whether that can
/// be the work of Tandem.
pub fn is_one_waiting() -> bool {
    WAITING.load(Ordering::Relaxed) > 0
}

/// Mono, as the microphones have sent it: usually one, but the user can change it meanwhile
#[derive(Default)]
pub struct Recorded(Vec<(Vec<f32>, u32)>);

impl Recorded {
    pub fn then(mut self, next: Self) -> Self {
        self.0.extend(next.0);
        self
    }

    pub fn seconds(&self) -> f64 {
        self.0.iter().map(|(samples, rate)| samples.len() as f64 / *rate as f64).sum()
    }

    /// The last seconds at `SAMPLE_RATE`, for the live text
    pub fn recent(&self, seconds: usize) -> Vec<f32> {
        let mut recent = Vec::new();
        for (samples, rate) in self.0.iter().rev() {
            let missing = (seconds * SAMPLE_RATE as usize).saturating_sub(recent.len()) as u64 * *rate as u64 / SAMPLE_RATE as u64;
            let part = &samples[samples.len().saturating_sub(missing as usize)..];
            let mut part = crate::audio::audio_processing::resample(part, *rate, SAMPLE_RATE).unwrap_or_default();
            part.append(&mut recent);
            recent = part;
        }
        recent
    }

    /// At `SAMPLE_RATE`. Takes a while for a long dictation.
    pub fn resampled(self) -> anyhow::Result<Vec<f32>> {
        let mut whole = Vec::new();
        for (samples, rate) in self.0 {
            whole.extend(crate::audio::audio_processing::resample(&samples, rate, SAMPLE_RATE)?);
        }
        Ok(whole)
    }
}

/// What the computer plays during a dictation. Dropping it ends it.
pub struct SystemSound {
    recorded: Arc<Mutex<Recorded>>,
    /// At the start
    rate: u32,
    task: tauri::async_runtime::JoinHandle<()>,
}

impl SystemSound {
    #[cfg(target_os = "macos")]
    pub async fn start() -> anyhow::Result<Self> {
        use crate::audio::capture::CoreAudioCapture;
        use futures_util::StreamExt;
        let mut stream = tokio::task::spawn_blocking(|| CoreAudioCapture::new()?.stream()).await??;
        let rate = stream.sample_rate();
        let recorded = Arc::new(Mutex::new(Recorded::default()));
        let task = tauri::async_runtime::spawn({
            let recorded = recorded.clone();
            let started = std::time::Instant::now();
            async move {
                // Sample by sample, as the stream gives them
                let mut part = Vec::with_capacity(1024);
                while let Some(sample) = stream.next().await {
                    part.push(sample);
                    if part.len() == 1024 {
                        let mut recorded = recorded.lock().unwrap_or_else(|e| e.into_inner());
                        recorded.add(&part, stream.sample_rate(), started.elapsed().as_secs_f64());
                        part.clear();
                    }
                }
            }
        });
        Ok(Self { recorded, rate, task })
    }

    /// As `Capture::keep_safe`
    fn keep_safe(&self, path: PathBuf) -> Option<SafeCopy> {
        let (recorded, rate) = (Arc::downgrade(&self.recorded), self.rate);
        // The part and the sample in it that come next
        let mut next = (0, 0);
        SafeCopy::start(path, rate, move || {
            let recorded = recorded.upgrade()?;
            let fresh = recorded.lock().unwrap_or_else(|e| e.into_inner()).after(&mut next, rate);
            Some(fresh)
        })
    }

    pub fn finish(self) -> Recorded {
        std::mem::take(&mut self.recorded.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Drop for SystemSound {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Recorded {
    /// Some devices send nothing while nothing plays, and another device can have another rate. What comes after
    /// that still belongs to its own time: `elapsed` seconds after the start.
    fn add(&mut self, part: &[f32], rate: u32, elapsed: f64) {
        let known = self.seconds();
        if known >= LONGEST_SECONDS as f64 || rate == 0 {
            return;
        }
        if self.0.last().is_none_or(|(_, last)| *last != rate) {
            self.0.push((Vec::new(), rate));
        }
        let Some((samples, _)) = self.0.last_mut() else { return };
        let missing = elapsed - known - part.len() as f64 / rate as f64;
        if missing > 0.5 {
            samples.resize(samples.len() + (missing * rate as f64).round() as usize, 0.0);
        }
        samples.extend_from_slice(part);
    }

    /// What has come after `next`, which moves on. All of it at one `rate`, because a file has only one.
    fn after(&self, next: &mut (usize, usize), rate: u32) -> Vec<f32> {
        let mut fresh = Vec::new();
        while let Some((samples, own_rate)) = self.0.get(next.0) {
            let new = samples.get(next.1..).unwrap_or_default();
            if *own_rate == rate {
                fresh.extend_from_slice(new);
            } else {
                let length = fresh.len() + (new.len() as u64 * rate as u64 / *own_rate as u64) as usize;
                fresh.extend(crate::audio::audio_processing::resample(new, *own_rate, rate).unwrap_or_default());
                // The resampler drops its last milliseconds. What comes later keeps its time.
                fresh.resize(length, 0.0);
            }
            next.1 += new.len();
            if next.0 + 1 == self.0.len() {
                break;
            }
            *next = (next.0 + 1, 0);
        }
        fresh
    }
}

/// Two sounds at the same time
pub fn mix(mut one: Vec<f32>, other: Vec<f32>) -> Vec<f32> {
    if one.len() < other.len() {
        return mix(other, one);
    }
    one.iter_mut().zip(other).for_each(|(sample, other)| *sample = (*sample + other).clamp(-1.0, 1.0));
    one
}

/// How the files begin whose dictation did not end
const UNFINISHED: &str = "unfinished-";
/// How the names of those end that have the sound of the computer
const SYSTEM: &str = ".system.wav";

/// A running dictation on the disk: it survives a crash. Dropping this deletes it.
pub struct Copies {
    folder: PathBuf,
    /// All files of one dictation have it, so that they find together again
    name: String,
    microphones: Vec<SafeCopy>,
    system: Option<SafeCopy>,
}

impl Copies {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, name: format!("{UNFINISHED}{}", uuid::Uuid::new_v4()), microphones: Vec::new(), system: None }
    }

    /// The first microphone, or the next one after a change
    pub fn follow(&mut self, capture: &Capture) {
        // The names are in the order in which they began
        let path = self.folder.join(format!("{}.{:03}.wav", self.name, self.microphones.len()));
        self.microphones.extend(capture.keep_safe(path));
    }

    /// With `None`, or with another one, what was there before is not wanted any more.
    pub fn follow_system(&mut self, system: Option<&SystemSound>) {
        self.system = None;
        let path = self.folder.join(format!("{}{SYSTEM}", self.name));
        self.system = system.and_then(|system| system.keep_safe(path));
    }

    /// Keeps the files, because the dictation is nowhere else.
    pub fn leave(self) {
        self.microphones.into_iter().chain(self.system).for_each(std::mem::forget);
    }
}

/// The files of a dictation that did not end, because Tandem or the Mac crashed
#[derive(Default)]
pub struct Unfinished {
    /// Usually one, but the user can change it meanwhile
    pub microphones: Vec<PathBuf>,
    pub system: Vec<PathBuf>,
}

impl Unfinished {
    /// All that are in the folder
    pub fn find(folder: &Path) -> Vec<Self> {
        let Ok(files) = std::fs::read_dir(folder) else { return Vec::new() };
        let mut found = std::collections::BTreeMap::<String, Self>::new();
        let mut names: Vec<String> = files.flatten().filter_map(|file| file.file_name().into_string().ok()).collect();
        names.sort();
        for name in names.iter().filter(|name| name.starts_with(UNFINISHED) && name.ends_with(".wav")) {
            // Older versions of Tandem have written a single file without a number
            let dictation = found.entry(name.split('.').next().unwrap_or(name).to_string()).or_default();
            let kind = if name.ends_with(SYSTEM) { &mut dictation.system } else { &mut dictation.microphones };
            kind.push(folder.join(name));
        }
        found.into_values().collect()
    }

    pub fn files(&self) -> impl Iterator<Item = &PathBuf> {
        self.microphones.iter().chain(&self.system)
    }

    /// The microphone, and the sound of the computer if the dictation had it. Files that cannot be read are put
    /// aside: they are not tried again and again, but not deleted either.
    pub fn read(&self) -> (Recorded, Option<Recorded>) {
        let read = |files: &[PathBuf]| Recorded(files.iter().filter_map(|file| read_copy(file)).collect());
        let system = read(&self.system);
        (read(&self.microphones), (!system.0.is_empty()).then_some(system))
    }
}

fn read_copy(path: &Path) -> Option<(Vec<f32>, u32)> {
    // It crashed before the first sound was written
    if std::fs::metadata(path).is_ok_and(|about| about.len() <= wav_header(0, 0).len() as u64) {
        return None;
    }
    match crate::audio::decoder::decode_audio_file(path) {
        Ok(audio) => Some((audio.samples, audio.sample_rate)),
        Err(e) => {
            let aside = path.with_extension("damaged");
            log::error!("An interrupted dictation is not readable: {}: {}", aside.display(), e);
            let _ = std::fs::rename(path, aside);
            None
        }
    }
}

/// One sound on the disk while it is still recorded. Dropping this deletes it.
struct SafeCopy(PathBuf);

impl SafeCopy {
    /// `fresh` gives what is new, and `None` when the dictation is over. Without a copy, if the disk does not take it,
    /// the dictation goes on.
    fn start(path: PathBuf, rate: u32, fresh: impl FnMut() -> Option<Vec<f32>> + Send + 'static) -> Option<Self> {
        let file = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::File::create(&path));
        let file = file.inspect_err(|e| log::error!("There is no copy of the running dictation: {}", e)).ok()?;
        std::thread::spawn(move || {
            if let Err(e) = write_copy(file, rate, fresh) {
                log::error!("The copy of the running dictation is not complete: {}", e);
            }
        });
        Some(Self(path))
    }
}

impl Drop for SafeCopy {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.0) {
            log::warn!("A copy of a dictation was not deleted: {}", e);
        }
    }
}

/// Adds to a WAV file what is new, until the dictation is over.
fn write_copy(mut file: std::fs::File, rate: u32, mut fresh: impl FnMut() -> Option<Vec<f32>>) -> std::io::Result<()> {
    let mut written = 0;
    file.write_all(&wav_header(rate, 0))?;
    loop {
        std::thread::sleep(COPY_PAUSE);
        let Some(fresh) = fresh() else { return Ok(()) };
        let bytes: Vec<u8> = fresh.iter().flat_map(|sample| to_i16(*sample).to_le_bytes()).collect();
        file.write_all(&bytes)?;
        written += fresh.len();
        // The header says how much is there
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&wav_header(rate, written as u32 * 2))?;
        file.seek(SeekFrom::End(0))?;
    }
}

/// Follows a running microphone.
pub struct Listener {
    sound: Arc<Mutex<Sound>>,
    rate: u32,
    next: usize,
    recent: Vec<f32>,
}

impl Listener {
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// What has come since the last call, at the rate of the device, or `None` when the dictation is over.
    pub fn fresh(&mut self) -> Option<Vec<f32>> {
        let sound = self.sound.lock().unwrap_or_else(|e| e.into_inner());
        if sound.is_closed {
            return None;
        }
        let fresh = sound.samples.get(self.next..).unwrap_or_default().to_vec();
        self.next += fresh.len();
        Some(fresh)
    }

    /// The last seconds at `SAMPLE_RATE`, or `None` when the dictation is over.
    pub fn recent(&mut self, seconds: usize) -> Option<Vec<f32>> {
        let fresh = {
            let sound = self.sound.lock().unwrap_or_else(|e| e.into_inner());
            if sound.is_closed {
                return None;
            }
            let from = sound.samples.len().saturating_sub(seconds * self.rate as usize);
            if from > self.next {
                self.next = from;
                self.recent.clear();
            }
            sound.samples[self.next..].to_vec()
        };
        // Tiny pieces would only add noise at their edges
        if fresh.len() >= self.rate as usize / 10 {
            self.next += fresh.len();
            self.recent.extend(crate::audio::audio_processing::resample(&fresh, self.rate, SAMPLE_RATE).ok()?);
            let excess = self.recent.len().saturating_sub(seconds * SAMPLE_RATE as usize);
            self.recent.drain(..excess);
        }
        Some(self.recent.clone())
    }

    /// Nothing is said right now, compared with the last 3 seconds. Also after the end.
    fn is_pause(&self) -> bool {
        let sound = self.sound.lock().unwrap_or_else(|e| e.into_inner());
        sound.is_closed || sound.is_quiet(self.rate, 3.0, 0)
    }
}

/// Starts a microphone that needs its time, while `current` listens. Returns it when its sound comes and nobody speaks:
/// then it can take over. `None` if it is not wanted any more, and an error if it is not ready in time.
pub async fn start_behind(
    start: impl Future<Output = anyhow::Result<Capture>>,
    current: Listener,
    unwanted: &CancellationToken,
) -> anyhow::Result<Option<Capture>> {
    tokio::select! {
        _ = unwanted.cancelled() => return Ok(None),
        _ = tokio::time::sleep(BEFORE_SLOW) => {}
    }
    // Nothing can interrupt a device that is starting
    let capture = start.await?;
    let started = Instant::now();
    let mut alive = None;
    while !unwanted.is_cancelled() {
        if capture.is_lost() {
            capture.let_go();
            anyhow::bail!("It was disconnected");
        }
        if capture.is_alive() {
            let alive = *alive.get_or_insert_with(Instant::now);
            if current.is_pause() || alive.elapsed() > PAUSE_LIMIT {
                return Ok(Some(capture));
            }
        } else if started.elapsed() > SILENT_LIMIT {
            capture.let_go();
            anyhow::bail!("It sends no sound");
        }
        tokio::time::sleep(LOOK).await;
    }
    capture.let_go();
    Ok(None)
}

/// A running microphone. Dropping it lets go of the device.
pub struct Capture {
    pub id: u64,
    /// The name, if its sound comes late: over Bluetooth, or from a phone
    pub far: Option<String>,
    sound: Arc<Mutex<Sound>>,
    rate: u32,
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
    /// Until it takes over, or is closed
    waiting: Option<Waiting>,
}

impl Capture {
    /// Returns when the microphone runs. Bluetooth can take seconds.
    pub async fn start(device: &AudioDevice) -> anyhow::Result<Self> {
        Self::open(device, false).await
    }

    /// The same while another microphone listens. This one keeps nothing before `take_over`.
    pub async fn start_waiting(device: &AudioDevice) -> anyhow::Result<Self> {
        Self::open(device, true).await
    }

    async fn open(device: &AudioDevice, is_waiting: bool) -> anyhow::Result<Self> {
        let waiting = is_waiting.then(Waiting::begin);
        let (device, config) = get_device_and_config(device).await?;
        let rate = config.sample_rate().0;
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let sound = Arc::new(Mutex::new(Sound { is_waiting, ..Default::default() }));
        let (stop, stopped) = mpsc::channel();
        let (ready, is_ready) = tokio::sync::oneshot::channel();
        // A stream must stay on the thread that has made it
        let thread = std::thread::Builder::new().name("dictation".into()).spawn({
            let sound = sound.clone();
            move || {
                let stream = match config.sample_format() {
                    SampleFormat::F32 => open_stream::<f32>(&device, &config, sound, id),
                    SampleFormat::I16 => open_stream::<i16>(&device, &config, sound, id),
                    SampleFormat::I32 => open_stream::<i32>(&device, &config, sound, id),
                    format => Err(anyhow::anyhow!("The microphone uses an unknown format: {format}")),
                };
                match stream {
                    Ok(stream) => {
                        let _ = ready.send(Ok(()));
                        let _ = stopped.recv();
                        // cpal keeps a stream alive that is only dropped, and the microphone would stay on
                        if let Err(e) = stream.pause() {
                            log::error!("The microphone does not stop: {}", e);
                        }
                    }
                    Err(e) => {
                        let _ = ready.send(Err(e));
                    }
                }
            }
        })?;
        let capture = Self { id, far: None, sound, rate, stop: Some(stop), thread: Some(thread), waiting };
        is_ready.await.map_err(|_| anyhow::anyhow!("The microphone did not start"))??;
        Ok(capture)
    }

    fn is_alive(&self) -> bool {
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).is_alive
    }

    /// Whoever takes this one now would hear nothing
    pub fn is_lost(&self) -> bool {
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).is_lost
    }

    /// From this moment on this one listens and `last` does not, so nothing is missing or there twice.
    pub fn take_over(&mut self, last: &Capture) {
        let was_lost = {
            let mut last = last.sound.lock().unwrap_or_else(|e| e.into_inner());
            last.is_closed = true;
            last.is_lost
        };
        let mut sound = self.sound.lock().unwrap_or_else(|e| e.into_inner());
        if !was_lost {
            // One that was opened at once has heard its first moment together with `last`
            sound.samples.clear();
        }
        sound.is_waiting = false;
        self.waiting = None;
    }

    /// Nobody needs it. Closing waits for the device, and this does not.
    pub fn let_go(self) {
        tokio::task::spawn_blocking(move || drop(self));
    }

    /// How much was said until now. Later than the start of the dictation, because a microphone takes its time.
    pub fn seconds(&self) -> f64 {
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).samples.len() as f64 / self.rate as f64
    }

    /// What has come after the first `known` samples, at the rate of the device
    pub fn since(&self, known: usize) -> Vec<f32> {
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).samples.get(known..).unwrap_or_default().to_vec()
    }

    /// `None` if the disk does not take it.
    fn keep_safe(&self, path: PathBuf) -> Option<SafeCopy> {
        let (copy, rest) = mpsc::channel();
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).copy = Some(copy);
        let sound = self.sound.clone();
        SafeCopy::start(path, self.rate, move || {
            let mut sound = sound.lock().unwrap_or_else(|e| e.into_inner());
            if sound.is_closed {
                drop(sound);
                return rest.recv().ok();
            }
            let fresh = sound.samples.get(sound.copied..).unwrap_or_default().to_vec();
            sound.copied += fresh.len();
            Some(fresh)
        })
    }

    /// `recent` is what the microphone before has heard, at `SAMPLE_RATE`.
    pub fn listener(&self, recent: Vec<f32>) -> Listener {
        Listener { sound: self.sound.clone(), rate: self.rate, next: 0, recent }
    }

    /// Waits for the end of the last word, but not long, and keeps nothing that comes later, such as the end sound. The
    /// device runs until `finish`, which takes its time.
    pub async fn hear_out(&self) {
        // The key that has started it, or a cup on the table: next to that a voice seems to be silence
        const KNOCKS: usize = 4;
        // A pause of a moment ago is not known yet if the sound comes late
        let is_over = || self.far.is_none() && self.sound.lock().unwrap_or_else(|e| e.into_inner()).is_quiet(self.rate, 10.0, KNOCKS);
        let asked = Instant::now();
        while asked.elapsed() < TAIL && !is_over() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).is_closed = true;
    }

    /// End it and take what was said.
    pub fn finish(mut self) -> Recorded {
        self.close();
        let mut sound = self.sound.lock().unwrap_or_else(|e| e.into_inner());
        let samples = std::mem::take(&mut sound.samples);
        if let Some(copy) = sound.copy.take() {
            let _ = copy.send(samples.get(sound.copied..).unwrap_or_default().to_vec());
        }
        drop(sound);
        Recorded(vec![(samples, self.rate)])
    }

    fn close(&mut self) {
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).is_closed = true;
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.close();
        // cpal keeps its callback, and with it the sound, until the app ends
        let mut sound = self.sound.lock().unwrap_or_else(|e| e.into_inner());
        (sound.samples, sound.copy) = (Vec::new(), None);
    }
}

fn open_stream<T>(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    sound: Arc<Mutex<Sound>>,
    id: u64,
) -> anyhow::Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels().max(1) as usize;
    let most = LONGEST_SECONDS * config.sample_rate().0 as usize;
    let lost = sound.clone();
    let stream = device.build_input_stream(
        &config.config(),
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let mono = to_mono(data, channels);
            if sound.lock().unwrap_or_else(|e| e.into_inner()).add(&mono, most) {
                TAP.copy_to_window(&DeviceType::Microphone, &mono);
            }
        },
        // cpal tells this also about devices that are not used any more
        move |error| {
            log::warn!("The microphone stopped during a dictation: {}", error);
            // Before the message: it does not count for one that still waits
            lost.lock().unwrap_or_else(|e| e.into_inner()).is_lost = true;
            super::send(super::Message::MicrophoneLost(id));
        },
        None,
    )?;
    if let Err(e) = stream.play() {
        let _ = stream.pause();
        return Err(e.into());
    }
    Ok(stream)
}

fn to_mono<T>(data: &[T], channels: usize) -> Vec<f32>
where
    T: Sample,
    f32: FromSample<T>,
{
    data.chunks_exact(channels)
        .map(|frame| frame.iter().map(|sample| f32::from_sample(*sample)).sum::<f32>() / channels as f32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn a_listener_follows_the_last_seconds() {
        let sound = Arc::new(Mutex::new(Sound::default()));
        let mut listener = Listener { sound: sound.clone(), rate: SAMPLE_RATE, next: 0, recent: Vec::new() };
        let say = |value: f32, seconds: usize| sound.lock().unwrap().samples.extend(vec![value; seconds * SAMPLE_RATE as usize]);
        assert_eq!(listener.recent(3).unwrap().len(), 0);
        say(0.1, 2);
        assert_eq!(listener.recent(3).unwrap().len(), 2 * SAMPLE_RATE as usize);
        say(0.2, 2);
        let recent = listener.recent(3).unwrap();
        assert_eq!((recent.len(), recent[0], recent[recent.len() - 1]), (3 * SAMPLE_RATE as usize, 0.1, 0.2));
        // Nobody asked for a long time
        say(0.3, 10);
        assert!(listener.recent(3).unwrap().iter().all(|sample| *sample == 0.3));
        let mut other = Listener { sound: sound.clone(), rate: SAMPLE_RATE, next: 0, recent: Vec::new() };
        assert_eq!(other.fresh().unwrap().len(), 14 * SAMPLE_RATE as usize);
        say(0.4, 1);
        assert_eq!(other.fresh().unwrap(), vec![0.4; SAMPLE_RATE as usize]);
        assert!(other.fresh().unwrap().is_empty());
        sound.lock().unwrap().is_closed = true;
        assert!(listener.recent(3).is_none() && other.fresh().is_none());
    }

    /// Without a device. What it hears is added to its sound.
    fn made_up(rate: u32, is_waiting: bool) -> (Capture, Arc<Mutex<Sound>>) {
        let sound = Arc::new(Mutex::new(Sound { is_waiting, ..Default::default() }));
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        (Capture { id, far: None, sound: sound.clone(), rate, stop: None, thread: None, waiting: is_waiting.then(Waiting::begin) }, sound)
    }

    fn hear(sound: &Mutex<Sound>, value: f32, count: usize) -> bool {
        sound.lock().unwrap().add(&vec![value; count], usize::MAX)
    }

    #[tokio::test]
    async fn a_headset_takes_over_in_a_pause_and_no_word_is_lost() {
        let ((mac, mac_sound), (headset, headset_sound)) = (made_up(1000, false), made_up(2000, true));
        let unwanted = CancellationToken::new();
        assert!(hear(&mac_sound, 0.5, 400));
        let start = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            Ok(headset)
        };
        let waiting = start_behind(start, mac.listener(Vec::new()), &unwanted);
        tokio::pin!(waiting);
        // It runs, but sends only zeros at first
        assert!(!hear(&headset_sound, 0.0, 100));
        assert!(tokio::time::timeout(Duration::from_millis(100), &mut waiting).await.is_err());
        // It is ready, but the user is in the middle of a word
        assert!(!hear(&headset_sound, 0.3, 100));
        assert!(tokio::time::timeout(Duration::from_millis(60), &mut waiting).await.is_err());
        assert!(hear(&mac_sound, 0.01, 200));
        let mut headset = waiting.await.unwrap().unwrap();
        headset.take_over(&mac);
        assert!(!hear(&mac_sound, 0.5, 100) && hear(&headset_sound, 0.3, 200));
        let whole = mac.finish().then(headset.finish());
        assert_eq!(whole.0.iter().map(|(samples, rate)| (samples.len(), *rate)).collect::<Vec<_>>(), [(600, 1000), (200, 2000)]);
        assert!(whole.0[1].0.iter().all(|sample| *sample == 0.3));
    }

    #[tokio::test]
    async fn a_headset_that_talks_without_a_pause_takes_over_too() {
        let ((mac, mac_sound), (headset, headset_sound)) = (made_up(1000, false), made_up(1000, true));
        hear(&mac_sound, 0.5, 1000);
        hear(&headset_sound, 0.5, 10);
        assert!(start_behind(async { Ok(headset) }, mac.listener(Vec::new()), &CancellationToken::new()).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn a_headset_that_nobody_needs_is_not_kept() {
        let (mac, mac_sound) = made_up(1000, false);
        hear(&mac_sound, 0.5, 400);
        // The dictation ends before the headset was asked
        let unwanted = CancellationToken::new();
        unwanted.cancel();
        let mut is_asked = false;
        let start = async {
            is_asked = true;
            Err(anyhow::anyhow!("no"))
        };
        assert!(start_behind(start, mac.listener(Vec::new()), &unwanted).await.unwrap().is_none());
        assert!(!is_asked);
        // While it starts
        let unwanted = CancellationToken::new();
        let (headset, late) = made_up(1000, true);
        hear(&late, 0.3, 10);
        let start = async {
            unwanted.cancel();
            Ok(headset)
        };
        assert!(start_behind(start, mac.listener(Vec::new()), &unwanted).await.unwrap().is_none());
        // It runs, but nothing comes
        let (headset, silent) = made_up(1000, true);
        hear(&silent, 0.0, 10);
        assert!(start_behind(async { Ok(headset) }, mac.listener(Vec::new()), &CancellationToken::new()).await.is_err());
        // It was heard, but is in its case before it takes over
        let (headset, gone) = made_up(1000, true);
        hear(&gone, 0.3, 10);
        gone.lock().unwrap().is_lost = true;
        assert!(start_behind(async { Ok(headset) }, mac.listener(Vec::new()), &CancellationToken::new()).await.is_err());
        // It does not start
        let start = async { Err(anyhow::anyhow!("no")) };
        assert!(start_behind(start, mac.listener(Vec::new()), &CancellationToken::new()).await.is_err());
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!([late, silent, gone].iter().all(|sound| sound.lock().unwrap().is_closed));
        // The Mac has listened all the time
        assert!(hear(&mac_sound, 0.5, 100));
        assert_eq!(mac.finish().0[0].0.len(), 500);
    }

    #[tokio::test]
    async fn the_end_sound_comes_at_once_in_a_pause_and_is_never_in_the_dictation() {
        let end = |far: Option<&str>, last: f32| {
            let (mut mac, sound) = made_up(1000, false);
            mac.far = far.map(str::to_string);
            hear(&sound, 0.5, 1000);
            hear(&sound, last, 200);
            async move {
                let pressed = Instant::now();
                let ((), ()) = tokio::join!(mac.hear_out(), async {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    hear(&sound, 0.4, 100);
                });
                let waited = pressed.elapsed();
                // The end sound
                assert!(!hear(&sound, 0.9, 100));
                (waited, mac.finish().0[0].0.len())
            }
        };
        let (waited, kept) = end(None, 0.01).await;
        assert!(waited < TAIL && kept == 1200, "{waited:?} {kept}");
        // In the middle of the last word, and with a headset, which tells it only later
        for (far, last) in [(None, 0.5), (Some("Headset"), 0.01)] {
            let (waited, kept) = end(far, last).await;
            assert!(waited >= TAIL && kept == 1300, "{waited:?} {kept}");
        }
    }

    #[tokio::test]
    async fn a_knock_does_not_make_the_voice_a_pause() {
        let quiet = |parts: &[(f32, usize)]| {
            let sound = Mutex::new(Sound::default());
            parts.iter().for_each(|(value, count)| { hear(&sound, *value, *count); });
            let sound = sound.into_inner().unwrap();
            [0, 4].map(|knocks| sound.is_quiet(1000, 10.0, knocks))
        };
        // Two keys, and then somebody who speaks softly and is not done
        assert_eq!(quiet(&[(0.9, 20), (0.0, 200), (0.9, 20), (0.05, 2000)]), [true, false]);
        assert_eq!(quiet(&[(0.9, 20), (0.05, 2000), (0.001, 200)]), [true, true]);
        // Too short to tell, or nothing yet
        assert_eq!((quiet(&[(0.5, 300), (0.001, 200)]), quiet(&[])), ([true, false], [false, false]));
        let (mac, sound) = made_up(1000, false);
        assert!(hear(&sound, 0.9, 20) && hear(&sound, 0.05, 2000));
        let pressed = Instant::now();
        mac.hear_out().await;
        assert!(pressed.elapsed() >= TAIL);
    }

    #[test]
    fn two_microphones_have_the_same_moment_only_once() {
        let change = |is_lost| {
            let ((last, last_sound), (mut next, next_sound)) = (made_up(1000, false), made_up(1000, false));
            hear(&last_sound, 0.5, 300);
            last_sound.lock().unwrap().is_lost = is_lost;
            hear(&next_sound, 0.5, 40);
            next.take_over(&last);
            hear(&next_sound, 0.5, 100);
            last.finish().then(next.finish()).seconds()
        };
        // One that has gone heard nothing of it
        assert_eq!((change(false), change(true)), (0.4, 0.44));
    }

    #[test]
    fn a_headset_counts_as_waiting_until_it_takes_over_or_goes() {
        // The other tests have some too, but not for long
        let is_none_left = || (0..500).any(|_| !is_one_waiting() || { std::thread::sleep(Duration::from_millis(10)); false });
        let ((mac, _), (mut headset, _)) = (made_up(1000, false), made_up(1000, true));
        assert!(is_one_waiting());
        headset.take_over(&mac);
        assert!(is_none_left());
        let (unwanted, _) = made_up(1000, true);
        assert!(is_one_waiting());
        drop(unwanted);
        assert!(is_none_left());
    }

    #[test]
    fn the_live_text_keeps_what_the_last_microphone_has_heard() {
        let earlier = Recorded(vec![(vec![0.1; 48_000], 48_000), (vec![0.2; 8000], 8000)]);
        let recent = earlier.recent(5);
        // The resampler drops its last milliseconds
        assert!((recent.len() as i64 - 32_000).abs() < 2000, "{}", recent.len());
        assert!((earlier.recent(1).len() as i64 - 16_000).abs() < 1000);
        let (headset, sound) = made_up(SAMPLE_RATE, false);
        let mut listener = headset.listener(recent.clone());
        assert_eq!(listener.recent(20).unwrap(), recent);
        hear(&sound, 0.3, SAMPLE_RATE as usize);
        let both = listener.recent(20).unwrap();
        assert_eq!((both.len(), both[both.len() - 1]), (recent.len() + SAMPLE_RATE as usize, 0.3));
        // After a while it is forgotten
        hear(&sound, 0.4, 20 * SAMPLE_RATE as usize);
        assert!(listener.recent(20).unwrap().iter().all(|sample| *sample == 0.4));
    }

    /// The only one there
    fn found(folder: &Path) -> Unfinished {
        let mut found = Unfinished::find(folder);
        assert_eq!(found.len(), 1);
        found.remove(0)
    }

    #[test]
    fn a_running_dictation_is_on_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let sound = Arc::new(Mutex::new(Sound { samples: vec![0.5; 800], ..Default::default() }));
        let capture = Capture { id: 1, far: None, sound: sound.clone(), rate: 8000, stop: None, thread: None, waiting: None };
        assert_eq!((capture.since(799).len(), capture.since(800).len()), (1, 0));
        let mut copies = Copies::new(dir.path().join("dictations"));
        copies.follow(&capture);
        std::thread::sleep(Duration::from_millis(200));
        sound.lock().unwrap().samples.extend(vec![-0.5; 800]);
        std::thread::sleep(Duration::from_millis(300));
        let (read, system) = found(&copies.folder).read();
        assert!(system.is_none());
        assert_eq!((read.0.len(), read.0[0].1, read.0[0].0.len()), (1, 8000, 1600));
        assert!((read.0[0].0[100] - 0.5).abs() < 0.001 && (read.0[0].0[1500] + 0.5).abs() < 0.001);
        let folder = copies.folder.clone();
        drop(copies);
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0);
        let whole = capture.finish().then(Recorded(vec![(vec![0.1; 16_000], 16_000)]));
        assert!((whole.seconds() - 1.2).abs() < 0.001);
        // The resampler drops its last milliseconds, and a dictation ends with more silence than that
        assert!((whole.resampled().unwrap().len() as i64 - 19_200).abs() < 1000);
    }

    #[test]
    fn after_a_crash_the_sound_of_the_computer_is_there_too() {
        let dir = tempfile::tempdir().unwrap();
        let recorded = Arc::new(Mutex::new(Recorded::default()));
        let system = SystemSound { recorded: recorded.clone(), rate: 48_000, task: tauri::async_runtime::spawn(async {}) };
        let mut copies = Copies::new(dir.path().to_path_buf());
        let microphones = [microphone(0.1), microphone(0.2)];
        copies.follow(&microphones[0]);
        copies.follow_system(Some(&system));
        // Another microphone was chosen, and later the headphones were taken off
        copies.follow(&microphones[1]);
        recorded.lock().unwrap().add(&[0.3; 4800], 48_000, 0.1);
        std::thread::sleep(Duration::from_millis(200));
        recorded.lock().unwrap().add(&[0.3; 4410], 44_100, 0.2);
        recorded.lock().unwrap().add(&[-0.3; 4800], 48_000, 0.3);
        std::thread::sleep(Duration::from_millis(300));
        // The process ends without any goodbye
        copies.leave();
        // An older version had only one file, and nothing was said in the last one
        std::fs::write(dir.path().join("unfinished-0a-1b.wav"), wav_header(16_000, 0)).unwrap();

        let all = Unfinished::find(dir.path());
        assert_eq!(all.iter().map(|one| (one.microphones.len(), one.system.len())).collect::<BTreeSet<_>>(), [(1, 0), (2, 1)].into());
        let (voice, sound) = all.iter().find(|one| !one.system.is_empty()).unwrap().read();
        let values: Vec<f32> = voice.0.iter().map(|(samples, _)| (samples[800] * 10.0).round() / 10.0).collect();
        assert_eq!(values, [0.1, 0.2]);
        let sound = sound.unwrap();
        // The part from the other device is resampled, and what follows is where it was heard
        assert_eq!((sound.0.len(), sound.0[0].1, sound.0[0].0.len()), (1, 48_000, 14_400));
        let at = |index: usize| (sound.0[0].0[index] * 10.0).round() / 10.0;
        assert_eq!((at(2400), at(7200), at(9599 + 100), at(14_300)), (0.3, 0.3, -0.3, -0.3));
        let (voice, sound) = all.iter().find(|one| one.system.is_empty()).unwrap().read();
        assert!(voice.0.is_empty() && sound.is_none());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 4);
    }

    fn microphone(value: f32) -> Capture {
        let sound = Arc::new(Mutex::new(Sound { samples: vec![value; 1600], ..Default::default() }));
        Capture { id: 1, far: None, sound, rate: 16_000, stop: None, thread: None, waiting: None }
    }

    #[test]
    fn a_copy_has_the_end_of_a_microphone_that_was_changed() {
        let dir = tempfile::tempdir().unwrap();
        let mut copies = Copies::new(dir.path().to_path_buf());
        let (first, second, cancelled) = (microphone(0.1), microphone(0.2), microphone(0.3));
        copies.follow(&first);
        copies.follow(&second);
        copies.follow(&cancelled);
        std::thread::sleep(Duration::from_millis(200));
        first.sound.lock().unwrap().samples.extend([0.1; 700]);
        assert_eq!(first.finish().0[0].0.len(), 2300);
        let sound = cancelled.sound.clone();
        drop(cancelled);
        std::thread::sleep(Duration::from_millis(300));
        let lengths: Vec<usize> = found(dir.path()).read().0 .0.iter().map(|(samples, _)| samples.len()).collect();
        assert_eq!(lengths, [2300, 1600, 1600]);
        // Nobody waits for the end of a dictation that was cancelled
        assert_eq!(Arc::strong_count(&sound), 1);
        drop(second);
        copies.leave();
    }

    #[test]
    fn the_copy_of_the_sound_of_the_computer_goes_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let system = |value: f32| {
            let mut recorded = Recorded::default();
            recorded.add(&[value; 1600], 16_000, 0.1);
            SystemSound { recorded: Arc::new(Mutex::new(recorded)), rate: 16_000, task: tauri::async_runtime::spawn(async {}) }
        };
        let (first, second) = (system(0.1), system(0.2));
        let mut copies = Copies::new(dir.path().to_path_buf());
        copies.follow(&microphone(0.3));
        copies.follow_system(Some(&first));
        assert_eq!(found(dir.path()).system.len(), 1);
        // A mode that does not want it, and then one that does
        copies.follow_system(None);
        assert!(found(dir.path()).system.is_empty());
        copies.follow_system(Some(&second));
        std::thread::sleep(Duration::from_millis(300));
        let (_, sound) = found(dir.path()).read();
        let sound = sound.unwrap();
        assert_eq!((sound.0.len(), sound.0[0].0.len()), (1, 1600));
        assert!((sound.0[0].0[800] - 0.2).abs() < 0.001);
        drop(copies);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_damaged_copy_is_put_aside_once() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("unfinished-a.000.wav"), [7; 100]).unwrap();
        let (voice, _) = found(dir.path()).read();
        assert!(voice.0.is_empty());
        assert!(Unfinished::find(dir.path()).is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn the_sound_of_the_computer_keeps_its_time() {
        let mut recorded = Recorded::default();
        recorded.add(&[1.0; 100], 1000, 0.1);
        recorded.add(&[1.0; 100], 1000, 0.2);
        // Nothing has played for two seconds, and then another device
        recorded.add(&[1.0; 100], 1000, 2.3);
        recorded.add(&[1.0; 200], 2000, 2.4);
        assert_eq!(recorded.0.iter().map(|(samples, rate)| (samples.len(), *rate)).collect::<Vec<_>>(), [(2300, 1000), (200, 2000)]);
        assert_eq!((recorded.0[0].0[2199], recorded.0[0].0[2200]), (0.0, 1.0));
        assert_eq!(mix(vec![0.5], vec![0.2, 0.9]), [0.7, 0.9]);
        assert_eq!(mix(vec![0.8, 0.0], vec![0.8]), [1.0, 0.0]);
    }

    #[test]
    fn channels_are_mixed() {
        assert_eq!(to_mono(&[0.5f32, -0.5, 1.0, 0.0], 2), [0.0, 0.5]);
        assert_eq!(to_mono(&[i16::MIN, 0], 1), [-1.0, 0.0]);
    }
}
