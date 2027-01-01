//! Both sides of a call, in a recording that has the microphone and the sound of the computer apart, see `audio::tracks`.
//!
//! In a call the microphone hears one person, the user, and the computer plays all the others. If both speak at once,
//! the words of the quieter one are lost in the mix. So what each side says is taken from its own sound, and only the
//! voices from the computer are compared. Without a call everybody sits around the microphone, and the mix has it all.

use super::echo::without_echo;
use super::Cancelled;
use crate::audio::sources::level;
use crate::audio::tracks::Tracks;
use crate::audio::vad::{ContinuousVadProcessor, SpeechSegment};
use crate::effort::Effort;
use anyhow::Result;

/// `Turn::key` of the user
pub const USER: &str = "user";

const RATE: usize = 16_000;
/// Samples with one level: 50 ms
const FRAME: usize = RATE / 20;
/// Nothing under this is speech
const QUIET: f32 = 0.002;
/// A pause that ends a phrase, in milliseconds
const PAUSE_MS: u32 = 500;
/// In milliseconds. In the mix a "yes" is found because of the words around it, but here it is alone.
const SHORTEST_VOICE_MS: u64 = 60;
/// Seconds of sound that a model gets at least: Whisper writes nothing for less than one, and all of them understand a
/// single word better with silence around it
const SHORTEST_PART: f64 = 2.0;
/// Seconds that are bridged between two phrases of one side, as in the mix, if the other side says nothing there
const LONGEST_PAUSE: f64 = 2.0;
/// A phrase of the user is at least so loud next to what the microphone hears during it. Less is a rest of the echo.
const LEAST_LEFT: f32 = 0.1;
/// The others say at least so much of what the microphone hears. Less can be a video that was shown in a room.
const LEAST_OF_OTHERS: f64 = 0.1;
/// So many seconds of the mix may be in neither track
const MOST_UNKNOWN: usize = 5;

/// What both sides of a call have said, each in its own sound
pub struct Call {
    /// Without the echo of the others from loudspeakers
    pub user: Vec<SpeechSegment>,
    pub others: Vec<SpeechSegment>,
    /// All of what the computer has played, for the comparison of the voices
    pub system: Vec<f32>,
}

impl Call {
    /// `None` if there was no call, or if `mix` has something that is in neither of the tracks
    pub fn find(mix: &[f32], tracks: Tracks, cancelled: &dyn Fn() -> bool) -> Result<Option<Self>> {
        if !are_complete(&tracks, mix) {
            return Ok(None);
        }
        let others = phrases(&tracks.system, cancelled)?;
        if others.is_empty() {
            return Ok(None);
        }
        let Tracks { microphone, system } = tracks;
        let own = without_echo(&microphone, &system, cancelled)?;
        let (left, heard) = (levels(&own), levels(&microphone));
        drop(microphone);
        let mut user = phrases(&own, cancelled)?;
        user.retain(|phrase| is_speech(&left, &heard, phrase));
        if !is_call(&user, &others) {
            return Ok(None);
        }
        let (user, others) = remarks(&user, &others);
        Ok(Some(Self { user: cut(&own, &user), others: cut(&system, &others), system }))
    }
}

/// Whether the mix has nothing that is in neither of them. In a joined meeting one part can have had only the mix.
fn are_complete(tracks: &Tracks, mix: &[f32]) -> bool {
    if [&tracks.microphone, &tracks.system].iter().any(|track| track.len().abs_diff(mix.len()) > FRAME) {
        return false;
    }
    let parts = mix.chunks(FRAME).zip(tracks.microphone.chunks(FRAME).zip(tracks.system.chunks(FRAME)));
    let unknown = parts.filter(|(mix, (microphone, system))| {
        let mix = level(mix);
        mix > 5.0 * QUIET && level(microphone) + level(system) < 0.1 * mix
    });
    unknown.count() * FRAME < MOST_UNKNOWN * RATE
}

/// Seconds where a voice is heard
fn phrases(samples: &[f32], cancelled: &dyn Fn() -> bool) -> Result<Vec<(f64, f64)>> {
    let mut vad = ContinuousVadProcessor::with_shortest(RATE as u32, PAUSE_MS, SHORTEST_VOICE_MS)?;
    let mut phrases = Vec::new();
    for part in samples.chunks(10 * RATE) {
        if cancelled() {
            return Err(Cancelled.into());
        }
        phrases.extend(Effort::Long.run(|| vad.process_audio(part))?);
    }
    phrases.extend(vad.flush()?);
    Ok(phrases.iter().map(|phrase| (phrase.start_timestamp_ms / 1000.0, phrase.end_timestamp_ms / 1000.0)).collect())
}

