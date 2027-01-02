use anyhow::Result;
use chrono::Utc;
use log::{debug, info, warn};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use std::path::{Path, PathBuf};

/// Sanitize a filename to be safe for filesystem use
pub fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Create a meeting folder with timestamp and return the path
/// Creates structure: base_path/MeetingName_YYYY-MM-DD_HH-MM/
///                    ├── .checkpoints/  (for incremental saves, optional)
///
/// # Arguments
/// * `base_path` - Base directory for meetings
/// * `meeting_name` - Name of the meeting
/// * `create_checkpoints_dir` - Whether to create .checkpoints/ subdirectory (only needed when auto_save is true)
pub fn create_meeting_folder(
    base_path: &PathBuf,
    meeting_name: &str,
    create_checkpoints_dir: bool,
) -> Result<PathBuf> {
    let timestamp = Utc::now().format("%Y-%m-%d_%H-%M").to_string();
    let sanitized_name = sanitize_filename(meeting_name);
    let folder_name = format!("{}_{}", sanitized_name, timestamp);

    // Create main meeting folder
    let meeting_folder = create_new_folder(base_path, &folder_name)?;

    // Only create .checkpoints subdirectory if requested (when auto_save is true)
    if create_checkpoints_dir {
        let checkpoints_dir = meeting_folder.join(".checkpoints");
        std::fs::create_dir_all(&checkpoints_dir)?;
        log::info!("Created meeting folder with checkpoints");
    } else {
        log::info!("Created meeting folder without checkpoints");
    }

    Ok(meeting_folder)
}

/// Never one that is there: two apps can use one folder for recordings, and record the same call under the same name.
/// Their sounds would be mixed up, and an import that fails deletes its folder.
fn create_new_folder(base_path: &Path, name: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(base_path)?;
    let mut folder = base_path.join(name);
    let mut number = 2;
    loop {
        match std::fs::create_dir(&folder) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => folder = base_path.join(format!("{name} {number}")),
            created => return created.map(|()| folder),
        }
        number += 1;
    }
}

/// True peak limiter with lookahead buffer (prevents clipping)
struct TruePeakLimiter {
    lookahead_samples: usize,
    buffer: Vec<f32>,
    gain_reduction: Vec<f32>,
    current_position: usize,
}

impl TruePeakLimiter {
    fn new(sample_rate: u32) -> Self {
        const LIMITER_LOOKAHEAD_MS: usize = 10;
        let lookahead_samples = ((sample_rate as usize * LIMITER_LOOKAHEAD_MS) / 1000).max(1);

        Self {
            lookahead_samples,
            buffer: vec![0.0; lookahead_samples],
            gain_reduction: vec![1.0; lookahead_samples],
            current_position: 0,
        }
    }

    fn process(&mut self, sample: f32, true_peak_limit: f32) -> f32 {
        self.buffer[self.current_position] = sample;

        let sample_abs = sample.abs();
        if sample_abs > true_peak_limit {
            let reduction = true_peak_limit / sample_abs;
            self.gain_reduction[self.current_position] = reduction;
        } else {
            self.gain_reduction[self.current_position] = 1.0;
        }

        let output_position = (self.current_position + 1) % self.lookahead_samples;
        let output_sample = self.buffer[output_position] * self.gain_reduction[output_position];

        self.current_position = output_position;
        output_sample
    }
}

/// Tells somebody who speaks from the noise of the room, by the loudness alone
#[derive(Default)]
struct Room {
    /// Of the last tenths of a second. The quietest of them is the noise: nobody speaks for so long without a pause.
    levels: std::collections::VecDeque<f32>,
    /// One more for each that stood out from it, and one less for each that did not
    loud: usize,
}

impl Room {
    const KEPT: usize = 50;
    /// So much louder than the noise is a voice, unless it is shorter than `SHORTEST`, as a click is
    const ABOVE_NOISE: f32 = 2.0;
    const SHORTEST: usize = 3;
    /// Less is the silence of a microphone that is off
    const NOTHING: f32 = 1e-5;
    /// The noise is not made louder than this (-50 dB) before somebody has spoken
    const LOUDEST_NOISE: f32 = 0.003;
    /// But also a room without any noise tells nothing about the voice. A headset with a noise gate sends hardly anything
    /// before the first word, which would be far too loud then.
    const MOST: f32 = 3.0;
    /// Nobody knows the noise in the first second. Most rooms are quieter than this, so that somebody who speaks at once
    /// is heard.
    const UNKNOWN_NOISE: f32 = 0.004;

