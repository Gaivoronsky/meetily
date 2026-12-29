//! The sound of the last moment as the window draws it.

use crate::audio::recording_state::DeviceType;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const BARS: usize = 98;
/// How often the window gets a new wave
pub const INTERVAL: Duration = Duration::from_millis(100);
/// 100 ms at 48 kHz
const SAMPLES: usize = 4800;

/// A microphone that works is louder than this even in a quiet room.
const SILENT_PEAK: f32 = 0.0005;
const SILENT_FOR: Duration = Duration::from_secs(10);

struct Ring {
    samples: [f32; SAMPLES],
    /// Where the oldest sample is
    next: usize,
    /// Something has come since the last look
    fresh: bool,
}

impl Ring {
    const fn new() -> Self {
        Self { samples: [0.0; SAMPLES], next: 0, fresh: false }
    }

    fn push(&mut self, samples: &[f32]) {
        let samples = &samples[samples.len().saturating_sub(SAMPLES)..];
        let (first, second) = samples.split_at(samples.len().min(SAMPLES - self.next));
        self.samples[self.next..self.next + first.len()].copy_from_slice(first);
        self.samples[..second.len()].copy_from_slice(second);
        self.next = (self.next + samples.len()) % SAMPLES;
        self.fresh = true;
    }

    /// The last 100 ms, oldest first. Silence if the device has sent nothing new.
    fn take(&mut self) -> [f32; SAMPLES] {
        let mut samples = [0.0; SAMPLES];
        if std::mem::take(&mut self.fresh) {
            let (end, start) = self.samples.split_at(self.next);
            samples[..start.len()].copy_from_slice(start);
            samples[start.len()..].copy_from_slice(end);
        }
        samples
    }
}

/// Copies the sound on its way from the devices, only while the window needs it.
pub struct Tap {
    wanted: AtomicBool,
    microphone: Mutex<Ring>,
    system: Mutex<Ring>,
}

pub static TAP: Tap = Tap::new();

impl Tap {
    const fn new() -> Self {
        Self { wanted: AtomicBool::new(false), microphone: Mutex::new(Ring::new()), system: Mutex::new(Ring::new()) }
    }

    /// Runs in the audio callback: never waits. `samples` are mono at 48 kHz.
    pub fn copy(&self, source: &DeviceType, samples: &[f32]) {
        if !self.wanted.load(Ordering::Relaxed) {
            return;
        }
        let ring = match source {
            DeviceType::Microphone => &self.microphone,
            DeviceType::System => &self.system,
        };
        if let Ok(mut ring) = ring.try_lock() {
            ring.push(samples);
        }
    }

    pub fn want(&self, wanted: bool) {
        if wanted && !self.wanted.load(Ordering::Relaxed) {
            for ring in [&self.microphone, &self.system] {
                *ring.lock().unwrap_or_else(|e| e.into_inner()) = Ring::new();
            }
        }
        self.wanted.store(wanted, Ordering::Relaxed);
    }

    /// The peaks of the louder source for each bar, and the peak of the microphone.
    pub fn read(&self) -> ([f32; BARS], f32) {
        let take = |ring: &Mutex<Ring>| ring.lock().unwrap_or_else(|e| e.into_inner()).take();
        let (microphone, system) = (peaks(&take(&self.microphone)), peaks(&take(&self.system)));
        let bars = std::array::from_fn(|bar| microphone[bar].max(system[bar]));
        (bars, microphone.into_iter().fold(0.0, f32::max))
    }
}

fn peaks(samples: &[f32; SAMPLES]) -> [f32; BARS] {
    std::array::from_fn(|bar| {
        samples[bar * SAMPLES / BARS..(bar + 1) * SAMPLES / BARS].iter().fold(0.0, |peak, sample| sample.abs().max(peak))
    })
}

/// Turns peaks into the height of the bars: the shape of the sound, as tall as it is loud.
/// Decibels for each bar would turn speech into a solid block.
#[derive(Debug, Default)]
pub struct Wave {
    /// The loudest peak of the last seconds
    loudest: f32,
    gate: Gate,
}

impl Wave {
    pub fn heights(&mut self, peaks: &[f32; BARS]) -> [f32; BARS] {
        const FORGET: f32 = 0.96;
        let peak = peaks.iter().copied().fold(0.0, f32::max);
        self.loudest = peak.max(self.loudest * FORGET);
        let tallest = loudness(self.loudest) * self.gate.opening(peak);
        peaks.map(|peak| if tallest > 0.0 { tallest * (peak / self.loudest).powf(0.8) } else { 0.0 })
    }
}

/// Keeps the noise of a room out of the wave. Without it the noise would grow in every pause, because then nothing
/// else is louder.
#[derive(Debug, Default)]
struct Gate {
    /// The peaks of the last moments. The quietest of them is the noise: there are gaps in speech.
    moments: VecDeque<f32>,
    /// Moments until it is closed
    open: usize,
}

