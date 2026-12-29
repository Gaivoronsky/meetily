//! The microphone during a dictation.

use crate::audio::devices::{get_device_and_config, AudioDevice};
use crate::audio::recording_state::DeviceType;
use crate::recording_window::levels::TAP;
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub const SAMPLE_RATE: u32 = 16_000;
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// A forgotten dictation ends here
pub const LONGEST_SECONDS: usize = 30 * 60;

/// The copy on the disk is at most so much behind
const COPY_PAUSE: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 500 });
const COPY_PAUSES: usize = 8;

#[derive(Default)]
struct Sound {
    samples: Vec<f32>,
    /// Nothing more is wanted, even if the device still sends
    is_closed: bool,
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
    task: tauri::async_runtime::JoinHandle<()>,
}

impl SystemSound {
    #[cfg(target_os = "macos")]
    pub async fn start() -> anyhow::Result<Self> {
        use crate::audio::capture::CoreAudioCapture;
        use futures_util::StreamExt;
        let mut stream = tokio::task::spawn_blocking(|| CoreAudioCapture::new()?.stream()).await??;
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
        Ok(Self { recorded, task })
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
pub const UNFINISHED: &str = "unfinished-";

/// The sound on the disk while it is still recorded: it survives a crash. Dropping this deletes it.
pub struct SafeCopy(PathBuf);

impl SafeCopy {
    /// Keeps the file, because the dictation is nowhere else.
    pub fn leave(self) {
        std::mem::forget(self);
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
fn write_copy(mut file: std::fs::File, sound: &Mutex<Sound>, rate: u32) -> std::io::Result<()> {
    let mut written = 0;
    file.write_all(&super::wav_header(rate, 0))?;
    loop {
        for _ in 0..COPY_PAUSES {
            std::thread::sleep(COPY_PAUSE);
            if sound.lock().unwrap_or_else(|e| e.into_inner()).is_closed {
                return Ok(());
            }
        }
        let fresh = sound.lock().unwrap_or_else(|e| e.into_inner()).samples.get(written..).unwrap_or_default().to_vec();
        let bytes: Vec<u8> = fresh.iter().flat_map(|sample| super::to_i16(*sample).to_le_bytes()).collect();
        file.write_all(&bytes)?;
        written += fresh.len();
        // The header says how much is there
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&super::wav_header(rate, written as u32 * 2))?;
        file.seek(SeekFrom::End(0))?;
    }
}

/// Follows a running microphone for the live text.
pub struct Listener {
    sound: Arc<Mutex<Sound>>,
    rate: u32,
    next: usize,
    recent: Vec<f32>,
}

impl Listener {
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
}

/// A running microphone. Dropping it lets go of the device.
pub struct Capture {
    pub id: u64,
    sound: Arc<Mutex<Sound>>,
    rate: u32,
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// Returns when the microphone runs. Bluetooth can take seconds.
    pub async fn start(device: &AudioDevice) -> anyhow::Result<Self> {
        let (device, config) = get_device_and_config(device).await?;
        let rate = config.sample_rate().0;
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let sound = Arc::new(Mutex::new(Sound::default()));
        let (stop, stopped) = mpsc::channel();
        let (ready, is_ready) = tokio::sync::oneshot::channel();
        // A stream must stay on the thread that has made it
        let thread = std::thread::Builder::new().name("dictation".into()).spawn({
            let sound = sound.clone();
            move || {
                let stream = match config.sample_format() {
                    SampleFormat::F32 => open::<f32>(&device, &config, sound, id),
                    SampleFormat::I16 => open::<i16>(&device, &config, sound, id),
                    SampleFormat::I32 => open::<i32>(&device, &config, sound, id),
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
        let capture = Self { id, sound, rate, stop: Some(stop), thread: Some(thread) };
        is_ready.await.map_err(|_| anyhow::anyhow!("The microphone did not start"))??;
        Ok(capture)
    }

    /// How much was said until now. Later than the start of the dictation, because a microphone takes its time.
    pub fn seconds(&self) -> f64 {
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).samples.len() as f64 / self.rate as f64
    }

    /// What has come after the first `known` samples, at the rate of the device
    pub fn since(&self, known: usize) -> Vec<f32> {
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).samples.get(known..).unwrap_or_default().to_vec()
    }

    /// `None` if the disk does not take it: the dictation goes on without a copy.
    pub fn keep_safe(&self, folder: &Path) -> Option<SafeCopy> {
        let path = folder.join(format!("{UNFINISHED}{}.wav", uuid::Uuid::new_v4()));
        let file = std::fs::create_dir_all(folder).and_then(|_| std::fs::File::create(&path));
        let file = file.inspect_err(|e| log::error!("There is no copy of the running dictation: {}", e)).ok()?;
        let copy = SafeCopy(path);
        let (sound, rate) = (self.sound.clone(), self.rate);
        std::thread::spawn(move || {
            if let Err(e) = write_copy(file, &sound, rate) {
                log::error!("The copy of the running dictation is not complete: {}", e);
            }
        });
        Some(copy)
    }

    pub fn listener(&self) -> Listener {
        Listener { sound: self.sound.clone(), rate: self.rate, next: 0, recent: Vec::new() }
    }

    /// End it and take what was said.
    pub fn finish(mut self) -> Recorded {
        self.close();
        let samples = std::mem::take(&mut self.sound.lock().unwrap_or_else(|e| e.into_inner()).samples);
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
        self.sound.lock().unwrap_or_else(|e| e.into_inner()).samples = Vec::new();
    }
}

fn open<T>(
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
    let stream = device.build_input_stream(
        &config.config(),
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let mut sound = sound.lock().unwrap_or_else(|e| e.into_inner());
            if sound.is_closed {
                return;
            }
            let mono = to_mono(data, channels);
            TAP.copy(&DeviceType::Microphone, &mono);
            if sound.samples.len() < most {
                sound.samples.extend_from_slice(&mono);
            }
        },
        // cpal tells this also about devices that are not used any more
        move |error| {
            log::warn!("The microphone stopped during a dictation: {}", error);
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
        sound.lock().unwrap().is_closed = true;
        assert!(listener.recent(3).is_none());
    }

    #[test]
    fn a_running_dictation_is_on_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let sound = Arc::new(Mutex::new(Sound { samples: vec![0.5; 800], is_closed: false }));
        let capture = Capture { id: 1, sound: sound.clone(), rate: 8000, stop: None, thread: None };
        assert_eq!((capture.since(799).len(), capture.since(800).len()), (1, 0));
        let copy = capture.keep_safe(dir.path()).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        sound.lock().unwrap().samples.extend(vec![-0.5; 800]);
        std::thread::sleep(Duration::from_millis(300));
        let read = crate::audio::decoder::decode_audio_file(&copy.0).unwrap();
        assert_eq!((read.sample_rate, read.samples.len()), (8000, 1600));
        assert!((read.samples[100] - 0.5).abs() < 0.001 && (read.samples[1500] + 0.5).abs() < 0.001);
        drop(copy);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        let whole = capture.finish().then(Recorded(vec![(vec![0.1; 16_000], 16_000)]));
        assert!((whole.seconds() - 1.2).abs() < 0.001);
        // The resampler drops its last milliseconds, and a dictation ends with more silence than that
        assert!((whole.resampled().unwrap().len() as i64 - 19_200).abs() < 1000);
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
