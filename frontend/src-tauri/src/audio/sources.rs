//! Tells where a phrase of the live transcript was heard: at the microphone or in the sound of the computer.
//!
//! It compares the levels of both before they are mixed, and changes nothing of the sound. It knows no people: a
//! colleague at the same microphone is the same source. In doubt it is never the microphone alone, because
//! loudspeakers bring the others back into it.

use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Microphone,
    System,
    Both,
}

impl Source {
    /// As the interface gets it
    pub fn name(self) -> &'static str {
        match self {
            Self::Microphone => "microphone",
            Self::System => "system",
            Self::Both => "both",
        }
    }
}

/// There is one level of each sound for this time
const FRAME_MS: usize = 50;
/// Nothing under this is speech: calls send faint noise all the time
const QUIET: f32 = 0.002;
/// Speech is so much louder than the noise around it. The noise is what is there in the quietest tenth of the time.
const ABOVE_NOISE: f32 = 3.0;
const NOISE_FRAMES: usize = 30_000 / FRAME_MS;
/// So long after the others the microphone can still hear them, from loudspeakers, over Bluetooth and in a big room
const ECHO_AFTER: usize = 500 / FRAME_MS;
/// The two sounds do not arrive exactly at the same time, so an echo can even seem to be early
const ECHO_BEFORE: usize = 200 / FRAME_MS;
/// The microphone is turned up for quiet voices, so an echo can be louder than its sound, but hardly more than so much
const LOUDEST_ECHO: f32 = 4.0;
/// An echo gets louder and quieter together with the sound that it comes from
const ECHO_LIKENESS: f32 = 0.6;
/// A phrase belongs to one side if it has so much of it
const MOST: f32 = 0.8;
/// Less is a click or a breath
const FEWEST_FRAMES: usize = 200 / FRAME_MS;
/// Longer phrases are judged by their end
const KEPT_FRAMES: usize = 10 * 60_000 / FRAME_MS;

/// The levels of the last minutes
pub struct Sources {
    /// Samples in one frame
    frame: usize,
    /// Of the microphone and of the system
    levels: VecDeque<(f32, f32)>,
    /// How many are not kept any more
    forgotten: usize,
}

impl Sources {
    pub fn new(sample_rate: u32) -> Self {
        Self { frame: sample_rate as usize * FRAME_MS / 1000, levels: VecDeque::new(), forgotten: 0 }
    }

    /// The next part of both sounds, equally long
    pub fn add(&mut self, microphone: &[f32], system: &[f32]) {
        let levels = microphone.chunks(self.frame).zip(system.chunks(self.frame));
        self.levels.extend(levels.map(|(microphone, system)| (level(microphone), level(system))));
        let excess = self.levels.len().saturating_sub(KEPT_FRAMES);
        self.levels.drain(..excess);
        self.forgotten += excess;
    }

    /// Who is heard between two moments of the recording, where the VAD has found a voice. `None` if that is not clear.
    pub fn of(&self, start_ms: f64, end_ms: f64) -> Option<Source> {
        let index = |ms: f64| (ms as usize / FRAME_MS).saturating_sub(self.forgotten).min(self.levels.len());
        let (start, end) = (index(start_ms), index(end_ms));
        let before = self.levels.range(end.saturating_sub(NOISE_FRAMES)..end);
        let speech = (loudness_of_speech(before.clone().map(|level| level.0)), loudness_of_speech(before.map(|level| level.1)));
        let system = (start..end).filter(|&i| self.levels[i].1 > speech.1).count();
        // A voice over music hardly stands out from it, but its echo does: then the loudness has to tell
        let can_be_echo = |i: usize| {
            let quietest = speech.1.min(self.levels[i].0 / LOUDEST_ECHO);
            let near = i.saturating_sub(ECHO_AFTER)..(i + ECHO_BEFORE + 1).min(self.levels.len());
            self.levels.range(near).any(|level| level.1 > quietest)
        };
        let microphone = (start..end).filter(|&i| self.levels[i].0 > speech.0 && !can_be_echo(i)).count();
        let most = (system + microphone) as f32 * MOST;
        if system.max(microphone) < FEWEST_FRAMES {
            self.only_sound(start, end)
        } else if microphone as f32 >= most {
            Some(Source::Microphone)
        } else if system as f32 >= most && !self.is_talked_over(start, end) {
            Some(Source::System)
        } else {
            Some(Source::Both)
        }
    }

