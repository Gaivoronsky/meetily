//! What the encoder gets: a logarithmic mel spectrogram, normalized over the whole piece.
//!
//! The steps and their order are those of `CohereAsrFeatureExtractor` in
//! [transformers](https://github.com/huggingface/transformers/blob/main/src/transformers/models/cohere_asr/feature_extraction_cohere_asr.py)
//! (Apache 2.0). Its noise of 0.00001 on the sound is left out: it is far below `LOG_GUARD`, and only its own random
//! numbers would give the same one.

use anyhow::Result;
use ndarray::Array3;
use realfft::{RealFftPlanner, RealToComplex};
use std::f64::consts::PI;
use std::sync::Arc;

pub const SAMPLE_RATE: usize = 16_000;
const MEL_BINS: usize = 128;
const FFT_SIZE: usize = 512;
const WINDOW: usize = 400;
const HOP: usize = 160;
const PREEMPHASIS: f32 = 0.97;
const LOG_GUARD: f32 = 1.0 / 16_777_216.0;
const DEVIATION_GUARD: f64 = 1e-5;

/// The weights of one mel band, from its first frequency on
struct Band {
    first: usize,
    weights: Vec<f32>,
}

pub struct Features {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    bands: Vec<Band>,
}

impl Features {
    pub fn new() -> Self {
        // Symmetric, not periodic
        let window = (0..WINDOW).map(|n| (0.5 - 0.5 * (2.0 * PI * n as f64 / (WINDOW - 1) as f64).cos()) as f32).collect();
        Self { fft: RealFftPlanner::new().plan_fft_forward(FFT_SIZE), window, bands: bands() }
    }

    /// `[1, frames, MEL_BINS]` for sound of 16 kHz. The model has no mask, so there are only frames with sound.
    pub fn of(&self, samples: &[f32]) -> Result<Array3<f32>> {
        let frames = samples.len() / HOP;
        let mut features = Array3::zeros((1, frames, MEL_BINS));
        // The first sample has none before it and stays as it is
        let emphasized = |at: usize| samples[at] - if at > 0 { PREEMPHASIS * samples[at - 1] } else { 0.0 };

        let mut input = self.fft.make_input_vec();
        let mut spectrum = self.fft.make_output_vec();
        for frame in 0..frames {
            // The middle of the window is on the sample `frame * HOP`. Outside of the sound is silence.
            input.fill(0.0);
            for (n, weight) in self.window.iter().enumerate() {
                let at = (frame * HOP + n).checked_sub(WINDOW / 2).filter(|at| *at < samples.len());
                input[(FFT_SIZE - WINDOW) / 2 + n] = at.map_or(0.0, |at| weight * emphasized(at));
            }
            self.fft.process(&mut input, &mut spectrum)?;
            for (bin, band) in self.bands.iter().enumerate() {
                let energy: f32 = band.weights.iter().zip(&spectrum[band.first..]).map(|(weight, c)| weight * c.norm_sqr()).sum();
                features[[0, frame, bin]] = (energy + LOG_GUARD).ln();
            }
        }
        normalize(&mut features);
        Ok(features)
    }
}

/// Every band gets the mean 0 and the deviation 1.
fn normalize(features: &mut Array3<f32>) {
    let frames = features.shape()[1] as f64;
    for mut band in features.lanes_mut(ndarray::Axis(1)) {
        let mean = band.iter().map(|x| *x as f64).sum::<f64>() / frames;
        let variance = band.iter().map(|x| (*x as f64 - mean).powi(2)).sum::<f64>() / (frames - 1.0).max(1.0);
        band.mapv_inplace(|x| ((x as f64 - mean) / (variance.sqrt() + DEVIATION_GUARD)) as f32);
    }
}

/// The scale of Slaney: linear up to 1000 Hz, logarithmic above
fn hz_of_mel(mel: f64) -> f64 {
    if mel < 15.0 { mel * 200.0 / 3.0 } else { 1000.0 * ((mel - 15.0) * 6.4f64.ln() / 27.0).exp() }
}

fn mel_of_hz(hz: f64) -> f64 {
    if hz < 1000.0 { hz * 3.0 / 200.0 } else { 15.0 + (hz / 1000.0).ln() * 27.0 / 6.4f64.ln() }
}

/// Triangles between 0 Hz and half of the sample rate, all with the same area
fn bands() -> Vec<Band> {
    let highest = mel_of_hz(SAMPLE_RATE as f64 / 2.0);
    let edges: Vec<f64> = (0..MEL_BINS + 2).map(|n| hz_of_mel(highest * n as f64 / (MEL_BINS + 1) as f64)).collect();
    let weight = |edges: &[f64], bin: usize| {
        let hz = (bin * SAMPLE_RATE) as f64 / FFT_SIZE as f64;
        let height = ((hz - edges[0]) / (edges[1] - edges[0])).min((edges[2] - hz) / (edges[2] - edges[1]));
        (height.max(0.0) * 2.0 / (edges[2] - edges[0])) as f32
    };
    let band = |edges: &[f64]| {
        let weights: Vec<f32> = (0..=FFT_SIZE / 2).map(|bin| weight(edges, bin)).collect();
        let first = weights.iter().position(|weight| *weight > 0.0).unwrap_or(0);
        let end = weights.iter().rposition(|weight| *weight > 0.0).map_or(first, |last| last + 1);
        Band { first, weights: weights[first..end].to_vec() }
    };
    edges.windows(3).map(band).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers are from the formulas of `transformers`, computed apart from this code in double precision.
    #[test]
    fn the_spectrogram_is_the_one_that_the_model_has_learned() {
        let sound: Vec<f32> = (0..1650)
            .map(|n| {
                let n = n as f64;
                (0.5 * (2.0 * PI * (200.0 + n / 4.0) * n / SAMPLE_RATE as f64).sin() + if n % 97.0 == 0.0 { 0.1 } else { 0.0 }) as f32
            })
            .collect();
        let features = Features::new().of(&sound).unwrap();
        assert_eq!(features.shape(), [1, 10, MEL_BINS]);
        for (frame, bin, expected) in [(0, 0, 2.6409), (0, 20, -0.1337), (3, 40, -0.5091), (5, 10, -0.5297), (7, 64, 0.2278), (9, 127, 0.3205), (9, 3, -0.8111)] {
            let found = features[[0, frame, bin]];
            assert!((found - expected).abs() < 0.001, "frame {frame}, bin {bin}: {found} instead of {expected}");
        }
    }

    #[test]
    fn silence_and_very_short_sound_have_no_impossible_numbers() {
        for length in [0, 100, 160, 1_600] {
            let features = Features::new().of(&vec![0.0; length]).unwrap();
            assert_eq!(features.shape()[1], length / HOP);
            assert!(features.iter().all(|x| x.is_finite()));
        }
    }
}
