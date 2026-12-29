//! Writes the finished parts of a long dictation while the user still speaks, so that only its end is left after the stop.
//!
//! The sound is cut only in a real pause, and never into pieces that are too short for a model. One VAD follows the whole
//! dictation, also after the stop: one that begins at a border would miss the first words after it. So nothing is lost or
//! written twice, and the text is as good as if everything was written at the end. If something changes meanwhile,
//! everything is written at the end.

use super::capture::{Listener, SAMPLE_RATE};
use super::modes::Mode;
use super::speech::{self, Care, Heard, Piece, Told, LEAD, LEAD_SECONDS, LONGEST_PIECE, LONG_PAUSE_MS, SILENCE};
use crate::audio::audio_processing::resample;
use crate::audio::vad::ContinuousVadProcessor;
use std::sync::{Arc, Weak};
use std::time::Duration;
use tauri::{AppHandle, Runtime};
use tokio::sync::Mutex;

const RATE: usize = SAMPLE_RATE as usize;
/// Less is written quickly enough after the stop. Then this does nothing.
pub const LONG_SECONDS: usize = 30;
/// So much new sound is looked at together
const LOOK_SECONDS: usize = 5;
/// As between two sentences, but not after every comma. The VAD leaves at least 0.3 s of it for the search of a border.
const PAUSE_MS: u32 = 1000;
/// A model understands less in a shorter piece
const SHORTEST_PIECE: usize = 10 * RATE;
/// The VAD needs a while for quiet speech, so nobody knows yet whether the last seconds are a pause
const UNSURE: f64 = 2.0;

/// What is written of a running dictation, and what is not yet
pub struct Ahead {
    open: Open,
    texts: Vec<Heard>,
    /// `None` before the first text
    told: Option<Told>,
    work: Duration,
}

/// Empty when it was taken. Then, or when it is dropped, the writing ends.
pub type Shared = Arc<Mutex<Option<Ahead>>>;

impl Ahead {
    /// `earlier`: from the microphones before, at `SAMPLE_RATE`
    pub fn new(rate: u32, earlier: Vec<f32>, care: Care) -> Self {
        Self { open: Open::new(rate, earlier, care), texts: Vec::new(), told: None, work: Duration::ZERO }
    }

    /// Returns false if this was written in another way than the texts before.
    pub fn add(&mut self, texts: Vec<Heard>, told: Told, work: Duration) -> bool {
        let is_same = self.fits(&told);
        self.texts.extend(texts);
        self.told = Some(told);
        self.work += work;
        is_same
    }

    /// Whether the rest is written by the same model, in the same language and with the same words
    pub fn fits(&self, told: &Told) -> bool {
        self.told.as_ref().is_none_or(|own| own == told)
    }

    /// Whether a part of the dictation is done. Before that there is nothing to win.
    pub fn is_begun(&self) -> bool {
        self.open.before > 0
    }

    /// What was done with the sound of the texts. The rest has to be treated in the same way.
    pub fn care(&self) -> Care {
        self.open.care
    }

    pub fn has_texts(&self) -> bool {
        !self.texts.is_empty()
    }

    pub fn work(&self) -> Duration {
        self.work
    }

    pub fn into_texts(self) -> Vec<Heard> {
        self.texts
    }

    /// The pieces that are left. `samples`: the whole dictation at `SAMPLE_RATE`
    pub fn rest(&mut self, samples: &[f32]) -> anyhow::Result<Vec<Piece>> {
        self.open.rest(samples)
    }
}

/// Whether a dictation in this mode can be written in parts. A company gets the sound in another way, see `stream`,
/// speakers are found in the whole sound, and that of the Mac is added at the end.
pub fn is_possible(mode: &Mode) -> bool {
    speech::is_local(mode) && !mode.speakers && !mode.system_sound
}

/// Whether what was written in one mode can stand in the other one
pub fn is_same_voice(one: &Mode, other: &Mode) -> bool {
    is_possible(one) && is_possible(other) && one.voice_model == other.voice_model && one.language == other.language
}

/// Follows the microphone
pub struct Writer {
    listener: Listener,
    ahead: Weak<Mutex<Option<Ahead>>>,
}