fn levels(samples: &[f32]) -> Vec<f32> {
    samples.chunks(FRAME).map(level).collect()
}

/// The VAD also takes a faint rest of the echo for a voice, and models can invent words for it. `own` and `heard` are the
/// levels of the microphone without the echo and with it.
fn is_speech(own: &[f32], heard: &[f32], &(start, end): &(f64, f64)) -> bool {
    let frame = |second: f64| (second * RATE as f64) as usize / FRAME;
    let loudest = |levels: &[f32]| levels.iter().take(frame(end) + 1).skip(frame(start)).copied().fold(0.0, f32::max);
    loudest(own) > QUIET.max(LEAST_LEFT * loudest(heard))
}

fn is_call(user: &[(f64, f64)], others: &[(f64, f64)]) -> bool {
    let seconds = |phrases: &[(f64, f64)]| phrases.iter().map(|(start, end)| end - start).sum::<f64>();
    seconds(others) > seconds(user) * LEAST_OF_OTHERS
}

/// Joins the phrases of each side, unless the other one begins to speak between them. So the order in which the remarks
/// begin is that of the conversation, also if both speak at once.
fn remarks(user: &[(f64, f64)], others: &[(f64, f64)]) -> (Vec<(f64, f64)>, Vec<(f64, f64)>) {
    let of = |phrases: &[(f64, f64)], is_user| phrases.iter().map(|phrase| (*phrase, is_user)).collect::<Vec<_>>();
    let mut all = [of(user, true), of(others, false)].concat();
    all.sort_by(|a, b| a.0 .0.total_cmp(&b.0 .0));
    let mut joined: Vec<((f64, f64), bool)> = Vec::new();
    for (phrase, is_user) in all {
        match joined.last_mut() {
            Some((last, side)) if *side == is_user && phrase.0 - last.1 < LONGEST_PAUSE => last.1 = phrase.1,
            _ => joined.push((phrase, is_user)),
        }
    }
    let side = |wanted: bool| joined.iter().filter(|(_, is_user)| *is_user == wanted).map(|(remark, _)| *remark).collect();
    (side(true), side(false))
}