    /// A quiet voice hardly differs from the noise. But if one of the sounds is silent, it must be in the other one.
    fn only_sound(&self, start: usize, end: usize) -> Option<Source> {
        let near = start.saturating_sub(ECHO_AFTER)..(end + ECHO_BEFORE).min(self.levels.len());
        let has_sound = |level: fn(&(f32, f32)) -> f32| self.levels.range(near.clone()).any(|both| level(both) > QUIET);
        match (has_sound(|level| level.0), has_sound(|level| level.1)) {
            (true, false) if start < end => Some(Source::Microphone),
            (false, true) if start < end => Some(Source::System),
            _ => None,
        }
    }

    /// While the computer plays speech, the microphone hears something louder, and it is no echo.
    fn is_talked_over(&self, start: usize, end: usize) -> bool {
        let energy = self.levels.range(start..end).fold((0.0, 0.0), |sum, level| (sum.0 + level.0 * level.0, sum.1 + level.1 * level.1));
        energy.0 > energy.1 && self.likeness(start, end) < ECHO_LIKENESS
    }

    /// How well the levels of the microphone follow those of the system, at the delay where they do it best. At most 1.
    fn likeness(&self, start: usize, end: usize) -> f32 {
        let at_delay = |delay: usize| {
            // `delay` counts from the earliest echo
            let pairs = (start..end).filter_map(|i| {
                let heard = self.levels.get((i + delay).checked_sub(ECHO_BEFORE)?)?;
                Some((heard.0, self.levels[i].1))
            });
            correlation(&pairs.collect::<Vec<_>>())
        };
        (0..=ECHO_BEFORE + ECHO_AFTER).map(at_delay).fold(0.0, f32::max)
    }
}

/// Root mean square
pub fn level(samples: &[f32]) -> f32 {
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
}

fn loudness_of_speech(levels: impl Iterator<Item = f32>) -> f32 {
    let mut levels: Vec<f32> = levels.collect();
    levels.sort_by(f32::total_cmp);
    let noise = levels.get(levels.len() / 10).copied().unwrap_or(0.0);
    (noise * ABOVE_NOISE).max(QUIET)
}