    /// Takes the next tenth of a second, and tells whether somebody speaks in it.
    fn has_voice(&mut self, samples: &[f32]) -> bool {
        let level = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        if level < Self::NOTHING {
            self.loud = 0;
            return false;
        }
        if self.levels.len() == Self::KEPT {
            self.levels.pop_front();
        }
        self.levels.push_back(level);
        // The short pauses between words count as before, so that a voice does not get another loudness than it had
        let is_loud = level > Self::ABOVE_NOISE * self.noise();
        self.loud = if is_loud { (self.loud + 1).min(2 * Self::SHORTEST) } else { self.loud.saturating_sub(1) };
        self.loud >= Self::SHORTEST
    }

    fn noise(&self) -> f32 {
        let most = if self.levels.len() < 10 { Self::UNKNOWN_NOISE } else { f32::INFINITY };
        self.levels.iter().copied().fold(most, f32::min)
    }

    /// For the first word, whose loudness nobody knows yet
    fn first_gain(&self) -> f32 {
        (Self::LOUDEST_NOISE / self.noise()).clamp(1.0, Self::MOST)
    }
}

/// Professional loudness normalizer using EBU R128 standard
/// This is a STATEFUL normalizer that tracks cumulative loudness over time
///
/// EBU R128 is the broadcast industry standard for loudness normalization:
/// - Target: -23 LUFS (Loudness Units relative to Full Scale)
/// - Used by: Netflix, YouTube, Spotify, all professional broadcast
/// - Perceptually accurate (not just simple RMS)
///
/// Only the voice is measured, see `Room`. Otherwise a quiet room would become as loud as speech, and the first word after
/// it far too loud.
pub struct LoudnessNormalizer {
    ebur128: ebur128::EbuR128,
    limiter: TruePeakLimiter,
    gain_linear: f32,
    loudness_buffer: Vec<f32>,
    /// Samples that are looked at together: a tenth of a second
    part: usize,
    room: Room,
    /// What stands out from the noise, until it is measured
    voice: Vec<f32>,
    true_peak_limit: f32,
}

impl LoudnessNormalizer {
    /// Create a new EBU R128 loudness normalizer
    ///
    /// # Arguments
    /// * `channels` - Number of audio channels (1 for mono, 2 for stereo)
    /// * `sample_rate` - Sample rate in Hz (e.g., 48000)
    pub fn new(channels: u32, sample_rate: u32) -> Result<Self> {
        const TRUE_PEAK_LIMIT: f64 = -1.0;
        let part = (sample_rate * channels / 10) as usize;

        let ebur128 = ebur128::EbuR128::new(channels, sample_rate, ebur128::Mode::I | ebur128::Mode::TRUE_PEAK)
            .map_err(|e| anyhow::anyhow!("Failed to create EBU R128 normalizer: {}", e))?;

        let true_peak_limit = 10_f32.powf(TRUE_PEAK_LIMIT as f32 / 20.0);

        Ok(Self {
            ebur128,
            limiter: TruePeakLimiter::new(sample_rate),
            gain_linear: 1.0,
            loudness_buffer: Vec::with_capacity(part),
            part,
            room: Room::default(),
            voice: Vec::new(),
            true_peak_limit,
        })
    }

    /// Normalize loudness using EBU R128 standard with true peak limiting
    ///
    /// This maintains cumulative loudness measurements across all processed audio,
    /// resulting in consistent normalization that sounds natural.
    ///
    /// Target: -23 LUFS (professional broadcast standard for speech/dialog)
    /// Applies sample-by-sample with 10ms lookahead limiter to prevent clipping
    pub fn normalize_loudness(&mut self, samples: &[f32]) -> Vec<f32> {
        if samples.is_empty() {
            return Vec::new();
        }

        const TARGET_LUFS: f64 = -23.0;

        let mut normalized_samples = Vec::with_capacity(samples.len());

        for &sample in samples {
            // Accumulate samples for loudness analysis
            self.loudness_buffer.push(sample);

            // Analyze loudness every tenth of a second
            if self.loudness_buffer.len() >= self.part {
                let has_voice = self.room.has_voice(&self.loudness_buffer);
                if self.room.loud == 0 {
                    self.voice.clear();
                } else {
                    self.voice.extend_from_slice(&self.loudness_buffer);
                }
                if has_voice {
                    if let Err(e) = self.ebur128.add_frames_f32(&self.voice) {
                        warn!("Failed to add frames to EBU R128: {}", e);
                    }
                    self.voice.clear();
                }
                // Update gain based on cumulative loudness
                match self.ebur128.loudness_global() {
                    Ok(current_lufs) if current_lufs.is_finite() => {
                        if has_voice && current_lufs < 0.0 {
                            let gain_db = TARGET_LUFS - current_lufs;
                            self.gain_linear = 10_f32.powf(gain_db as f32 / 20.0);
                        }
                    }
                    _ => self.gain_linear = self.room.first_gain(),
                }
                self.loudness_buffer.clear();
            }

            // Apply gain and true peak limiting
            let amplified = sample * self.gain_linear;
            let limited = self.limiter.process(amplified, self.true_peak_limit);

            normalized_samples.push(limited);
        }

        normalized_samples
    }
}