impl Writer {
    pub fn new(listener: Listener, earlier: Vec<f32>, care: Care) -> (Self, Shared) {
        let ahead = Arc::new(Mutex::new(Some(Ahead::new(listener.rate(), earlier, care))));
        (Self { listener, ahead: Arc::downgrade(&ahead) }, ahead)
    }

    /// Writes the next part if there is one. `None` if nothing more is written before the stop.
    pub async fn step<R: Runtime>(mut self, app: &AppHandle<R>, mode: &Mode, words: &[String]) -> Option<Self> {
        // Who takes the texts after the stop waits for the part that is being written
        let mut shared = self.ahead.upgrade()?.lock_owned().await;
        let mut ahead = shared.take()?;
        let looked = tokio::task::spawn_blocking(move || {
            let closed = self.listener.fresh().map(|fresh| {
                ahead.open.add(&fresh);
                ahead.open.close()
            });
            (self, ahead, closed)
        });
        // If this fails, `shared` stays empty, and everything is written after the stop
        let (writer, mut ahead, closed) = looked.await.ok()?;
        let Some(closed) = closed else {
            // The dictation is over, and its rest is written with what is known until now
            *shared = Some(ahead);
            return None;
        };
        let is_going_on = match closed {
            Ok(pieces) if pieces.is_empty() => true,
            Ok(pieces) => speech::write_part(app, pieces, mode, words, &mut ahead).await,
            Err(e) => {
                log::warn!("The pauses of a running dictation are not found: {}", e);
                false
            }
        };
        if is_going_on {
            *shared = Some(ahead);
        }
        is_going_on.then_some(writer)
    }
}

/// The sound that is not written yet
struct Open {
    /// What was there before this microphone, until it is looked at
    earlier: Vec<f32>,
    fresh: Fresh,
    /// At `SAMPLE_RATE`, as the device has sent it
    sound: Vec<f32>,
    /// How many samples were before it
    before: usize,
    /// Whether somebody spoke in them
    is_speech_before: bool,
    /// Of everything until now. All of it gets the same loudness: in a silent part alone the noise would become speech.
    peaks: Vec<f32>,
    /// What the models get, as in `speech::pieces`
    speech: Speech,
    /// The same with a border at every real pause
    sentences: Speech,
    care: Care,
}

impl Open {
    fn new(rate: u32, earlier: Vec<f32>, care: Care) -> Self {
        let fresh = Fresh::new(rate);
        let (speech, sentences) = (Speech::new(LONG_PAUSE_MS), Speech::new(PAUSE_MS));
        let peaks = speech::peaks(&earlier, SAMPLE_RATE);
        Self { earlier, fresh, sound: Vec::new(), before: 0, is_speech_before: false, peaks, speech, sentences, care }
    }

    fn add(&mut self, samples: &[f32]) {
        self.peaks.extend(speech::peaks(samples, self.fresh.rate as u32));
        self.fresh.add(samples);
    }

    /// Takes everything up to the last good pause. Nothing if it is too early, or if nobody spoke before the pause.
    fn close(&mut self) -> anyhow::Result<Vec<Piece>> {
        let waiting = seconds(self.earlier.len()) + self.fresh.seconds();
        if waiting < LOOK_SECONDS as f64 || seconds(self.sound.len()) + waiting < LONG_SECONDS as f64 {
            return Ok(Vec::new());
        }
        let mut fresh = std::mem::take(&mut self.earlier);
        fresh.extend(self.fresh.take(1)?);
        self.sound.extend_from_slice(&fresh);
        let gain = speech::gain(self.peaks.clone());
        let fresh = speech::amplify(fresh, gain);
        self.speech.follow(&fresh)?;
        self.sentences.follow(&fresh)?;
        let sound = speech::amplify(self.sound.clone(), gain);
        let speech = self.speech.after(self.before);
        for border in borders(&sound, &self.sentences.after(self.before)).into_iter().rev().take_while(|border| *border >= SHORTEST_PIECE) {
            let part = &sound[..border];
            let speech = speech.iter().copied().filter(|(begin, _)| *begin < seconds(border)).collect();
            let speech = speech::with_short_words(part, speech, self.is_speech_before, true);
            let pieces = speech::cut(part, &self.sound[..border], &speech, LONGEST_PIECE, self.care);
            if pieces.last().is_some_and(|last| last.samples.len() < SHORTEST_PIECE) {
                continue;
            }
            let second = seconds(self.before);
            self.sound.drain(..border);
            self.before += border;
            self.is_speech_before |= !pieces.is_empty();
            return Ok(pieces.into_iter().map(|piece| piece.later(second)).collect());
        }
        Ok(Vec::new())
    }

