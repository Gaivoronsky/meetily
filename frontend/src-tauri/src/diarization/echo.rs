//! The microphone of a call without the others, whom it has heard from the loudspeakers.
//!
//! Both sounds are taken apart into short moments and tones. Two people hardly ever have the same tones at the same
//! moment, so a tone of the microphone stays only if it is much louder than the echo usually is there. What is left is
//! the user, also while the others speak, and clear enough to be written down. With headphones there is no echo, and
//! hardly anything is taken away.

use super::Cancelled;
use anyhow::Result;
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

const RATE: usize = 16_000;
/// Samples of one moment. The next one begins in its middle.
const WINDOW: usize = 512;
const STEP: usize = WINDOW / 2;
const TONES: usize = WINDOW / 2 + 1;
/// Most of a voice is here: 190 to 4000 Hz
const VOICE: Range<usize> = 6..130;
/// Moments in ten seconds. Each part is compared with the usual echo in it and in its neighbours: the microphone is
/// turned up and down all the time, and headphones can be taken off.
const PART: usize = 10 * RATE / STEP;
/// The echo is at most so many moments late. The two sounds do not arrive exactly at the same time, so it can even
/// seem to be early.
const LATEST: isize = 40;
const EARLIEST: isize = -4;
/// So much energy of a tone is left in a room after a moment
const REVERBERATION: f32 = 0.65;
/// Hardly any tone of an echo has so many times its usual energy
const ABOVE_ECHO: f32 = 8.0;
/// The energy of a tone that nobody hears
const SILENT: f32 = 0.001;
/// Next to the loudest moment of a tone, everything with so little energy is silent too
const FAINT: f32 = 0.001;
/// With fewer moments the usual echo is not known
const FEWEST: usize = 15;
/// One of the others speaks if so many of the tones are heard
const SPOKEN: f32 = 0.1;
/// The energy of a voice next to that of the noise, which is what is there in the quietest tenth of the time
const ABOVE_NOISE: f32 = 9.0;
/// While others speak, the user is heard if so much of the energy is no echo
const OWN: f32 = 0.35;
/// In moments: shorter gaps belong to the word, shorter sounds are a click or a rest of the echo, and the first and
/// the last sound of a word are faint
const GAP: usize = 18;
const SHORTEST: usize = 11;
const EDGE: usize = 9;

/// The sound of the microphone, silent where it hears only the others. Both are at 16 kHz.
pub fn without_echo(microphone: &[f32], system: &[f32], cancelled: &dyn Fn() -> bool) -> Result<Vec<f32>> {
    let transform = Transform::new();
    let count = microphone.len().div_ceil(STEP) + 1;
    let mut own = vec![0.0; microphone.len()];
    let mut heard: Vec<Heard> = Vec::with_capacity(count);
    // Those of one part and of its neighbours
    let mut moments: VecDeque<Moment> = VecDeque::new();
    let mut first = 0;
    for start in (0..count).step_by(PART) {
        if cancelled() {
            return Err(Cancelled.into());
        }
        moments.drain(..start.saturating_sub(PART) - first);
        first = start.saturating_sub(PART);
        for i in first + moments.len()..(start + 2 * PART).min(count) {
            let system = transform.tones(system, i).iter().map(Complex32::norm_sqr).collect();
            moments.push_back(Moment { microphone: transform.tones(microphone, i), system });
        }
        let echo = usual_echo(&moments, lateness(&moments));
        for i in start..(start + PART).min(count) {
            let mut tones = moments[i - first].microphone.clone();
            let all = energy(&tones);
            for (tone, gain) in tones.iter_mut().zip(gains(&moments, &echo, i - first)) {
                *tone *= gain;
            }
            let spoken = echo[i - first][VOICE].iter().filter(|echo| echo.is_some()).count();
            heard.push(Heard { own: energy(&tones), all, others: spoken as f32 > SPOKEN * VOICE.len() as f32 });
            transform.add_sound(tones, i, &mut own);
        }
    }
    let stays = stays(&heard);
    let gain = |i: usize| if stays[i] { 1.0 } else { 0.0 };
    for (n, sample) in own.iter_mut().enumerate() {
        let part = (n % STEP) as f32 / STEP as f32;
        *sample *= gain(n / STEP) * (1.0 - part) + gain(n / STEP + 1) * part;
    }
    Ok(own)
}

/// What both sounds have at one moment
struct Moment {
    microphone: Vec<Complex32>,
    /// Only the energy of each tone
    system: Vec<f32>,
}