/// High-pass filter to remove low-frequency rumble and noise
/// Removes frequencies below cutoff_hz (typically 80-100 Hz for speech)
pub struct HighPassFilter {
    // First-order IIR filter coefficients
    alpha: f32,
    prev_input: f32,
    prev_output: f32,
}

impl HighPassFilter {
    /// Create a new high-pass filter
    ///
    /// # Arguments
    /// * `sample_rate` - Audio sample rate in Hz
    /// * `cutoff_hz` - Cutoff frequency in Hz (typical: 80-100 Hz for speech)
    pub fn new(sample_rate: u32, cutoff_hz: f32) -> Self {
        let sample_rate_f = sample_rate as f32;
        let rc = 1.0 / (2.0 * std::f32::consts::PI * cutoff_hz);
        let dt = 1.0 / sample_rate_f;
        let alpha = rc / (rc + dt);

        info!("Initializing high-pass filter: cutoff={}Hz @ {}Hz", cutoff_hz, sample_rate);

        Self {
            alpha,
            prev_input: 0.0,
            prev_output: 0.0,
        }
    }

    /// Apply high-pass filter to audio samples
    /// Uses first-order IIR (Infinite Impulse Response) filter
    pub fn process(&mut self, samples: &[f32]) -> Vec<f32> {
        let mut output = Vec::with_capacity(samples.len());

        for &sample in samples {
            // First-order high-pass IIR filter formula:
            // y[n] = alpha * (y[n-1] + x[n] - x[n-1])
            let filtered = self.alpha * (self.prev_output + sample - self.prev_input);

            self.prev_input = sample;
            self.prev_output = filtered;

            output.push(filtered);
        }

        output
    }
}

pub fn audio_to_mono(audio: &[f32], channels: u16) -> Vec<f32> {
    let mut mono_samples = Vec::with_capacity(audio.len() / channels as usize);

    // For microphone arrays (> 2 channels), only use first 2 channels
    // Many microphone arrays have auxiliary channels for beam-forming/noise cancellation
    // that can contain anti-phase signals. Averaging all channels can cause destructive
    // interference resulting in near-zero output.
    let effective_channels = if channels > 2 { 2 } else { channels };

    // Iterate over the audio slice in chunks, each containing `channels` samples
    for chunk in audio.chunks(channels as usize) {
        // Sum only the first effective_channels (typically 1-2 for mic arrays)
        let sum: f32 = chunk.iter().take(effective_channels as usize).sum();

        // Calculate the average mono sample using effective channel count
        let mono_sample = sum / effective_channels as f32;

        // Store the computed mono sample
        mono_samples.push(mono_sample);
    }

    mono_samples
}