    fn rest(&mut self, samples: &[f32]) -> anyhow::Result<Vec<Piece>> {
        let gain = speech::gain(speech::peaks(samples, SAMPLE_RATE));
        let after = |start: usize| speech::amplify(samples.get(start..).unwrap_or_default().to_vec(), gain);
        self.speech.follow(&after(self.before + self.sound.len()))?;
        self.speech.finish()?;
        let sound = after(self.before);
        let speech = speech::with_short_words(&sound, self.speech.after(self.before), self.is_speech_before, false);
        let pieces = speech::cut(&sound, samples.get(self.before..).unwrap_or_default(), &speech, LONGEST_PIECE, self.care);
        Ok(pieces.into_iter().map(|piece| piece.later(seconds(self.before))).collect())
    }
}

/// Where somebody speaks, from the start of the dictation
pub struct Speech {
    pause_ms: u32,
    /// `None` before the first sound: most dictations are short
    vad: Option<ContinuousVadProcessor>,
    /// In milliseconds, with the silence before the first sound
    found: Vec<(f64, f64)>,
}

impl Speech {
    pub fn new(pause_ms: u32) -> Self {
        Self { pause_ms, vad: None, found: Vec::new() }
    }

    pub fn follow(&mut self, sound: &[f32]) -> anyhow::Result<()> {
        let vad = match &mut self.vad {
            Some(vad) => vad,
            None => {
                let vad = self.vad.insert(ContinuousVadProcessor::new(SAMPLE_RATE, self.pause_ms)?);
                // There is no speech in it
                vad.process_audio(&LEAD)?;
                vad
            }
        };
        self.found.extend(vad.process_audio(sound)?.iter().map(|part| (part.start_timestamp_ms, part.end_timestamp_ms)));
        Ok(())
    }

    pub fn finish(&mut self) -> anyhow::Result<()> {
        let last = self.vad.as_mut().map(ContinuousVadProcessor::flush).transpose()?;
        self.found.extend(last.iter().flatten().map(|part| (part.start_timestamp_ms, part.end_timestamp_ms)));
        Ok(())
    }

    /// In seconds after this sample. What is still being said has no end.
    pub fn after(&self, start: usize) -> Vec<(f64, f64)> {
        let now = self.vad.as_ref().and_then(ContinuousVadProcessor::speaking_since_ms).map(|since| (since, f64::INFINITY));
        let relative = |ms: f64| ms / 1000.0 - LEAD_SECONDS - seconds(start);
        let all = self.found.iter().copied().chain(now).map(|(begin, end)| (relative(begin), relative(end)));
        all.filter(|(_, end)| *end > 0.0).collect()
    }
}

/// What the device has sent since the last look. It is brought to `SAMPLE_RATE` part by part, but as well as at once: each
/// part has a moment more at both sides, and begins where both rates have a sample.
pub struct Fresh {
    rate: usize,
    samples: Vec<f32>,
    /// How many of them are only the moment before the next part
    known: usize,
}

impl Fresh {
    pub fn new(rate: u32) -> Self {
        Self { rate: rate as usize, samples: Vec::new(), known: 0 }
    }

    pub fn add(&mut self, samples: &[f32]) {
        self.samples.extend_from_slice(samples);
    }

    fn seconds(&self) -> f64 {
        (self.samples.len() - self.known) as f64 / self.rate as f64
    }

