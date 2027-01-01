//! Where somebody speaks in a meeting, and what a model gets of it, with the care that a dictation gets, see
//! `dictation::speech`: a short word that the VAD has missed in a pause is found, and no word is cut at its edge.

use super::sources::Source;
use super::vad::{ContinuousVadProcessor, SpeechSegment};
use crate::dictation::ahead::Speech;
use crate::dictation::speech::{self, LONG_PAUSE_MS};
use crate::effort::Effort;
use anyhow::{anyhow, Result};
use std::borrow::Cow;

const RATE: usize = 16_000;
/// Seconds that are kept around a phrase, besides those that the VAD leaves
const MARGIN: f64 = 0.1;
/// Seconds. What is nearer to a phrase belongs to it. So does the start of the sound: the VAD notices somebody who speaks at
/// once a moment too late.
const NEAR: f64 = 0.5;
/// `SpeechSegment::confidence` of what the VAD has noticed, and of what is only louder than the pause around it.
/// That can be a cough or a door, and models without a VAD of their own invent words for it.
const VOICE: f32 = 0.9;
const LOUD: f32 = 0.5;

/// The phrases of a running recording, as soon as they are over
pub struct LivePhrases {
    rate: u32,
    speech: Speech,
    /// What comes after the last phrase, at `RATE`
    sound: Vec<f32>,
    /// How many samples were before it
    before: usize,
}

impl LivePhrases {
    /// Seconds of a phrase that is understood well enough alone. It ends with its pause.
    const LONG: f64 = 3.0;
    /// So many seconds a shorter one waits for the next words: "Yes." alone is often not understood, or not at all.
    const WAIT: f64 = 1.0;
    /// The VAD tells of a voice so much later than it begins: after 0.25 s, and with the 0.3 s before it
    const UNSURE: f64 = 0.55;
    /// Seconds of a silence that are kept for the next phrase. The noise of the room has to be known to find a word in it.
    const KEPT: f64 = 5.0;

    pub fn new(rate: u32, pause_ms: u32) -> Result<Self> {
        let mut speech = Speech::new(pause_ms);
        // A VAD that does not work has to be known before the recording begins
        speech.follow(&[])?;
        Ok(Self { rate, speech, sound: Vec::new(), before: 0 })
    }

    /// Takes the next sound, and returns the phrases that are over now. `source` tells who is heard between two moments, in
    /// milliseconds: a question and its answer are two phrases.
    pub fn follow(&mut self, samples: &[f32], source: impl Fn(f64, f64) -> Option<Source>) -> Result<Vec<SpeechSegment>> {
        let fresh = ContinuousVadProcessor::resample_to_16k(samples, self.rate)?;
        self.sound.extend_from_slice(&fresh);
        self.speech.follow(&fresh)?;
        Ok(self.take(false, source))
    }

    /// The end of the recording
    pub fn finish(&mut self, source: impl Fn(f64, f64) -> Option<Source>) -> Result<Vec<SpeechSegment>> {
        self.speech.finish()?;
        Ok(self.take(true, source))
    }