/// High-quality audio resampling with adaptive parameters based on sample rate ratio
///
/// This function automatically selects the best resampling parameters based on:
/// - Sample rate ratio (upsampling vs downsampling)
/// - Quality requirements (integer ratios get optimized paths)
/// - Anti-aliasing needs
///
/// Supports all common sample rates: 8kHz, 16kHz, 24kHz, 44.1kHz, 48kHz, etc.
pub fn resample(input: &[f32], from_sample_rate: u32, to_sample_rate: u32) -> Result<Vec<f32>> {
    if input.is_empty() {
        return Ok(Vec::new());
    }

    // Fast path: No resampling needed
    if from_sample_rate == to_sample_rate {
        return Ok(input.to_vec());
    }

    let ratio = to_sample_rate as f64 / from_sample_rate as f64;

    // Adaptive parameters based on sample rate ratio
    let (sinc_len, interpolation_type, oversampling) = if ratio >= 2.0 {
        // Large upsampling (e.g., 8kHz → 16kHz, 16kHz → 48kHz, 24kHz → 48kHz)
        // Needs high quality to avoid artifacts
        debug!("High-quality upsampling: {}Hz → {}Hz (ratio: {:.2}x)",
               from_sample_rate, to_sample_rate, ratio);
        (
            512,                              // Longer sinc for smoother interpolation
            SincInterpolationType::Cubic,     // Cubic for best quality
            512,                              // Higher oversampling
        )
    } else if ratio >= 1.5 {
        // Moderate upsampling (e.g., 32kHz → 48kHz)
        debug!("Moderate upsampling: {}Hz → {}Hz (ratio: {:.2}x)",
               from_sample_rate, to_sample_rate, ratio);
        (
            384,
            SincInterpolationType::Cubic,
            384,
        )
    } else if ratio > 1.0 {
        // Small upsampling (e.g., 44.1kHz → 48kHz)
        debug!("Small upsampling: {}Hz → {}Hz (ratio: {:.2}x)",
               from_sample_rate, to_sample_rate, ratio);
        (
            256,
            SincInterpolationType::Linear,
            256,
        )
    } else if ratio <= 0.5 {
        // Large downsampling (e.g., 48kHz → 16kHz, 48kHz → 8kHz)
        // Needs strong anti-aliasing
        debug!("Anti-aliased downsampling: {}Hz → {}Hz (ratio: {:.2}x)",
               from_sample_rate, to_sample_rate, ratio);
        (
            512,                              // Longer sinc for anti-aliasing
            SincInterpolationType::Cubic,     // Cubic for quality
            512,
        )
    } else {
        // Moderate downsampling (e.g., 48kHz → 24kHz, 48kHz → 32kHz)
        debug!("Moderate downsampling: {}Hz → {}Hz (ratio: {:.2}x)",
               from_sample_rate, to_sample_rate, ratio);
        (
            384,
            SincInterpolationType::Linear,
            384,
        )
    };

    let params = SincInterpolationParameters {
        sinc_len,
        f_cutoff: 0.95,                      // Preserve most of the frequency content
        interpolation: interpolation_type,
        oversampling_factor: oversampling,
        window: WindowFunction::BlackmanHarris2,  // Best window for audio
    };

    let mut resampler = SincFixedIn::<f32>::new(
        ratio,
        2.0,  // Maximum relative deviation
        params,
        input.len(),
        1,    // Mono
    )?;

    let waves_in = vec![input.to_vec()];
    let waves_out = resampler.process(&waves_in, None)?;

    debug!("Resampling complete: {} samples → {} samples",
           input.len(), waves_out[0].len());

    Ok(waves_out.into_iter().next().unwrap())
}

