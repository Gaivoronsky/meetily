//! The microphone during a dictation. Everything stays in memory until it is transcribed.

use crate::audio::devices::{get_device_and_config, AudioDevice};
use crate::audio::recording_state::DeviceType;
use crate::recording_window::levels::TAP;
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;

pub const SAMPLE_RATE: u32 = 16_000;
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// A forgotten dictation ends here
pub const LONGEST_SECONDS: usize = 30 * 60;

#[derive(Default)]
struct Sound {
    samples: Vec<f32>,
    /// Nothing more is wanted, even if the device still sends
    is_closed: bool,
}

/// Mono, as the microphone has sent it
pub struct Recorded {
    samples: Vec<f32>,
    rate: u32,
}

impl Recorded {
    /// At `SAMPLE_RATE`. Takes a while for a long dictation.
    pub fn resampled(self) -> anyhow::Result<Vec<f32>> {
        crate::audio::audio_processing::resample(&self.samples, self.rate, SAMPLE_RATE)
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

    pub fn listener(&self) -> Listener {
        Listener { sound: self.sound.clone(), rate: self.rate, next: 0, recent: Vec::new() }
    }

    /// End it and take what was said.
    pub fn finish(mut self) -> Recorded {
        self.close();
        let samples = std::mem::take(&mut self.sound.lock().unwrap_or_else(|e| e.into_inner()).samples);
        Recorded { samples, rate: self.rate }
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
    fn channels_are_mixed() {
        assert_eq!(to_mono(&[0.5f32, -0.5, 1.0, 0.0], 2), [0.0, 0.5]);
        assert_eq!(to_mono(&[i16::MIN, 0], 1), [-1.0, 0.0]);
    }
}