    fn take(&mut self, is_end: bool, source: impl Fn(f64, f64) -> Option<Source>) -> Vec<SpeechSegment> {
        let mut speech = self.speech.after(self.before);
        // The end of the last phrase
        speech.retain(|(_, end)| *end > 2.0 * MARGIN);
        if speech.is_empty() {
            self.forget(self.sound.len().saturating_sub(index(Self::KEPT)));
            return Vec::new();
        }
        let is_speaking = speech.last().is_some_and(|(_, end)| end.is_infinite());
        let ends_with_voice = |phrase: &(f64, f64)| speech.iter().any(|(_, end)| *end == phrase.1);
        let is_long = |phrase: &(f64, f64)| phrase.1 - phrase.0 >= Self::LONG;
        let has_time = |phrase: &(f64, f64), next: f64| next - phrase.1 >= if is_long(phrase) { 0.0 } else { Self::WAIT };
        let start = seconds(self.before);
        let source = |part: &(f64, f64)| source((start + part.0.max(0.0)) * 1000.0, (start + part.1) * 1000.0);
        let is_other = |phrase: &(f64, f64), next: &(f64, f64)| source(phrase).zip(source(next)).is_some_and(|(one, other)| one != other);
        let parts = speech::with_short_words(&self.sound, speech.clone(), true, !is_speaking);
        let mut phrases = join(parts, |phrase, next| has_time(phrase, next.0) || next.0 >= phrase.1 && is_other(phrase, next));
        let known = if is_end { f64::INFINITY } else { seconds(self.sound.len()) - Self::UNSURE };
        let is_over = |last: &(f64, f64)| has_time(last, known) || is_long(last) && ends_with_voice(last);
        if phrases.last().is_some_and(|last| is_speaking || !is_over(last)) {
            phrases.pop();
        }
        // Only with a voice in it. The models would get every click of a keyboard.
        phrases.retain(|phrase| speech.iter().any(|voice| voice.0 < phrase.1 && voice.1 > phrase.0));
        let mut done = 0;
        let mut found = Vec::new();
        for phrase in phrases {
            // The VAD leaves 0.4 s after a voice, but the next word can begin after 0.5 s and needs some of it
            let end = if ends_with_voice(&phrase) && !is_end { phrase.1 - MARGIN } else { phrase.1 + MARGIN };
            let part = begin_of(&phrase).max(done)..index(end).min(self.sound.len());
            if !part.is_empty() {
                done = part.end;
                found.push(segment(self.sound[part.clone()].to_vec(), self.before + part.start, VOICE));
            }
        }
        self.forget(done);
        found
    }

    fn forget(&mut self, samples: usize) {
        self.sound.drain(..samples);
        self.before += samples;
    }
}

/// The phrases of a whole recording at `RATE`. All of it is made louder by the same amount, if the voices are very quiet.
/// `go_on` gets the progress in percent and how many phrases there are, and returns false to cancel.
pub fn find(samples: &[f32], mut go_on: impl FnMut(u32, usize) -> bool) -> Result<Vec<SpeechSegment>> {
    /// So much less than in a dictation, and not more than twice as loud: the VAD takes louder music for a voice.
    const LESS: f32 = 5.0;
    const MOST: f32 = 2.0;
    let gain = (speech::gain(speech::peaks(samples, RATE as u32)) / LESS).min(MOST);
    // An hour is 230 MB
    let sound = if gain > 1.0 { Cow::Owned(speech::amplify(samples.to_vec(), gain)) } else { Cow::Borrowed(samples) };
    let mut speech = Speech::new(LONG_PAUSE_MS);
    let mut done = 0;
    for part in sound.chunks(10 * RATE) {
        Effort::Long.run(|| speech.follow(part))?;
        done += part.len();
        if !go_on((done * 100 / sound.len()) as u32, speech.after(0).len()) {
            return Err(anyhow!("VAD processing cancelled"));
        }
    }
    speech.finish()?;
    let voices = speech.after(0);
    if voices.is_empty() {
        return Ok(Vec::new());
    }
    let phrases = join(speech::with_short_words(&sound, voices.clone(), true, true), |phrase, next| next.0 - phrase.1 >= NEAR);
    let cut = |phrase: (f64, f64)| {
        let part = begin_of(&phrase)..index(phrase.1 + MARGIN).min(sound.len());
        let has_voice = voices.iter().any(|voice| voice.0 < phrase.1 && voice.1 > phrase.0);
        segment(sound[part.clone()].to_vec(), part.start, if has_voice { VOICE } else { LOUD })
    };
    Ok(phrases.into_iter().map(cut).collect())
}

/// For models that have no VAD of their own
pub fn has_voice(phrase: &SpeechSegment) -> bool {
    phrase.confidence >= VOICE
}

/// Puts parts together, unless `is_apart` says that the next one does not belong to a phrase.
fn join(parts: Vec<(f64, f64)>, is_apart: impl Fn(&(f64, f64), &(f64, f64)) -> bool) -> Vec<(f64, f64)> {
    let mut phrases: Vec<(f64, f64)> = Vec::new();
    for part in parts {
        match phrases.last_mut() {
            Some(last) if !is_apart(last, &part) => last.1 = last.1.max(part.1),
            _ => phrases.push(part),
        }
    }
    phrases
}