fn correlation(pairs: &[(f32, f32)]) -> f32 {
    let count = pairs.len().max(1) as f32;
    let sums = pairs.iter().fold((0.0, 0.0), |sum, pair| (sum.0 + pair.0, sum.1 + pair.1));
    let means = (sums.0 / count, sums.1 / count);
    let (mut together, mut first, mut second) = (0.0, 0.0, 0.0);
    for pair in pairs {
        let (a, b) = (pair.0 - means.0, pair.1 - means.1);
        together += a * b;
        first += a * a;
        second += b * b;
    }
    if first * second > 0.0 { together / (first * second).sqrt() } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// Something like speech: syllables of different loudness with short gaps, and a pause now and then
    fn speech(seconds: f32, loudness: f32, voice: u32) -> Vec<f32> {
        let mut random = voice.wrapping_mul(2_654_435_761).max(1);
        let mut next = move || {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random as f32 / u32::MAX as f32
        };
        let mut samples = Vec::new();
        while samples.len() < (seconds * RATE as f32) as usize {
            let (length, height) = (0.08 + 0.2 * next(), if next() < 0.15 { 0.0 } else { loudness * (0.4 + next()) });
            let count = (length * RATE as f32) as usize;
            samples.extend((0..count).map(|i| height * (i as f32 / count as f32 * std::f32::consts::PI).sin() * (i as f32 * 0.05).sin()));
        }
        samples.truncate((seconds * RATE as f32) as usize);
        samples
    }

    fn silence(seconds: f32) -> Vec<f32> {
        vec![0.0; (seconds * RATE as f32) as usize]
    }

    fn noise(seconds: f32, loudness: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize).map(|i| loudness * if (i * 7919) % 13 < 6 { 1.0 } else { -1.0 }).collect()
    }

    fn mix(one: &[f32], other: &[f32]) -> Vec<f32> {
        one.iter().zip(other).map(|(a, b)| a + b).collect()
    }

    /// The same sound again, `delay` seconds later
    fn echo(sound: &[f32], delay: f32, loudness: f32) -> Vec<f32> {
        let delay = (delay * RATE as f32) as usize;
        let late = std::iter::repeat(0.0).take(delay).chain(sound.iter().map(|sample| sample * loudness));
        late.take(sound.len()).collect()
    }

    /// Both sounds in the windows of the pipeline, and who is heard in the given seconds
    fn heard(microphone: &[f32], system: &[f32], from: f64, to: f64) -> Option<Source> {
        let mut sources = Sources::new(RATE);
        microphone.chunks(28_800).zip(system.chunks(28_800)).for_each(|(microphone, system)| sources.add(microphone, system));
        sources.of(from * 1000.0, to * 1000.0)
    }

    #[test]
    fn a_voice_belongs_to_where_it_is_heard() {
        let (voice, room) = (speech(6.0, 0.2, 1), noise(6.0, 0.004));
        assert_eq!(heard(&mix(&voice, &room), &silence(6.0), 0.0, 6.0), Some(Source::Microphone));
        assert_eq!(heard(&room, &voice, 0.0, 6.0), Some(Source::System));
        // The VAD has heard somebody in the noise, and only one side has a sound
        assert_eq!(heard(&room, &silence(6.0), 0.0, 6.0), Some(Source::Microphone));
        assert_eq!(heard(&silence(6.0), &room, 0.0, 6.0), Some(Source::System));
        assert_eq!(heard(&room, &room, 0.0, 6.0), None);
        assert_eq!(heard(&silence(6.0), &silence(6.0), 0.0, 6.0), None);
        // The faint noise of a call is nobody
        assert_eq!(heard(&mix(&voice, &room), &noise(6.0, 0.003), 0.0, 6.0), Some(Source::Microphone));
    }

    #[test]
    fn the_others_from_loudspeakers_are_not_the_user() {
        let others = [speech(5.0, 0.2, 2), silence(3.0)].concat();
        for delay in [0.0, 0.12, 0.4] {
            // The microphone is turned up while the user is silent, so an echo can be louder than the sound itself
            for loudness in [0.3, 1.0, 3.0] {
                let microphone = mix(&echo(&others, delay, loudness), &noise(8.0, 0.004));
                assert_eq!(heard(&microphone, &others, 0.0, 5.4), Some(Source::System), "{delay} {loudness}");
                // The end of the echo alone
                assert_ne!(heard(&microphone, &others, 5.0, 6.0), Some(Source::Microphone), "{delay} {loudness}");
            }
        }
        // The sound of the computer can arrive after its echo
        let late = echo(&others, 0.15, 1.0);
        assert_eq!(heard(&others, &late, 0.0, 5.4), Some(Source::System));
    }

    #[test]
    fn a_voice_over_music_from_loudspeakers_is_not_the_user() {
        let voice = speech(40.0, 0.2, 10);
        // The music never stops, so the voice hardly stands out from it. Small loudspeakers do not play its bass.
        let system = mix(&voice, &noise(40.0, 0.15));
        for loudness in [0.3, 1.0, 3.0] {
            let microphone = mix(&echo(&voice, 0.1, loudness), &noise(40.0, 0.004));
            for (from, to) in [(0.0, 5.0), (30.0, 36.0)] {
                assert_ne!(heard(&microphone, &system, from, to), Some(Source::Microphone), "{loudness} {from}");
            }
        }
    }

    #[test]
    fn a_short_answer_after_the_others_is_the_user() {
        let others = [speech(4.0, 0.2, 3), silence(3.0)].concat();
        let answer = [silence(5.0), speech(1.0, 0.2, 4), silence(1.0)].concat();
        let microphone = mix(&mix(&echo(&others, 0.1, 0.8), &answer), &noise(7.0, 0.004));
        assert_eq!(heard(&microphone, &others, 4.7, 6.4), Some(Source::Microphone));
        assert_eq!(heard(&microphone, &others, 0.0, 4.4), Some(Source::System));
    }

    #[test]
    fn a_phrase_of_both_is_given_to_nobody_alone() {
        // One after the other without a pause
        let others = [speech(3.0, 0.2, 5), silence(3.0)].concat();
        let user = [silence(3.0), speech(3.0, 0.2, 6)].concat();
        assert_eq!(heard(&user, &others, 0.0, 6.0), Some(Source::Both));
        // At the same time, and the user is louder
        assert_eq!(heard(&speech(6.0, 0.3, 7), &speech(6.0, 0.1, 8), 0.0, 6.0), Some(Source::Both));
    }

    #[test]
    fn only_the_last_minutes_are_kept_and_their_times_stay_right() {
        let mut sources = Sources::new(RATE);
        for _ in 0..KEPT_FRAMES / 20 + 60 {
            sources.add(&silence(1.0), &silence(1.0));
        }
        assert_eq!((sources.levels.len(), sources.forgotten), (KEPT_FRAMES, 60 * 20));
        let start = (KEPT_FRAMES / 20 + 60) as f64 * 1000.0;
        sources.add(&speech(2.0, 0.2, 9), &silence(2.0));
        assert_eq!(sources.of(start, start + 2000.0), Some(Source::Microphone));
        assert_eq!(sources.of(0.0, 2000.0), None);
        assert_eq!(sources.of(start + 60_000.0, start + 61_000.0), None);
    }
}