    /// Only full seconds, or full `parts` of one: 1 or 10. The rest waits.
    pub fn take(&mut self, parts: usize) -> anyhow::Result<Vec<f32>> {
        // Some rates have no sample at every tenth of a second
        let parts = if self.rate % parts == 0 { parts } else { 1 };
        let (edge, step) = (self.rate / 5, self.rate / parts);
        let ready = (self.samples.len() - self.known).saturating_sub(edge) / step;
        if ready == 0 {
            return Ok(Vec::new());
        }
        let end = self.known + ready * step;
        let sound = resample(&self.samples[..end + edge], self.rate as u32, SAMPLE_RATE)?;
        let begin = self.known * RATE / self.rate;
        self.known = edge.min(end);
        self.samples.drain(..end - self.known);
        Ok(sound[begin..begin + ready * RATE / parts].to_vec())
    }
}

fn seconds(samples: usize) -> f64 {
    samples as f64 / RATE as f64
}

/// The quietest moment of each pause, also of the one at the end
fn borders(sound: &[f32], sentences: &[(f64, f64)]) -> Vec<usize> {
    let index = |second: f64| (second.max(0.0) * RATE as f64) as usize;
    let begins = std::iter::once(0).chain(sentences.iter().map(|(_, end)| index(*end)));
    let ends = sentences.iter().map(|(begin, _)| index(*begin)).chain([index(seconds(sound.len()) - UNSURE)]);
    begins.zip(ends).filter_map(|(begin, end)| Some(begin + quietest(sound.get(begin..end)?)?)).collect()
}