impl Gate {
    /// 3 s
    const MEMORY: usize = 30;
    /// Before that there may have been no gap yet
    const LEAST: usize = 10;
    /// Louder is no noise, but music or a voice without a gap
    const LOUDEST_NOISE: f32 = 0.01;
    /// The ends of words are quiet
    const CLOSING: usize = 3;

    /// 0 for noise, 1 for everything else, and in between on the way back to silence
    fn opening(&mut self, peak: f32) -> f32 {
        // A device that sends late is not a silent room
        if peak > 0.0 {
            self.moments.push_back(peak);
            if self.moments.len() > Self::MEMORY {
                self.moments.pop_front();
            }
        }
        let quietest = self.moments.iter().copied().fold(Self::LOUDEST_NOISE, f32::min);
        let is_sound = self.moments.len() < Self::LEAST || peak > 2.0 * quietest;
        self.open = if is_sound { Self::CLOSING } else { self.open.saturating_sub(1) };
        self.open as f32 / Self::CLOSING as f32
    }
}

/// In decibels, as people hear it: a quiet room is 0, a loud voice 1.
fn loudness(peak: f32) -> f32 {
    const QUIET: f32 = -60.0;
    const LOUD: f32 = -8.0;
    ((20.0 * peak.max(f32::MIN_POSITIVE).log10() - QUIET) / (LOUD - QUIET)).clamp(0.0, 1.0)
}

/// Notices a microphone that sends nothing.
#[derive(Debug, Default)]
pub struct Silence {
    since: Option<Instant>,
    silent: bool,
}

impl Silence {
    pub fn is_silent(&self) -> bool {
        self.silent
    }

