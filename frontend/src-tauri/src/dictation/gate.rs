//! Which parts of a running dictation a company gets, see `stream`. As with a file: nothing before the first voice, and no
//! long pauses if the user wants it so. But here nobody knows yet how long a pause will be, so its first two seconds go
//! along. What was passed is written down here, and compared with the whole sound at the end.

use super::ahead::Speech;
use super::capture::SAMPLE_RATE;
use super::speech::{self, Care, LONG_PAUSE_MS};
use std::ops::Range;

const RATE: usize = SAMPLE_RATE as usize;
/// Goes along before a voice
const MARGIN: usize = RATE / 5;
/// Goes along after a voice
const PAUSE: usize = LONG_PAUSE_MS as usize * RATE / 1000;
/// So much is known of a pause. A short word stands out from its noise. The VAD also notices a voice only after a moment.
const KNOWN: usize = 5 * RATE;
/// The loudness of the last minute counts, see `speech::peaks`
const MOST_PEAKS: usize = 60 * 50;

pub struct Gate {
    care: Care,
    speech: Speech,
    /// Of what was passed. Before the first voice, of everything: a quiet voice has to be noticed too.
    peaks: Vec<f32>,
    /// The last seconds, as the microphone has sent them
    recent: Vec<f32>,
    /// How many samples were before them
    before: usize,
    has_voice: bool,
    /// So much silence goes before the rest, in samples
    silence: usize,
    /// What was passed, in samples from the start of the dictation
    passed: Vec<Range<usize>>,
}

impl Gate {
    pub fn new(care: Care) -> Self {
        let speech = Speech::new(LONG_PAUSE_MS);
        Self { care, speech, peaks: Vec::new(), recent: Vec::new(), before: 0, has_voice: false, silence: 0, passed: Vec::new() }
    }

    /// How much of the dictation this knows, in samples
    pub fn position(&self) -> usize {
        self.before + self.recent.len()
    }

    /// Whether the last sound was not passed, because it belongs to a long pause
    pub fn is_leaving_out(&self) -> bool {
        self.passed.last().is_some_and(|last| last.end < self.position())
    }

    /// Takes what comes next, at `SAMPLE_RATE`, and returns what has to be sent now. Nothing before the first voice.
    pub fn pass(&mut self, fresh: &[f32]) -> anyhow::Result<Vec<f32>> {
        self.recent.extend_from_slice(fresh);
        if !self.has_voice {
            self.remember(fresh);
        }
        self.speech.follow(&self.louder(fresh))?;
        // Who wants all pauses and says nothing for minutes has a lot of it, which is looked at only once
        let old = self.recent.len().saturating_sub(KNOWN + fresh.len());
        let known = self.before + old;
        let heard = speech::with_short_words(&self.louder(&self.recent[old..]), self.speech.after(known), self.has_voice, true);
        let (mut sound, mut silence) = (Vec::new(), 0);
        if let (Some((begin, _)), false) = (heard.first(), self.has_voice) {
            self.has_voice = true;
            // As in a file: the first word of somebody who speaks at once needs a moment before it, see `speech::cut`
            silence = MARGIN.saturating_sub(known + samples(*begin));
            self.silence = silence;
            // From now on only the voice counts, not the silence before it
            self.peaks.clear();
        }
        if self.care.shortens_pauses {
            for (begin, end) in heard {
                let begin = (known + samples(begin)).saturating_sub(MARGIN);
                sound.extend(self.let_through(begin..samples(end).saturating_add(known + PAUSE)));
            }
        } else if self.has_voice {
            sound = self.let_through(0..usize::MAX);
        }
        if self.has_voice {
            self.remember(&sound);
        }
        if self.has_voice || self.care.shortens_pauses {
            let old = self.recent.len().saturating_sub(KNOWN);
            self.recent.drain(..old);
            self.before += old;
        }
        let sound = if self.care.evens_loudness { self.louder(&sound) } else { sound };
        Ok(if silence > 0 { [vec![0.0; silence], sound].concat() } else { sound })
    }

    /// The end of the dictation: what still has to be sent, and where something was said, in seconds. `None` instead if the
    /// company did not get all of that. `whole` is the dictation at `SAMPLE_RATE`.
    pub fn finish(&mut self, whole: &[f32]) -> anyhow::Result<(Vec<f32>, Option<Vec<(f64, f64)>>)> {
        let sound = self.pass(whole.get(self.position()..).unwrap_or_default())?;
        self.speech.finish()?;
        let said = speech::with_short_words(&speech::louder(whole.to_vec()), self.speech.after(0), false, false);
        let end = whole.len() as f64 / RATE as f64;
        let said: Vec<(f64, f64)> = said.into_iter().map(|(from, to)| (from.max(0.0), to.min(end))).filter(|(from, to)| to > from).collect();
        let is_passed = |(from, to): &(f64, f64)| {
            // The VAD counts in steps of 30 ms
            const NEAR: usize = RATE / 20;
            self.passed.iter().any(|part| part.start <= samples(*from) + NEAR && samples(*to) <= part.end + NEAR)
        };
        let is_all_passed = said.iter().all(is_passed);
        Ok((sound, is_all_passed.then_some(said)))
    }