/// Near its end, so that a long pause belongs to the part before. So much silence is around it that no word is touched.
fn quietest(pause: &[f32]) -> Option<usize> {
    const WINDOW: usize = RATE * 3 / 10;
    let skipped = pause.len().saturating_sub(2 * RATE);
    let pause = &pause[skipped..];
    let loudness = |at: usize| (pause[at..at + WINDOW].iter().map(|sample| sample * sample).sum::<f32>() / WINDOW as f32).sqrt();
    let all = (0..=pause.len().checked_sub(WINDOW)?).step_by(RATE / 100).map(|at| (at, loudness(at)));
    let (at, loudness) = all.min_by(|one, other| one.1.total_cmp(&other.1))?;
    (loudness <= SILENCE).then_some(skipped + at + WINDOW / 2)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Each word has its own length, by which it is known again. A cut or doubled one would have another.
    const SHORTEST_WORD: f64 = 0.2;
    const STEP: f64 = 0.02;
    const WORDS: usize = 20;

    /// A vowel that the VAD notices at once: overtones of a voice that goes up and down, loud near the formants
    pub fn word(number: usize) -> Vec<f32> {
        const VOWELS: [[f32; 3]; 5] =
            [[730.0, 1090.0, 2440.0], [270.0, 2290.0, 3010.0], [530.0, 1840.0, 2480.0], [570.0, 840.0, 2410.0], [300.0, 870.0, 2240.0]];
        let length = ((SHORTEST_WORD + number as f64 * STEP) * RATE as f64) as usize;
        let near = |tone: f32| VOWELS[number % 5].iter().zip([1.0, 0.6, 0.36]).map(|(formant, part)| part / (1.0 + ((tone - formant) / 90.0).powi(2))).sum::<f32>();
        let mut phase = 0.0;
        let sample = |at: usize| {
            let time = at as f32 / RATE as f32;
            let height = 200.0 * (1.0 + 0.1 * (time * 9.0).sin());
            phase = (phase + height / RATE as f32) % 1.0;
            let voice: f32 = (1..20).map(|overtone| overtone as f32).map(|n| near(n * height) * (std::f32::consts::TAU * phase * n).cos()).sum();
            0.15 * voice * (time / 0.02).min(1.0) * (0.7 + 0.3 * (time * 30.0).sin())
        };
        (0..length).map(sample).collect()
    }

    /// Sentences of some words with a pause after each of them, in seconds. Returns the sound and the numbers of its words.
    pub fn speech(sentences: &[(usize, f64)]) -> (Vec<f32>, Vec<usize>) {
        let words_of_voice: Vec<_> = (0..WORDS).map(word).collect();
        let (mut sound, mut said) = (vec![0.0; RATE / 2], Vec::new());
        for (words, pause) in sentences {
            for _ in 0..*words {
                let number = (said.len() * 7) % WORDS;
                sound.extend_from_slice(&words_of_voice[number]);
                sound.extend(vec![0.0; RATE / 8]);
                said.push(number);
            }
            sound.extend(vec![0.0; (pause * RATE as f64) as usize]);
        }
        (sound, said)
    }

    /// Instead of a model
    fn hear(pieces: &[Piece]) -> Vec<usize> {
        pieces.iter().flat_map(|piece| hear_sound(&piece.samples)).collect()
    }

    /// The same of a sound that is there at once
    pub fn hear_sound(sound: &[f32]) -> Vec<usize> {
        let mut heard = Vec::new();
        // The tone is 0 for moments, but not for so long
        let still = SAMPLE_RATE as usize / 50;
        let loud: Vec<usize> = sound.iter().enumerate().filter(|(_, sample)| sample.abs() > 0.01).map(|(at, _)| at).collect();
        let Some(&(mut begin)) = loud.first() else { return heard };
        for (at, next) in loud.iter().zip(loud[1..].iter().chain([&usize::MAX])) {
            if next - at > still {
                let length = (at - begin) as f64 / SAMPLE_RATE as f64;
                heard.push(((length - SHORTEST_WORD) / STEP).round() as usize);
                begin = *next;
            }
        }
        heard
    }

    /// As `Writer` and `speech::transcribe` do it: what is closed while the sound comes in, the borders, and what is left
    fn in_parts(sound: &[f32]) -> (Vec<Piece>, Vec<usize>, Vec<Piece>) {
        after_another_microphone(sound, 0)
    }

    /// The same, but the first samples have come from another microphone
    fn after_another_microphone(sound: &[f32], earlier: usize) -> (Vec<Piece>, Vec<usize>, Vec<Piece>) {
        with_care(sound, earlier, Care::default())
    }

    fn with_care(sound: &[f32], earlier: usize, care: Care) -> (Vec<Piece>, Vec<usize>, Vec<Piece>) {
        let mut open = Open::new(SAMPLE_RATE, sound[..earlier].to_vec(), care);
        let (mut closed, mut borders) = (Vec::new(), Vec::new());
        for fresh in sound[earlier..].chunks(RATE / 2) {
            open.add(fresh);
            closed.extend(open.close().unwrap());
            if borders.last().copied().unwrap_or_default() < open.before {
                borders.push(open.before);
            }
        }
        (closed, borders, open.rest(sound).unwrap())
    }

    fn whole(sound: &[f32]) -> Vec<Piece> {
        speech::pieces(sound, LONGEST_PIECE, Care::default()).unwrap()
    }

    /// The same numbers every time, from 0 to `most`
    fn chance(seed: &mut u64, most: u64) -> u64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*seed >> 33) % (most + 1)
    }

    #[test]
    fn no_word_is_lost_or_doubled_at_a_border() {
        for number in 1..=4 {
            let mut seed = number;
            let sentences: Vec<_> = (0..18).map(|_| (3 + chance(&mut seed, 12) as usize, 0.2 + chance(&mut seed, 28) as f64 / 10.0)).collect();
            let (mut sound, said) = speech(&sentences);
            // Some lean back after a while, and no room is silent
            let (half, volume) = (sound.len() / 2, if number % 2 == 0 { 0.3 } else { 1.0 });
            sound[half..].iter_mut().for_each(|sample| *sample *= volume);
            sound.iter_mut().for_each(|sample| *sample += (chance(&mut seed, 2000) as f32 / 1000.0 - 1.0) * 0.001);
            let (closed, borders, rest) = in_parts(&sound);
            let heard = [hear(&closed), hear(&rest)].concat();
            assert_eq!(heard, hear(&whole(&sound)), "{number}");
            // The VAD can notice a first word late, but then it does so in the whole sound too
            assert!(heard.len() + 1 >= said.len(), "{number}: {} of {}", heard.len(), said.len());
            assert!(borders.len() >= 2, "{borders:?}");
            for border in &borders {
                assert!(sound[border - RATE / 7..border + RATE / 7].iter().all(|sample| sample.abs() < 0.002), "not in a pause: {border}");
            }
            assert!(closed.iter().all(|piece| (SHORTEST_PIECE..=LONGEST_PIECE + 4 * RATE).contains(&piece.samples.len())));
            // One look later there would be another part
            let left: usize = rest.iter().map(|piece| piece.samples.len()).sum();
            assert!(left < 60 * RATE, "{left}");
            // The times are those of the whole sound
            let speech: Vec<_> = closed.iter().chain(&rest).flat_map(|piece| piece.speech.clone()).collect();
            assert!(speech.windows(2).all(|pair| pair[0].1 <= pair[1].0 + 0.01), "{speech:?}");
            let end = whole(&sound).last().unwrap().speech.last().unwrap().1;
            assert!((speech.last().unwrap().1 - end).abs() < 0.1);
        }
    }

    #[test]
    fn a_headset_that_takes_over_changes_nothing() {
        let (sound, said) = speech(&[(8, 1.5); 24]);
        for earlier in [1, 2 * RATE + 77, 20 * RATE, LONG_SECONDS * RATE - 1] {
            let (closed, borders, rest) = after_another_microphone(&sound, earlier);
            assert!(borders.len() >= 2, "{earlier}: {borders:?}");
            assert_eq!([hear(&closed), hear(&rest)].concat(), said, "{earlier}");
        }
    }

    #[test]
    fn a_short_dictation_is_written_at_once() {
        let (mut sound, said) = speech(&[(10, 1.5); 4]);
        assert!(sound.len() < 29 * RATE);
        sound.resize(29 * RATE, 0.0);
        let (closed, borders, rest) = in_parts(&sound);
        assert!(closed.is_empty() && borders.is_empty());
        assert!(hear(&rest) == said && rest == whole(&sound));
    }

    #[test]
    fn without_a_real_pause_nothing_is_cut() {
        let (sound, said) = speech(&[(12, 0.4); 12]);
        assert!(sound.len() > 60 * RATE);
        let (closed, borders, rest) = in_parts(&sound);
        assert!(closed.is_empty() && borders.is_empty());
        assert!(hear(&rest) == said && rest == whole(&sound));
    }

    #[test]
    fn a_short_word_that_stands_alone_is_not_lost() {
        let (sentence, said) = speech(&[(30, 4.0)]);
        // It is heard as the word 0
        let short = [&word(0)[..RATE / 10], &vec![0.0; 4 * RATE]].concat();
        let sound = [&sentence[..], &short, &sentence, &short, &sentence].concat();
        let said = [&said[..], &[0], &said, &[0], &said].concat();
        let noticed = crate::audio::vad::get_speech_chunks(&speech::louder(sound.clone()), LONG_PAUSE_MS).unwrap();
        assert_eq!(noticed.len(), 3, "the VAD does not miss it");
        assert_eq!(hear(&whole(&sound)), said);
        let (closed, borders, rest) = in_parts(&sound);
        assert!(borders.len() >= 2, "{borders:?}");
        assert_eq!([hear(&closed), hear(&rest)].concat(), said);
    }

    #[test]
    fn a_long_silence_is_no_part() {
        let (sound, said) = speech(&[(30, 1.0), (10, 90.0), (20, 1.0), (30, 1.0)]);
        let (closed, _, rest) = in_parts(&[vec![0.0; 40 * RATE], sound].concat());
        assert_eq!([hear(&closed), hear(&rest)].concat(), said);
        // Nobody spoke at first
        let (closed, borders, rest) = in_parts(&vec![0.0; 50 * RATE]);
        assert!(closed.is_empty() && rest.is_empty() && !borders.is_empty());
    }

    #[test]
    fn the_sound_as_it_is_loses_nothing_in_parts() {
        let (mut sound, said) = speech(&[(20, 4.0); 6]);
        sound.iter_mut().for_each(|sample| *sample *= 0.1);
        let care = Care { shortens_pauses: false, evens_loudness: false };
        let (closed, borders, rest) = with_care(&sound, 0, care);
        assert!(borders.len() >= 2, "{borders:?}");
        // Together they are the whole sound, with all pauses
        let joined: Vec<f32> = closed.iter().chain(&rest).flat_map(|piece| piece.samples.clone()).collect();
        assert!(joined == sound, "{} of {}", joined.len(), sound.len());
        let (closed, _, rest) = with_care(&sound, 0, Care { evens_loudness: true, ..care });
        assert_eq!([hear(&closed), hear(&rest)].concat(), said);
    }

    #[test]
    fn a_quiet_end_stays_quiet() {
        // Only the noise of the microphone is left. Alone it would be made as loud as speech.
        let (mut sound, said) = speech(&[(30, 1.2), (30, 1.2), (30, 1.2)]);
        let mut seed = 7;
        sound.extend((0..8 * RATE).map(|_| (chance(&mut seed, 2000) as f32 / 1000.0 - 1.0) * 0.004));
        let (closed, borders, rest) = in_parts(&sound);
        assert!(!borders.is_empty());
        assert_eq!([hear(&closed), hear(&rest)].concat(), said);
        let loudest = rest.iter().flat_map(|piece| &piece.samples).fold(0.0, |loudest: f32, sample| loudest.max(sample.abs()));
        assert!(loudest <= 1.0);
    }

    #[test]
    fn a_sound_that_is_converted_in_parts_has_no_seams() {
        for (rate, size) in [8_000, 24_000, 44_100, 48_000].into_iter().flat_map(|rate| [(rate, 1), (rate, 10)]) {
            let sound: Vec<f32> = (0..rate * 4 + 1234).map(|at| (at as f32 / rate as f32 * 2000.0).sin() * 0.5).collect();
            let mut fresh = Fresh::new(rate as u32);
            let mut parts = Vec::new();
            for part in sound.chunks((rate + rate / 3) / size) {
                fresh.add(part);
                parts.extend(fresh.take(size).unwrap());
            }
            let whole = resample(&sound, rate as u32, SAMPLE_RATE).unwrap();
            // The last moment waits for what comes after it
            assert!(parts.len() >= 3 * RATE && parts.len() < whole.len(), "{rate}");
            assert!(size == 1 || parts.len() >= 37 * RATE / 10);
            let worst = parts.iter().zip(&whole).map(|(one, other)| (one - other).abs()).fold(0.0, f32::max);
            assert!(worst < 0.001, "{rate}: {worst}");
        }
    }

    #[test]
    fn parts_of_different_models_are_not_joined() {
        let told = |model: &str| Told::new(model, Some("en"), None);
        let mut ahead = Ahead::new(SAMPLE_RATE, Vec::new(), Care::default());
        assert!(!ahead.is_begun() && !ahead.has_texts() && ahead.fits(&told("Whisper small")));
        assert!(ahead.add(vec![("One.".into(), vec![(0.0, 1.0)])], told("Whisper small"), Duration::from_secs(1)));
        assert!(ahead.add(vec![("Two.".into(), vec![(2.0, 3.0)])], told("Whisper small"), Duration::from_secs(2)));
        assert!(!ahead.fits(&told("Parakeet v3")) && !ahead.fits(&Told::new("Whisper small", Some("ru"), None)) && !ahead.fits(&Told::new("Whisper small", Some("en"), Some("Priya."))));
        assert_eq!(ahead.work(), Duration::from_secs(3));
        assert!(!ahead.add(Vec::new(), told("Parakeet v3"), Duration::ZERO));
    }

    #[test]
    fn only_what_stays_the_same_is_written_in_parts() {
        let mode = Mode::default();
        let own = Mode { voice_model: Some("localWhisper/small".into()), ..mode.clone() };
        assert!(is_possible(&mode) && is_possible(&own));
        for other in [
            Mode { voice_model: Some("deepgram/nova-3".into()), ..mode.clone() },
            Mode { speakers: true, ..mode.clone() },
            Mode { system_sound: true, ..mode.clone() },
        ] {
            assert!(!is_possible(&other) && !is_same_voice(&mode, &other) && !is_same_voice(&other, &other));
        }
        assert!(is_same_voice(&mode, &Mode { name: "Mail".into(), ..mode.clone() }));
        assert!(!is_same_voice(&mode, &own) && !is_same_voice(&mode, &Mode { language: Some("ru".into()), ..mode.clone() }));
    }
}