// Alias for compatibility with existing code
pub fn resample_audio(input: &[f32], from_sample_rate: u32, to_sample_rate: u32) -> Vec<f32> {
    match resample(input, from_sample_rate, to_sample_rate) {
        Ok(result) => result,
        Err(e) => {
            debug!("Resampling failed: {}, returning original audio", e);
            input.to_vec()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 48_000;

    #[test]
    fn a_meeting_never_gets_the_folder_of_another_one() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("recordings");
        // Another app records the same call at the same time
        let folders: Vec<_> = (0..3).map(|_| create_new_folder(&base, "Planning_2026-12-30_10-00").unwrap()).collect();
        let names: Vec<_> = folders.iter().map(|folder| folder.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(names, ["Planning_2026-12-30_10-00", "Planning_2026-12-30_10-00 2", "Planning_2026-12-30_10-00 3"]);
        assert!(folders.iter().all(|folder| folder.is_dir()));
        let is_whole = |folder: &PathBuf| folder.join(".checkpoints").is_dir();
        assert!(is_whole(&create_meeting_folder(&base, "Planning", true).unwrap()));
        // A place that takes nothing is an error, and the next one is tried
        std::fs::write(dir.path().join("file"), "").unwrap();
        assert!(create_new_folder(&dir.path().join("file"), "Planning").is_err());
    }

    /// Seconds of a room with so much noise, and in it a voice that is louder and quieter four times a second
    fn sound(seconds: f64, noise: f32, voices: &[(f64, f64, f32)]) -> Vec<f32> {
        let mut seed = 1u32;
        let mut samples: Vec<f32> = (0..(seconds * RATE as f64) as usize).map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 16) as f32 / 32_768.0 - 1.0) * noise * 1.732
        }).collect();
        for (from, to, loudness) in voices {
            for i in (from * RATE as f64) as usize..(to * RATE as f64) as usize {
                let time = i as f32 / RATE as f32;
                samples[i] += loudness * 2.0 * (time * 1200.0 * std::f32::consts::TAU).sin() * (time * 4.0 * std::f32::consts::PI).sin().abs();
            }
        }
        samples
    }

    fn normalized(samples: &[f32]) -> Vec<f32> {
        let mut normalizer = LoudnessNormalizer::new(1, RATE as u32).unwrap();
        samples.chunks(480).flat_map(|chunk| normalizer.normalize_loudness(chunk)).collect()
    }

    /// In dB, between these seconds
    fn level(samples: &[f32], from: f64, to: f64) -> f32 {
        let part = &samples[(from * RATE as f64) as usize..(to * RATE as f64) as usize];
        10.0 * (part.iter().map(|s| s * s).sum::<f32>() / part.len() as f32).log10()
    }

    #[test]
    fn a_quiet_room_stays_quiet_and_the_first_word_is_not_squeezed() {
        for noise in [0.0005, 0.0018, 0.003] {
            let made = normalized(&sound(24.0, noise, &[(20.0, 20.8, 0.02), (21.5, 24.0, 0.02)]));
            assert!(level(&made, 5.0, 19.0) < -48.0, "{noise}: the noise has {:.1} dB", level(&made, 5.0, 19.0));
            let first = &made[20 * RATE..(20.8 * RATE as f64) as usize];
            assert!(first.iter().all(|sample| sample.abs() < 0.85), "{noise}: the first word is squeezed");
            assert!((-27.0..-19.0).contains(&level(&made, 22.5, 24.0)), "{noise}: the voice has {:.1} dB", level(&made, 22.5, 24.0));
        }
    }

    #[test]
    fn the_first_word_after_the_noise_gate_of_a_headset_is_not_squeezed() {
        let made = normalized(&sound(10.0, 0.00004, &[(6.0, 6.8, 0.06), (7.5, 10.0, 0.06)]));
        assert!(level(&made, 2.0, 5.9) < -70.0, "the silence has {:.1} dB", level(&made, 2.0, 5.9));
        assert!(made.iter().all(|sample| sample.abs() < 0.85), "the first word is squeezed");
        assert!((-27.0..-19.0).contains(&level(&made, 8.5, 10.0)), "the voice has {:.1} dB", level(&made, 8.5, 10.0));
    }

    #[test]
    fn who_speaks_at_once_and_quietly_is_soon_as_loud_as_others() {
        for loudness in [0.01, 0.05, 0.2] {
            let made = normalized(&sound(10.0, 0.0005, &[(0.0, 10.0, loudness)]));
            assert!((-27.0..-19.0).contains(&level(&made, 1.0, 2.0)), "{loudness}: {:.1} dB", level(&made, 1.0, 2.0));
            assert!((-25.0..-20.0).contains(&level(&made, 5.0, 10.0)), "{loudness}: {:.1} dB", level(&made, 5.0, 10.0));
        }
    }

    #[test]
    fn clicks_and_a_microphone_that_is_off_do_not_count_as_a_voice() {
        let mut typing = sound(20.0, 0.0005, &[]);
        for start in (RATE..19 * RATE).step_by(RATE / 4) {
            typing[start..start + RATE / 100].iter_mut().enumerate().for_each(|(i, sample)| *sample += (i as f32).sin() * 0.05);
        }
        let quiet = |samples: &[f32]| level(samples, 10.05, 10.2) < -48.0;
        assert!(quiet(&normalized(&typing)));
        // Dictations take the microphone away from a meeting
        let muted = [vec![0.0; 10 * RATE], sound(4.0, 0.0005, &[(2.0, 4.0, 0.02)])].concat();
        let made = normalized(&muted);
        assert!(made[..9 * RATE].iter().all(|sample| *sample == 0.0));
        assert!(level(&made, 11.2, 11.9) < -48.0 && level(&made, 13.0, 14.0) > -27.0, "{:.1} {:.1}", level(&made, 11.2, 11.9), level(&made, 13.0, 14.0));
    }
}