    /// Where a moment of the dictation is in the sound that was passed, in seconds
    pub fn in_passed(&self, second: f64) -> f64 {
        let at = samples(second);
        let passed = self.passed.iter().map(|part| at.clamp(part.start, part.end) - part.start).sum::<usize>();
        (self.silence + passed) as f64 / RATE as f64
    }

    /// Only what was not passed before
    fn let_through(&mut self, part: Range<usize>) -> Vec<f32> {
        let last = self.passed.last().map_or(0, |last| last.end);
        let part = part.start.max(self.before).max(last)..part.end.min(self.position());
        if part.is_empty() {
            return Vec::new();
        }
        match self.passed.last_mut() {
            Some(last) if last.end == part.start => last.end = part.end,
            _ => self.passed.push(part.clone()),
        }
        self.recent[part.start - self.before..part.end - self.before].to_vec()
    }

    fn remember(&mut self, sound: &[f32]) {
        self.peaks.extend(speech::peaks(sound, SAMPLE_RATE));
        let old = self.peaks.len().saturating_sub(MOST_PEAKS);
        self.peaks.drain(..old);
    }

    /// As loud as it would be in a file, as far as that is known. A sudden loud word must not be cut off at the top.
    fn louder(&self, sound: &[f32]) -> Vec<f32> {
        let loudest = sound.iter().fold(0.0, |loudest: f32, sample| loudest.max(sample.abs()));
        speech::amplify(sound.to_vec(), speech::gain(self.peaks.clone()).min((1.0 / loudest).max(1.0)))
    }
}

/// Infinity is for ever
fn samples(second: f64) -> usize {
    (second.max(0.0) * RATE as f64) as usize
}

#[cfg(test)]
mod tests {
    use super::super::ahead::tests::{hear_sound, speech, word};
    use super::*;
    use crate::audio::audio_processing::resample;

    /// What was passed while the dictation ran, and at its end, and where something was said
    fn through(sound: &[f32], care: Care) -> (Vec<f32>, Gate, Option<Vec<(f64, f64)>>) {
        let mut gate = Gate::new(care);
        let mut passed = Vec::new();
        for fresh in sound[..sound.len() - RATE / 3].chunks(RATE / 5) {
            passed.extend(gate.pass(fresh).unwrap());
        }
        let (rest, said) = gate.finish(sound).unwrap();
        passed.extend(rest);
        (passed, gate, said)
    }

    fn noise(sound: &mut [f32], volume: f32) {
        let mut seed = 1u32;
        for sample in sound {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *sample += ((seed >> 16) as f32 / 32_768.0 - 1.0) * volume;
        }
    }

    #[test]
    fn every_word_is_passed_and_long_pauses_are_not() {
        for volume in [1.0, 0.1] {
            let (sound, said) = speech(&[(4, 0.5), (6, 9.0), (3, 1.5), (5, 30.0), (4, 0.3)]);
            let mut sound = [vec![0.0; 12 * RATE], sound].concat();
            noise(&mut sound, 0.0008);
            sound.iter_mut().for_each(|sample| *sample *= volume);
            let (passed, gate, parts) = through(&sound, Care::default());
            assert_eq!(hear_sound(&passed), said, "{volume}");
            assert_eq!(gate.passed.len(), 3);
            // The silence at the start, and all but some seconds of the two long pauses
            assert!(sound.len() - passed.len() > 40 * RATE, "{}", passed.len() / RATE);
            let parts = parts.expect("everything was passed");
            // The times in what was passed are those of the same words
            let (begin, _) = parts[1];
            assert!(begin > 23.0 && (gate.in_passed(begin) - 0.2).abs() < gate.passed[0].len() as f64 / RATE as f64 + 0.3, "{begin}");
            assert_eq!(gate.in_passed(1000.0), passed.len() as f64 / RATE as f64);
        }
    }

    #[test]
    fn without_a_voice_nothing_is_passed() {
        for care in [Care::default(), Care { shortens_pauses: false, evens_loudness: false }] {
            let mut sound = vec![0.0; 40 * RATE];
            noise(&mut sound, 0.002);
            let (passed, gate, said) = through(&sound, care);
            assert!(passed.is_empty() && gate.passed.is_empty() && said == Some(Vec::new()));
        }
    }