    /// Take the peak of the last moment. Returns whether the answer has changed.
    pub fn update(&mut self, now: Instant, peak: f32) -> bool {
        let silent = if peak >= SILENT_PEAK {
            self.since = None;
            false
        } else {
            now - *self.since.get_or_insert(now) >= SILENT_FOR
        };
        std::mem::replace(&mut self.silent, silent) != silent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tap() -> Tap {
        let tap = Tap::new();
        tap.want(true);
        tap
    }

    /// A tone in packets of 512 samples, like the ones of a device.
    fn play(tap: &Tap, source: DeviceType, amplitude: f32, samples: usize) {
        let tone: Vec<f32> = (0..samples).map(|i| amplitude * (i as f32 * 0.03).sin()).collect();
        tone.chunks(512).for_each(|packet| tap.copy(&source, packet));
    }

    fn loudest(bars: &[f32]) -> f32 {
        bars.iter().copied().fold(0.0, f32::max)
    }

    #[test]
    fn the_wave_shows_the_last_moment_oldest_first() {
        let tap = tap();
        play(&tap, DeviceType::Microphone, 0.9, 10_000);
        tap.copy(&DeviceType::Microphone, &[0.0; SAMPLES / 2]);
        let mut end = [0.0; SAMPLES / 2];
        end[SAMPLES / 2 - 1] = -0.5;
        tap.copy(&DeviceType::Microphone, &end);
        let (bars, peak) = tap.read();
        assert_eq!(peak, 0.5);
        assert_eq!(bars[BARS - 1], 0.5);
        assert_eq!(loudest(&bars[..BARS - 1]), 0.0);
    }

    #[test]
    fn a_packet_can_be_longer_than_the_moment() {
        let tap = tap();
        let mut packet = vec![0.9; SAMPLES];
        packet.extend([0.0; SAMPLES]);
        tap.copy(&DeviceType::System, &packet);
        assert_eq!(loudest(&tap.read().0), 0.0);
    }

    #[test]
    fn the_louder_source_is_drawn() {
        let tap = tap();
        play(&tap, DeviceType::Microphone, 0.02, SAMPLES);
        let quiet = loudest(&tap.read().0);
        play(&tap, DeviceType::Microphone, 0.02, SAMPLES);
        play(&tap, DeviceType::System, 0.2, SAMPLES);
        let (bars, peak) = tap.read();
        assert!(loudest(&bars) > quiet * 9.0);
        // The microphone is judged alone
        assert!((peak - 0.02).abs() < 0.001);
    }

    #[test]
    fn a_device_that_stops_leaves_no_wave() {
        let tap = tap();
        play(&tap, DeviceType::System, 0.5, SAMPLES);
        assert!(loudest(&tap.read().0) > 0.4);
        assert_eq!(loudest(&tap.read().0), 0.0);
    }

    #[test]
    fn nothing_is_copied_while_the_window_does_not_need_it() {
        let tap = Tap::new();
        play(&tap, DeviceType::Microphone, 0.5, SAMPLES);
        tap.want(true);
        assert_eq!(tap.read().1, 0.0);
        // The sound before a pause does not come back after it
        play(&tap, DeviceType::Microphone, 0.5, SAMPLES);
        tap.want(false);
        tap.want(true);
        assert_eq!(tap.read().1, 0.0);
    }

    #[test]
    fn the_audio_callback_never_waits() {
        let tap = tap();
        let reading = tap.microphone.lock().unwrap();
        tap.copy(&DeviceType::Microphone, &[0.5; 512]);
        drop(reading);
        assert_eq!(tap.read().1, 0.0);
    }

    #[test]
    fn the_wave_has_the_shape_of_the_sound() {
        let peaks: [f32; BARS] = std::array::from_fn(|bar| 0.4 * (bar % 10) as f32 / 9.0);
        let heights = Wave::default().heights(&peaks);
        assert!(heights[9] > 0.95 && (0.4..0.7).contains(&heights[5]) && heights[1] < 0.2 && heights[0] == 0.0);
        // The same voice further away: lower, but as lively
        let quiet = Wave::default().heights(&peaks.map(|peak| peak / 10.0));
        assert!((0.5..0.7).contains(&quiet[9]));
        assert!((quiet[5] / quiet[9] - heights[5] / heights[9]).abs() < 0.001);
    }

    #[test]
    fn a_pause_is_flat_and_not_louder_than_the_speech_before() {
        let mut wave = Wave::default();
        // Noise of a microphone
        assert_eq!(loudest(&wave.heights(&[0.0005; BARS])), 0.0);
        assert_eq!(loudest(&wave.heights(&[0.0; BARS])), 0.0);
        wave.heights(&[0.3; BARS]);
        assert!(loudest(&wave.heights(&[0.003; BARS])) < 0.05);
        // After a loud moment a quiet voice comes back within seconds
        for _ in 0..50 {
            wave.heights(&[0.03; BARS]);
        }
        assert!(loudest(&wave.heights(&[0.03; BARS])) > 0.45);
        assert!(wave.heights(&[1.0; BARS]).iter().all(|height| (0.99..=1.0).contains(height)));
    }

    /// The noise of a room: every moment and every bar is a bit different.
    fn noise(peak: f32, moment: usize) -> [f32; BARS] {
        std::array::from_fn(|bar| peak * (0.6 + 0.4 * ((moment * 31 + bar * 17) % 23) as f32 / 22.0))
    }

    #[test]
    fn noise_does_not_grow_in_a_pause() {
        for peak in [0.002, 0.003, 0.005, 0.01] {
            let mut wave = Wave::default();
            for moment in 0..30 {
                // Words with gaps between them
                wave.heights(&noise(if moment % 5 == 4 { peak } else { 0.3 }, moment));
            }
            let pause: Vec<f32> = (0..100).map(|moment| loudest(&wave.heights(&noise(peak, moment)))).collect();
            assert!(pause[0] < 0.1, "{peak}: {pause:?}");
            assert!(pause[3..].iter().all(|height| *height == 0.0), "{peak}: {pause:?}");
        }
    }

    #[test]
    fn a_quiet_voice_and_music_stay_visible() {
        let mut wave = Wave::default();
        for moment in 0..100 {
            let is_gap = moment % 7 == 6;
            let height = loudest(&wave.heights(&noise(if is_gap { 0.002 } else { 0.012 }, moment)));
            assert!(is_gap || height > 0.2, "{moment}: {height}");
        }
        // Without any gap
        let mut wave = Wave::default();
        assert!((0..100).all(|moment| loudest(&wave.heights(&noise(0.05, moment))) > 0.4));
    }

    #[test]
    fn the_end_of_a_word_fades() {
        let mut wave = Wave::default();
        for moment in 0..30 {
            wave.heights(&noise(if moment % 5 == 4 { 0.005 } else { 0.3 }, moment));
        }
        wave.heights(&[0.3; BARS]);
        let fading: Vec<f32> = (0..3).map(|_| loudest(&wave.heights(&[0.005; BARS]))).collect();
        assert!(fading[0] > fading[1] && fading[1] > fading[2] && fading[2] == 0.0, "{fading:?}");
        // The next one is there at once
        assert!(loudest(&wave.heights(&[0.3; BARS])) > 0.9);
    }

    #[test]
    fn a_silent_microphone_is_noticed_and_forgiven_at_once() {
        let (mut silence, start) = (Silence::default(), Instant::now());
        let at = |tenths: u64| start + Duration::from_millis(100 * tenths);
        assert!((0..100).all(|moment| !silence.update(at(moment), 0.0001)));
        assert!(silence.update(at(100), 0.0) && silence.is_silent());
        assert!(!silence.update(at(101), 0.0) && silence.is_silent());
        assert!(silence.update(at(102), 0.001) && !silence.is_silent());
        assert!((103..203).all(|moment| !silence.update(at(moment), 0.0)));
    }
}