/// Energies of the microphone, without the echo and with it
struct Heard {
    own: f32,
    all: f32,
    /// Whether one of the others is heard
    others: bool,
}

fn energy(tones: &[Complex32]) -> f32 {
    tones[VOICE].iter().map(Complex32::norm_sqr).sum()
}

struct Transform {
    forward: Arc<dyn RealToComplex<f32>>,
    back: Arc<dyn ComplexToReal<f32>>,
    /// Fades in and out, so that the moments add up to the sound again
    fade: Vec<f32>,
}

impl Transform {
    fn new() -> Self {
        let mut planner = RealFftPlanner::new();
        let fade = (0..WINDOW).map(|n| (std::f32::consts::PI * n as f32 / WINDOW as f32).sin()).collect();
        Self { forward: planner.plan_fft_forward(WINDOW), back: planner.plan_fft_inverse(WINDOW), fade }
    }

    /// The middle of moment `i` is the sample `i * STEP`
    fn tones(&self, samples: &[f32], i: usize) -> Vec<Complex32> {
        let sample = |n: usize| (i * STEP + n).checked_sub(STEP).and_then(|at| samples.get(at)).copied().unwrap_or(0.0);
        let mut sound: Vec<f32> = self.fade.iter().enumerate().map(|(n, fade)| fade * sample(n)).collect();
        let mut tones = self.forward.make_output_vec();
        self.forward.process(&mut sound, &mut tones).expect("both have the length of the window");
        tones
    }

    fn add_sound(&self, mut tones: Vec<Complex32>, i: usize, samples: &mut [f32]) {
        let mut sound = self.back.make_output_vec();
        // The first and the last one have no phase, and a gain does not give them one
        self.back.process(&mut tones, &mut sound).expect("both have the length of the window");
        for (n, (value, fade)) in sound.iter().zip(&self.fade).enumerate() {
            if let Some(sample) = (i * STEP + n).checked_sub(STEP).and_then(|at| samples.get_mut(at)) {
                *sample += value * fade / WINDOW as f32;
            }
        }
    }
}

/// By how many moments the echo is late: there the microphone gets louder and quieter together with the system.
fn lateness(moments: &VecDeque<Moment>) -> isize {
    let changes = |energy: fn(&Moment) -> f32| -> Vec<f32> {
        let levels: Vec<f32> = moments.iter().map(|moment| (energy(moment) + SILENT * SILENT).ln()).collect();
        levels.windows(2).map(|two| two[1] - two[0]).collect()
    };
    let microphone = changes(|moment| moment.microphone.iter().map(Complex32::norm_sqr).sum());
    let system = changes(|moment| moment.system.iter().sum());
    let likeness = |late: isize| {
        let (from, before) = (late.max(0) as usize, (-late).max(0) as usize);
        let pairs = microphone.iter().skip(from).zip(system.iter().skip(before));
        let (both, one, other) = pairs.fold((0.0, 0.0, 0.0), |sum, (a, b)| (sum.0 + a * b, sum.1 + a * a, sum.2 + b * b));
        both / (one * other + SILENT).sqrt()
    };
    (EARLIEST..=LATEST).max_by(|a, b| likeness(*a).total_cmp(&likeness(*b))).unwrap_or(0)
}

/// The energy that the echo usually has in each tone at each moment, and nothing where none of the others is heard
fn usual_echo(moments: &VecDeque<Moment>, late: isize) -> Vec<Vec<Option<f32>>> {
    let mut left = vec![0.0f32; TONES];
    let mut sources: Vec<Vec<f32>> = Vec::with_capacity(moments.len());
    for i in 0..moments.len() as isize {
        // The echo hardly ever begins together with a moment
        for source in [i - late, i - late + 1].into_iter().filter_map(|at| moments.get(usize::try_from(at).ok()?)) {
            left.iter_mut().zip(&source.system).for_each(|(left, energy)| *left = left.max(*energy));
        }
        sources.push(left.clone());
        left.iter_mut().for_each(|left| *left *= REVERBERATION);
    }

    let loudest = |tone: usize| sources.iter().map(|source| source[tone]).fold(0.0, f32::max);
    let faintest: Vec<f32> = (0..TONES).map(|tone| (loudest(tone) * FAINT).max(SILENT)).collect();
    // How much of it the microphone usually hears
    let usual: Vec<f32> = (0..TONES).map(|tone| {
        let heard = moments.iter().zip(&sources).filter(|(_, source)| source[tone] > faintest[tone]);
        let mut parts: Vec<f32> = heard.map(|(moment, source)| moment.microphone[tone].norm_sqr() / source[tone]).collect();
        let middle = parts.len() / 2;
        if parts.len() < FEWEST { 0.0 } else { *parts.select_nth_unstable_by(middle, f32::total_cmp).1 }
    }).collect();
    let smooth = |tone: usize| {
        let near = &usual[tone.saturating_sub(2)..(tone + 3).min(TONES)];
        near.iter().sum::<f32>() / near.len() as f32
    };
    let usual: Vec<f32> = (0..TONES).map(smooth).collect();
    let echo = |(tone, source): (usize, &f32)| (*source > faintest[tone]).then(|| source * usual[tone]);
    sources.iter().map(|source| source.iter().enumerate().map(echo).collect()).collect()
}