    #[test]
    fn a_short_word_in_a_long_pause_is_passed() {
        let (sentence, said) = speech(&[(20, 6.0)]);
        // It is heard as the word 0, and the VAD misses it
        let short = [&word(0)[..RATE / 10], &vec![0.0; 6 * RATE]].concat();
        let sound = [&sentence[..], &short, &sentence].concat();
        let (passed, _, parts) = through(&sound, Care::default());
        assert_eq!(hear_sound(&passed), [&said[..], &[0], &said].concat());
        assert!(parts.is_some());
    }

    #[test]
    fn a_word_that_was_not_passed_is_noticed() {
        let (sound, _) = speech(&[(20, 6.0), (20, 1.0)]);
        let mut gate = Gate::new(Care::default());
        gate.pass(&sound).unwrap();
        gate.passed.truncate(1);
        assert_eq!(gate.finish(&sound).unwrap().1, None);
        let mut gate = Gate::new(Care::default());
        gate.pass(&sound).unwrap();
        gate.passed[1].start += RATE;
        assert_eq!(gate.finish(&sound).unwrap().1, None);
    }

    #[test]
    fn the_user_can_want_the_sound_as_it_is() {
        let (sound, said) = speech(&[(10, 6.0), (10, 1.0)]);
        let mut sound = [vec![0.0; 8 * RATE], sound].concat();
        sound.iter_mut().for_each(|sample| *sample *= 0.1);
        let (passed, gate, parts) = through(&sound, Care { shortens_pauses: false, evens_loudness: false });
        assert!(passed == sound && gate.passed == [0..sound.len()] && parts.is_some());
        // All pauses, but as loud as always
        let (passed, ..) = through(&sound, Care { shortens_pauses: false, evens_loudness: true });
        assert!(passed.len() == sound.len() && hear_sound(&passed) == said);
        let (passed, ..) = through(&sound, Care { shortens_pauses: true, evens_loudness: false });
        assert!(passed.len() < sound.len() - 10 * RATE && passed.iter().all(|sample| sample.abs() < 0.1));
    }

    #[test]
    fn who_speaks_at_once_has_a_moment_before_the_first_word() {
        let (sound, said) = speech(&[(10, 1.0)]);
        // Without the silence before it
        let sound = &sound[RATE / 2..];
        for care in [Care::default(), Care { shortens_pauses: false, evens_loudness: false }] {
            let (passed, gate, parts) = through(sound, care);
            let first = passed.iter().position(|sample| sample.abs() > 0.01).unwrap();
            assert!((MARGIN..MARGIN + RATE / 20).contains(&first), "{first}");
            assert!(hear_sound(&passed) == said && parts.is_some());
            // The times count it too, but it is no part of the dictation
            assert_eq!((gate.in_passed(0.0), gate.passed[0].start), (0.2, 0));
            assert_eq!(gate.in_passed(1000.0), passed.len() as f64 / RATE as f64);
        }
    }

    #[test]
    fn a_voice_that_is_too_loud_for_the_microphone_is_heard() {
        let device = resample(&speech(&[(12, 0.6)]).0, SAMPLE_RATE, 48_000).unwrap();
        let device: Vec<f32> = device.iter().map(|sample| (sample * 8.0).clamp(-1.0, 1.0)).collect();
        let sound = resample(&device, 48_000, SAMPLE_RATE).unwrap();
        assert!(sound.iter().any(|sample| sample.abs() > 1.0));
        let (passed, _, parts) = through(&sound, Care::default());
        assert!(passed.len() > 5 * RATE && parts.is_some());
        assert_eq!(speech::pieces(&sound, usize::MAX / 2, Care::default()).unwrap().len(), 1);
    }

    #[test]
    fn a_quiet_start_does_not_spoil_a_loud_voice() {
        // Only noise for a while, which alone would be made thirty times as loud
        let mut quiet = vec![0.0; 20 * RATE];
        noise(&mut quiet, 0.01);
        let (voice, _) = speech(&[(12, 1.0)]);
        let voice: Vec<f32> = voice.iter().map(|sample| sample * 2.0).collect();
        let loudest = |sound: &[f32]| sound.iter().fold(0.0, |loudest: f32, sample| loudest.max(sample.abs()));
        let whispered: Vec<f32> = speech(&[(3, 0.5)]).0.iter().map(|sample| sample * 0.05).collect();
        // Nothing is cut off at the top, where the wave would be flat
        for sound in [[&quiet[..], &voice].concat(), [&whispered[..], &voice].concat()] {
            let (passed, _, parts) = through(&sound, Care::default());
            assert!(loudest(&passed) <= 1.0 && passed.len() < 10 * RATE && parts.is_some());
            let flat = passed.windows(3).filter(|part| part.iter().all(|sample| sample.abs() >= 1.0)).count();
            assert_eq!(flat, 0);
        }
    }
}