/// These seconds of a sound. A short one gets some of the silence around it.
fn cut(samples: &[f32], parts: &[(f64, f64)]) -> Vec<SpeechSegment> {
    let index = |second: f64| ((second * RATE as f64) as usize).min(samples.len());
    let segment = |(i, &(start, end)): (usize, &(f64, f64))| {
        let missing = (SHORTEST_PART - (end - start)).max(0.0) / 2.0;
        // Not of the words before and after it
        let earliest = if i == 0 { 0.0 } else { parts[i - 1].1 };
        let latest = parts.get(i + 1).map_or(samples.len() as f64 / RATE as f64, |(start, _)| *start);
        let (start, end) = (start.min(earliest.max(start - missing)), end.max(latest.min(end + missing)));
        SpeechSegment {
            samples: samples[index(start)..index(end)].to_vec(),
            start_timestamp_ms: start * 1000.0,
            end_timestamp_ms: end * 1000.0,
            confidence: 0.9,
        }
    };
    parts.iter().enumerate().map(segment).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Silence with vowels in it that the VAD takes for a voice, in these seconds. Everybody has another `pitch`.
    pub fn voice(length: usize, pitch: f32, loudness: f32, seconds: &[(f64, f64)]) -> Vec<f32> {
        let mut samples = vec![0.0; length * RATE];
        let mut phase = 0.0;
        for (start, end) in seconds {
            for i in (start * RATE as f64) as usize..(end * RATE as f64) as usize {
                let time = i as f32 / RATE as f32;
                let pitch = pitch + 15.0 * (time * 4.0).sin();
                phase += std::f32::consts::TAU * pitch / RATE as f32;
                // About four syllables a second, but not all equally long
                let syllable = time * 4.0 + (time * 1.7).sin();
                let vowel = if syllable as usize % 2 == 0 { [700.0, 1200.0, 2600.0] } else { [300.0, 2200.0, 3000.0] };
                let sound: f32 = (1..30).map(|harmonic| {
                    let distance = |formant: f32| (pitch * harmonic as f32 - formant) / 120.0;
                    vowel.iter().map(|formant| (-distance(*formant).powi(2)).exp()).sum::<f32>() * (phase * harmonic as f32).sin()
                }).sum();
                samples[i] = loudness * sound * (syllable * std::f32::consts::PI).sin().abs();
            }
        }
        samples
    }

    /// The user, who sits in a room with some noise
    fn user(length: usize, loudness: f32, seconds: &[(f64, f64)]) -> Vec<f32> {
        let noise = (0..length * RATE).map(|i| if (i * 7919) % 13 < 6 { 0.002 } else { -0.002 });
        voice(length, 120.0, loudness, seconds).iter().zip(noise).map(|(voice, noise)| voice + noise).collect()
    }

    fn others(length: usize, seconds: &[(f64, f64)]) -> Vec<f32> {
        voice(length, 205.0, 0.05, seconds)
    }

    fn add(one: &[f32], other: &[f32]) -> Vec<f32> {
        one.iter().zip(other).map(|(a, b)| a + b).collect()
    }

    /// From loudspeakers and with the walls of a room, `loudness` times as loud
    fn echo(sound: &[f32], loudness: f32) -> Vec<f32> {
        let at = |i: usize, delay: usize| if i >= delay { sound[i - delay] } else { 0.0 };
        (0..sound.len()).map(|i| loudness * (at(i, RATE / 10) + 0.4 * at(i, RATE / 6) + 0.2 * at(i, RATE / 4))).collect()
    }

    fn find(microphone: Vec<f32>, system: Vec<f32>) -> Option<Call> {
        let mix = add(&microphone, &system);
        Call::find(&mix, Tracks { microphone, system }, &|| false).unwrap()
    }

    /// Whether these are the seconds of the segments. The VAD keeps something before and after a voice.
    fn are_at(segments: &[SpeechSegment], seconds: &[(f64, f64)]) -> bool {
        let is_near = |(segment, (start, end)): (&SpeechSegment, &(f64, f64))| {
            let (from, to) = (segment.start_timestamp_ms / 1000.0, segment.end_timestamp_ms / 1000.0);
            assert_eq!(segment.samples.len(), (to * RATE as f64) as usize - (from * RATE as f64) as usize);
            (from - start).abs() < 0.6 && (to - end).abs() < 0.8
        };
        segments.len() == seconds.len() && segments.iter().zip(seconds).all(is_near)
    }

    fn times(segments: &[SpeechSegment]) -> Vec<(f64, f64)> {
        segments.iter().map(|segment| (segment.start_timestamp_ms / 1000.0, segment.end_timestamp_ms / 1000.0)).collect()
    }

    const USER_SPEAKS: [(f64, f64); 3] = [(1.0, 5.0), (12.0, 15.0), (24.0, 29.0)];
    const OTHERS_SPEAK: [(f64, f64); 2] = [(6.0, 11.5), (15.5, 23.0)];

    #[test]
    fn each_side_has_its_own_sound() {
        let system = others(30, &OTHERS_SPEAK);
        let call = find(user(30, 0.05, &USER_SPEAKS), system.clone()).unwrap();
        assert!(are_at(&call.user, &USER_SPEAKS), "{:?}", times(&call.user));
        assert!(are_at(&call.others, &OTHERS_SPEAK), "{:?}", times(&call.others));
        assert_eq!(call.system, system);
    }

    #[test]
    fn the_others_from_loudspeakers_are_not_the_user() {
        for loudness in [0.1, 0.5, 1.0, 2.0] {
            let system = others(30, &OTHERS_SPEAK);
            let call = find(add(&user(30, 0.05, &USER_SPEAKS), &echo(&system, loudness)), system).unwrap();
            assert!(are_at(&call.user, &USER_SPEAKS), "{loudness}: {:?}", times(&call.user));
            assert!(are_at(&call.others, &OTHERS_SPEAK), "{loudness}: {:?}", times(&call.others));
        }
    }

    #[test]
    fn who_talks_over_somebody_is_heard_as_well() {
        let speaks = [(1.0, 5.0), (15.0, 18.0)];
        for (loudness, of_echo) in [(0.05, 0.0), (0.02, 0.0), (0.05, 0.3), (0.05, 0.8)] {
            let system = others(30, &[(8.0, 28.0)]);
            let call = find(add(&user(30, loudness, &speaks), &echo(&system, of_echo)), system).unwrap();
            assert!(are_at(&call.user, &speaks), "{loudness} {of_echo}: {:?}", times(&call.user));
            assert!(are_at(&call.others, &[(8.0, 28.0)]), "{loudness} {of_echo}: {:?}", times(&call.others));
        }
    }

    #[test]
    fn a_short_answer_is_not_lost() {
        // Each is a third of a second long, between the remarks of the others
        let answers = [(7.13, 7.43), (15.39, 15.69), (23.65, 23.95)];
        let speak = [(1.0, 6.7), (8.0, 15.0), (16.2, 23.2), (24.5, 30.0)];
        for of_echo in [0.0, 0.3] {
            let system = others(31, &speak);
            let call = find(add(&user(31, 0.05, &answers), &echo(&system, of_echo)), system).unwrap();
            assert_eq!(call.user.len(), answers.len(), "{of_echo}: {:?}", times(&call.user));
            for ((from, to), (start, end)) in times(&call.user).into_iter().zip(answers) {
                assert!(from < start && end < to && to - from > 1.9, "{of_echo}: {from} {to}");
            }
        }
    }

    #[test]
    fn a_faint_rest_of_the_echo_is_no_remark() {
        let is_remark = |own: f32, heard: f32| is_speech(&[0.0, 0.0, own, 0.0], &[0.3, 0.0, heard, 0.0], &(0.05, 0.15));
        assert!(is_remark(0.05, 0.05) && is_remark(0.02, 0.1));
        assert!(!is_remark(0.005, 0.1) && !is_remark(0.001, 0.001));
        // The VAD hears a voice here, but the user only listens
        let faint = voice(30, 120.0, 0.0004, &[(8.0, 14.0)]);
        assert!(!phrases(&faint, &|| false).unwrap().is_empty());
        assert!(find(faint, others(30, &OTHERS_SPEAK)).unwrap().user.is_empty());
    }

    #[test]
    fn a_short_part_has_silence_around_it_but_no_other_words() {
        let sound: Vec<f32> = (0..10 * RATE).map(|i| i as f32).collect();
        let parts = cut(&sound, &[(1.0, 1.5), (2.0, 2.5), (5.0, 8.0), (9.5, 10.0)]);
        assert_eq!(times(&parts), [(0.25, 2.0), (1.5, 3.25), (5.0, 8.0), (8.75, 10.0)]);
        assert!(parts.iter().all(|part| part.samples[0] == part.start_timestamp_ms as f32 * 16.0));
    }

    #[test]
    fn a_remark_ends_where_the_other_side_begins() {
        // A short pause of the others, and one in which the user answers; then the user begins in the middle of a word
        let others = [(0.0, 4.0), (5.0, 7.0), (8.5, 12.0), (12.8, 15.0), (19.0, 20.0)];
        let user = [(7.2, 8.0), (11.0, 12.5)];
        let (user, others) = remarks(&user, &others);
        assert_eq!(others, [(0.0, 7.0), (8.5, 12.0), (12.8, 15.0), (19.0, 20.0)]);
        assert_eq!(user, [(7.2, 8.0), (11.0, 12.5)]);
        assert_eq!(remarks(&[(1.0, 2.0), (3.0, 4.0)], &[]), (vec![(1.0, 4.0)], vec![]));
    }

    #[test]
    fn a_room_is_no_call() {
        let room = user(30, 0.05, &[(1.0, 14.0), (15.0, 29.0)]);
        // Nothing was played, or a short video
        assert!(find(room.clone(), vec![0.0; 30 * RATE]).is_none());
        assert!(find(room, others(30, &[(14.0, 15.5)])).is_none());
    }

    #[test]
    fn a_part_that_has_only_the_mix_needs_the_mix() {
        let (microphone, system) = (user(30, 0.05, &USER_SPEAKS), others(30, &OTHERS_SPEAK));
        let mix = add(&microphone, &system);
        let find = |tracks: &Tracks| Call::find(&mix, tracks.clone(), &|| false).unwrap();
        let mut tracks = Tracks { microphone, system };
        assert!(find(&tracks).is_some());
        // As in a meeting whose first part is older
        tracks.microphone[..14 * RATE].fill(0.0);
        tracks.system[..14 * RATE].fill(0.0);
        assert!(find(&tracks).is_none());
        tracks.system.truncate(20 * RATE);
        assert!(find(&tracks).is_none());
    }

    #[test]
    fn it_can_be_cancelled() {
        let (microphone, system) = (user(30, 0.05, &USER_SPEAKS), others(30, &OTHERS_SPEAK));
        let mix = add(&microphone, &system);
        let result = Call::find(&mix, Tracks { microphone, system }, &|| true);
        assert!(result.is_err_and(|e| e.is::<Cancelled>()));
    }
}