/// The first sample of a phrase
fn begin_of(phrase: &(f64, f64)) -> usize {
    if phrase.0 < NEAR { 0 } else { index(phrase.0 - MARGIN) }
}

fn segment(samples: Vec<f32>, start: usize, confidence: f32) -> SpeechSegment {
    let milliseconds = |samples: usize| seconds(samples) * 1000.0;
    SpeechSegment { start_timestamp_ms: milliseconds(start), end_timestamp_ms: milliseconds(start + samples.len()), samples, confidence }
}

fn seconds(samples: usize) -> f64 {
    samples as f64 / RATE as f64
}

fn index(second: f64) -> usize {
    (second.max(0.0) * RATE as f64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diarization::user::tests::voice;

    /// A room with a voice in these seconds, and short sounds that the VAD takes for nothing
    fn room(length: usize, voices: &[(f64, f64)], words: &[f64]) -> Vec<f32> {
        let noise = (0..).map(|i: usize| if (i * 7919) % 13 < 6 { 0.002 } else { -0.002 });
        let mut sound: Vec<f32> = voice(length, 130.0, 0.05, voices).iter().zip(noise).map(|(voice, noise)| voice + noise).collect();
        for second in words {
            let start = index(*second);
            sound[start..start + RATE / 5].iter_mut().enumerate().for_each(|(i, sample)| *sample += (i as f32 * 0.1).sin() * 0.1);
        }
        sound
    }

    fn times(phrases: &[SpeechSegment]) -> Vec<(f64, f64)> {
        phrases.iter().map(|phrase| (phrase.start_timestamp_ms / 1000.0, phrase.end_timestamp_ms / 1000.0)).collect()
    }

    /// Whether these are the seconds of the phrases, with some sound around each
    fn are_around(phrases: &[SpeechSegment], seconds: &[(f64, f64)]) -> bool {
        let is_around = |((from, to), (start, end)): ((f64, f64), &(f64, f64))| from <= *start && *end <= to && start - from < 0.8 && to - end < 0.8;
        phrases.len() == seconds.len() && times(phrases).into_iter().zip(seconds).all(is_around)
    }

    /// In windows, as the pipeline sends it. With the second at which each phrase was there
    fn live(sound: &[f32]) -> (Vec<SpeechSegment>, Vec<f64>) {
        const WINDOW: usize = RATE * 6 / 10;
        let mut phrases = LivePhrases::new(RATE as u32, 500).unwrap();
        let (mut found, mut told) = (Vec::new(), Vec::new());
        for (i, window) in sound.chunks(WINDOW).enumerate() {
            let new = phrases.follow(window, |_, _| None).unwrap();
            told.extend(new.iter().map(|_| seconds((i + 1) * WINDOW)));
            found.extend(new);
        }
        let last = phrases.finish(|_, _| None).unwrap();
        told.extend(last.iter().map(|_| seconds(sound.len())));
        found.extend(last);
        assert!(phrases.finish(|_, _| None).unwrap().is_empty(), "the end comes more than once");
        for phrase in &found {
            let start = index(phrase.start_timestamp_ms / 1000.0 + 1e-6);
            assert!(phrase.samples == sound[start..start + phrase.samples.len()], "the time does not fit the sound");
        }
        assert!(found.windows(2).all(|pair| pair[0].end_timestamp_ms <= pair[1].start_timestamp_ms), "twice: {:?}", times(&found));
        (found, told)
    }

    #[test]
    fn a_long_phrase_comes_at_once_and_a_short_one_waits_for_the_next() {
        let sound = room(30, &[(2.0, 7.0), (10.0, 11.0), (12.4, 13.4), (20.0, 21.0)], &[]);
        let (phrases, told) = live(&sound);
        assert!(are_around(&phrases, &[(2.0, 7.0), (10.0, 13.4), (20.0, 21.0)]), "{:?}", times(&phrases));
        assert!(told[0] - 7.0 < 1.3 && told[1] - 13.4 < 2.8 && told[2] - 21.0 < 2.8, "{told:?}");
    }

    #[test]
    fn a_word_that_the_vad_misses_belongs_to_the_phrase_near_it() {
        let sound = room(20, &[(3.0, 5.0), (12.0, 16.0)], &[5.9, 11.0]);
        let (phrases, _) = live(&sound);
        assert!(are_around(&phrases, &[(3.0, 6.1), (11.0, 16.0)]), "{:?}", times(&phrases));
        // Alone it can be a cough or a key of the keyboard, and in a silence of minutes nothing piles up
        assert!(live(&room(90, &[], &[5.0, 20.0, 21.0, 70.0])).0.is_empty());
        let (phrases, _) = live(&room(30, &[(3.0, 7.0), (20.0, 24.0)], &[9.0, 17.0, 26.0]));
        assert!(are_around(&phrases, &[(3.0, 7.0), (20.0, 24.0)]), "{:?}", times(&phrases));
    }

    #[test]
    fn a_word_that_is_still_said_is_not_cut() {
        // The pause ends the phrase just when the next word has begun
        for start in [7.45, 7.5, 7.55, 7.6, 7.7, 7.9] {
            let sound = room(14, &[(2.0, 7.0), (start, start + 1.5)], &[]);
            let (phrases, _) = live(&sound);
            let edges: Vec<f64> = times(&phrases).into_iter().flat_map(|(from, to)| [from, to]).collect();
            assert!(edges.iter().all(|edge| *edge <= 2.0 || (7.0..start).contains(edge) || *edge >= start + 1.5), "{start}: {edges:?}");
            assert!(edges.last().unwrap() >= &(start + 1.5));
        }
    }

    #[test]
    fn who_speaks_until_the_stop_is_heard_to_the_end() {
        let sound = room(8, &[(0.0, 1.0), (4.0, 8.0)], &[]);
        let (phrases, _) = live(&sound);
        assert!(are_around(&phrases, &[(0.0, 1.0), (4.0, 8.0)]), "{:?}", times(&phrases));
    }

    #[test]
    fn a_whole_recording_has_every_word() {
        let sound = room(40, &[(0.0, 2.0), (10.0, 14.0), (30.0, 34.0)], &[14.7, 22.0, 38.0]);
        let mut percent = Vec::new();
        let phrases = find(&sound, |done, _| {
            percent.push(done);
            true
        });
        let phrases = phrases.unwrap();
        assert!(are_around(&phrases, &[(0.0, 2.0), (10.0, 14.9), (22.0, 22.2), (30.0, 34.0), (38.0, 38.2)]), "{:?}", times(&phrases));
        // The models that have no VAD do not get what can be a door
        assert_eq!(phrases.iter().map(has_voice).collect::<Vec<_>>(), [true, true, false, true, false]);
        assert_eq!(percent, [25, 50, 75, 100]);
        assert!(find(&sound, |_, _| false).is_err());
        for phrase in &phrases {
            let start = index(phrase.start_timestamp_ms / 1000.0 + 1e-6);
            assert_eq!(phrase.samples, sound[start..start + phrase.samples.len()]);
        }
    }

    #[test]
    fn nobody_speaks_in_noise_and_silence() {
        assert!(find(&room(30, &[], &[3.0, 9.0, 20.0]), |_, _| true).unwrap().is_empty());
        assert!(find(&vec![0.0; 30 * RATE], |_, _| true).unwrap().is_empty());
        assert!(find(&[], |_, _| true).unwrap().is_empty());
    }

    #[test]
    fn very_quiet_voices_are_made_louder_and_others_are_left_as_they_are() {
        let quieter = |by: f32| room(12, &[(2.0, 8.0)], &[]).iter().map(|sample| sample * by).collect::<Vec<_>>();
        let peak = |samples: &[f32]| samples.iter().fold(0.0, |peak: f32, sample| peak.max(sample.abs()));
        let quiet = quieter(0.1);
        let found = find(&quiet, |_, _| true).unwrap();
        assert!(found.len() == 1 && (peak(&found[0].samples) / peak(&quiet) - 2.0).abs() < 0.01, "{}", found.len());
        assert_eq!(peak(&find(&quieter(1.0), |_, _| true).unwrap()[0].samples), peak(&quieter(1.0)));
    }
}