/// How much of each tone stays. A voice is never in one tone or in one moment alone, so the neighbours count too.
fn gains(moments: &VecDeque<Moment>, echo: &[Vec<Option<f32>>], i: usize) -> Vec<f32> {
    let is_own = |i: usize, tone: usize| moments[i].microphone[tone].norm_sqr() > ABOVE_ECHO * echo[i][tone].unwrap_or(0.0);
    let near = |i: usize, end: usize| i.saturating_sub(1)..(i + 2).min(end);
    let gain = |tone: usize| {
        if echo[i][tone].is_none() {
            return 1.0;
        }
        let around = near(i, echo.len()).flat_map(|i| near(tone, TONES).map(move |tone| (i, tone)));
        let (own, all) = around.fold((0, 0), |(own, all), (i, tone)| (own + usize::from(is_own(i, tone)), all + 1));
        (own as f32 / all as f32).powf(1.5)
    };
    (0..TONES).map(gain).collect()
}

/// Which moments are kept: none of those where only the others are heard
fn stays(heard: &[Heard]) -> Vec<bool> {
    let mut levels: Vec<f32> = heard.iter().map(|moment| moment.all).collect();
    levels.sort_by(f32::total_cmp);
    let noise = levels.get(levels.len() / 10).map_or(0.0, |level| level * ABOVE_NOISE).max(SILENT);
    let is_user = |moment: &Heard| moment.own > noise && (!moment.others || moment.own > OWN * moment.all);

    // The words of the user, and in how many moments they are heard
    let mut words: Vec<(Range<usize>, usize)> = Vec::new();
    for i in (0..heard.len()).filter(|&i| is_user(&heard[i])) {
        match words.last_mut() {
            Some((word, count)) if i - word.end <= GAP => (word.end, *count) = (i + 1, *count + 1),
            _ => words.push((i..i + 1, 1)),
        }
    }
    let mut stays: Vec<bool> = heard.iter().map(|moment| !moment.others).collect();
    for (word, _) in words.into_iter().filter(|(_, count)| *count >= SHORTEST) {
        stays[word.start.saturating_sub(EDGE)..(word.end + EDGE).min(heard.len())].fill(true);
    }
    stays
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hiss(seconds: usize, loudness: f32) -> Vec<f32> {
        let mut random = 1u32;
        let mut next = || {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (random >> 8) as f32 / (1 << 23) as f32 - 1.0
        };
        (0..seconds * RATE).map(|_| loudness * next()).collect()
    }

    #[test]
    fn without_loudspeakers_the_sound_stays_as_it_is() {
        // Longer than one part, and not a whole number of moments
        let sound = hiss(25, 0.1)[..24 * RATE + 77].to_vec();
        let same = without_echo(&sound, &vec![0.0; sound.len()], &|| false).unwrap();
        assert_eq!(same.len(), sound.len());
        assert!(sound.iter().zip(&same).all(|(before, after)| (before - after).abs() < 1e-4));
        assert!(without_echo(&[], &[], &|| false).unwrap().is_empty());
    }

    #[test]
    fn an_echo_alone_leaves_silence() {
        // Of a sound that comes and goes, louder than it was, and a fifth of a second later
        let system: Vec<f32> = hiss(25, 0.1).iter().enumerate().map(|(i, sample)| if i / 5000 % 3 == 0 { *sample } else { 0.0 }).collect();
        let late = RATE / 5;
        let microphone: Vec<f32> = (0..system.len()).map(|i| if i >= late { 1.5 * system[i - late] } else { 0.0 }).collect();
        let left = without_echo(&microphone, &system, &|| false).unwrap();
        let energy = |samples: &[f32]| samples.iter().map(|sample| sample * sample).sum::<f32>();
        assert!(energy(&left) < 0.01 * energy(&microphone), "{} {}", energy(&left), energy(&microphone));
    }
}
