//! The user in a recording that has the microphone and the sound of the computer apart, see `audio::tracks`.
//!
//! In a call the microphone hears one person, and the computer plays all the others. So only the voices from the
//! computer are compared, and what the microphone hears is the user, except for the echo of the others from
//! loudspeakers. Without a call everybody sits around the microphone, and all voices of the mix are compared.

use super::diarizer::{MAX_GAP_S, MIN_TURN_S};
use super::reconstruct::{smooth_turns, RawTurn};
use super::{Cancelled, Turn};
use crate::audio::sources::level;
use crate::audio::tracks::Tracks;
use crate::audio::vad::get_speech_chunks_with_progress;
use anyhow::Result;
use std::ops::Range;

/// `Turn::key` of the user
pub const USER: &str = "user";

const RATE: usize = 16_000;
/// Samples with one level: 50 ms
const FRAME: usize = RATE / 20;
/// Nothing under this is speech
const QUIET: f32 = 0.002;
/// A pause that ends a phrase, in milliseconds
const PAUSE_MS: u32 = 500;
/// The others say at least so much of what the microphone hears. Less can be a video that was shown in a room.
const LEAST_OF_OTHERS: f64 = 0.1;
/// So many seconds of the mix may be in neither track
const MOST_UNKNOWN: usize = 5;
/// So many frames after the others the microphone can still hear them, and so many before: the two sounds do not
/// arrive exactly at the same time
const ECHO_AFTER: usize = 10;
const ECHO_BEFORE: usize = 4;
/// Hardly any moment of an echo is so much louder than usual. With headphones the usual echo is the noise.
const ABOVE_ECHO: f32 = 3.0;
/// The usual echo is that of so many frames with a voice from the computer: the microphone is turned up and down
/// all the time, and headphones can be taken off.
const ECHO_FRAMES: usize = 200;
/// Shorter gaps belong to the word, and shorter sounds are a click or a breath
const GAP: usize = 6;
const SHORTEST: usize = 4;

/// Who speaks when. `count` is the number of people, if it is known. `diarize` compares the voices of a sound.
pub fn find_turns(
    mix: &[f32],
    tracks: Option<&Tracks>,
    count: Option<usize>,
    cancelled: &dyn Fn() -> bool,
    mut diarize: impl FnMut(&[f32], Option<usize>) -> Result<Vec<Turn>>,
) -> Result<Vec<Turn>> {
    if let Some(tracks) = tracks.filter(|tracks| count != Some(1) && are_complete(tracks, mix)) {
        let of_microphone = phrases(&tracks.microphone, cancelled)?;
        let of_system = phrases(&tracks.system, cancelled)?;
        if is_call(&of_microphone, &of_system) {
            let others = diarize(&tracks.system, count.map(|count| count - 1))?;
            if !others.is_empty() {
                return Ok(with_user(tracks, &of_microphone, &of_system, &others));
            }
        }
    }
    diarize(mix, count)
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
    let phrases = get_speech_chunks_with_progress(samples, PAUSE_MS, |_, _| !cancelled());
    if cancelled() {
        return Err(Cancelled.into());
    }
    Ok(phrases?.iter().map(|phrase| (phrase.start_timestamp_ms / 1000.0, phrase.end_timestamp_ms / 1000.0)).collect())
}

fn is_call(microphone: &[(f64, f64)], system: &[(f64, f64)]) -> bool {
    let seconds = |phrases: &[(f64, f64)]| phrases.iter().map(|(start, end)| end - start).sum::<f64>();
    seconds(system) > seconds(microphone) * LEAST_OF_OTHERS
}

/// Puts the user between the `others`. `of_microphone` and `of_system` are the seconds where each has a voice.
fn with_user(tracks: &Tracks, of_microphone: &[(f64, f64)], of_system: &[(f64, f64)], others: &[Turn]) -> Vec<Turn> {
    let levels = |samples: &[f32]| samples.chunks(FRAME).map(level).collect::<Vec<f32>>();
    let (microphone, system) = (levels(&tracks.microphone), levels(&tracks.system));
    let count = microphone.len().min(system.len());
    let frame = |seconds: f64| ((seconds * RATE as f64 / FRAME as f64).round() as usize).min(count);

    let mut keys: Vec<&str> = Vec::new();
    let mut speakers: Vec<Option<usize>> = vec![None; count];
    for turn in others {
        let known = keys.iter().position(|key| *key == turn.key);
        let key = known.unwrap_or(keys.len());
        if known.is_none() {
            keys.push(&turn.key);
        }
        speakers[frame(turn.start_s)..frame(turn.end_s)].fill(Some(key));
    }
    let user = keys.len();

    // The comparison of voices can miss a remark, but loudspeakers do not
    let mut has_voice: Vec<bool> = speakers.iter().map(Option::is_some).collect();
    for &(start, end) in of_system {
        has_voice[frame(start)..frame(end)].fill(true);
    }
    let heard = heard(&microphone[..count], &system[..count], &has_voice);
    let mut is_user = vec![false; count];
    for &(start, end) in of_microphone {
        let phrase = frame(start)..frame(end);
        is_user[phrase.clone()].copy_from_slice(&heard[phrase]);
    }
    for run in runs(&is_user) {
        // If both speak, the words in the mix are those of the louder one
        let energy = |levels: &[f32]| -> f32 {
            run.clone().filter(|&i| speakers[i].is_some()).map(|i| levels[i] * levels[i]).sum()
        };
        let is_louder = energy(&microphone) >= energy(&system);
        for speaker in &mut speakers[run] {
            if is_louder || speaker.is_none() {
                *speaker = Some(user);
            }
        }
    }

    let turns = smooth_turns(turns_of(&speakers), MIN_TURN_S, MAX_GAP_S);
    let key = |cluster: usize| keys.get(cluster).copied().unwrap_or(USER).to_string();
    turns.into_iter().map(|turn| Turn { start_s: turn.start_s, end_s: turn.end_s, key: key(turn.cluster) }).collect()
}

/// For every frame whether the microphone hears something that is neither noise nor an echo of the others.
/// `others` tells where they have a voice.
fn heard(microphone: &[f32], system: &[f32], others: &[bool]) -> Vec<bool> {
    let mut sorted = microphone.to_vec();
    sorted.sort_by(f32::total_cmp);
    // The noise is what is there in the quietest tenth of the time
    let noise = (sorted.get(sorted.len() / 10).copied().unwrap_or(0.0) * 3.0).max(QUIET);

    // The loudest that an echo can come from, if one of the others speaks
    let source = |i: usize| {
        let near = i.saturating_sub(ECHO_AFTER)..(i + ECHO_BEFORE + 1).min(system.len());
        near.filter(|&i| others[i]).map(|i| system[i]).fold(0.0, f32::max)
    };
    // How loud the microphone is next to it, while one of them speaks
    let speaks = |i: &usize| others[*i] && system[*i] > QUIET;
    let echoes: Vec<(usize, f32)> = (0..system.len()).filter(speaks).map(|i| (i, microphone[i] / source(i))).collect();
    let usual_echo = |i: usize| {
        let next = echoes.partition_point(|(frame, _)| *frame < i);
        let from = next.saturating_sub(ECHO_FRAMES / 2).min(echoes.len().saturating_sub(ECHO_FRAMES));
        let mut near: Vec<f32> = echoes[from..].iter().take(ECHO_FRAMES).map(|(_, echo)| *echo).collect();
        near.sort_by(f32::total_cmp);
        near.get(near.len() / 2).copied().unwrap_or(0.0)
    };
    let is_heard = |i: usize| {
        let source = source(i);
        microphone[i] > noise && (source <= QUIET || microphone[i] > usual_echo(i) * source * ABOVE_ECHO)
    };
    (0..microphone.len()).map(is_heard).collect()
}

/// Where it is true, without short gaps, and long enough
fn runs(values: &[bool]) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for i in (0..values.len()).filter(|&i| values[i]) {
        match runs.last_mut() {
            Some(run) if i - run.end <= GAP => run.end = i + 1,
            _ => runs.push(i..i + 1),
        }
    }
    runs.retain(|run| run.len() >= SHORTEST);
    runs
}

/// One turn for all frames of a speaker that follow each other
fn turns_of(speakers: &[Option<usize>]) -> Vec<RawTurn> {
    let seconds = |frame: usize| (frame * FRAME) as f64 / RATE as f64;
    let mut turns: Vec<RawTurn> = Vec::new();
    for (i, speaker) in speakers.iter().enumerate() {
        let Some(cluster) = *speaker else { continue };
        match turns.last_mut() {
            Some(turn) if i > 0 && speakers[i - 1] == *speaker => turn.end_s = seconds(i + 1),
            _ => turns.push(RawTurn { start_s: seconds(i), end_s: seconds(i + 1), cluster }),
        }
    }
    turns
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Silence with vowels in it that the VAD takes for a voice, in these seconds
    fn voice(length: usize, loudness: f32, seconds: &[(f64, f64)]) -> Vec<f32> {
        let mut samples = vec![0.0; length * RATE];
        let mut phase = 0.0;
        for (start, end) in seconds {
            for i in (start * RATE as f64) as usize..(end * RATE as f64) as usize {
                let time = i as f32 / RATE as f32;
                let pitch = 120.0 + 15.0 * (time * 4.0).sin();
                phase += std::f32::consts::TAU * pitch / RATE as f32;
                let vowel = if (time * 4.0) as usize % 2 == 0 { [700.0, 1200.0, 2600.0] } else { [300.0, 2200.0, 3000.0] };
                let sound: f32 = (1..30).map(|harmonic| {
                    let distance = |formant: f32| (pitch * harmonic as f32 - formant) / 120.0;
                    vowel.iter().map(|formant| (-distance(*formant).powi(2)).exp()).sum::<f32>() * (phase * harmonic as f32).sin()
                }).sum();
                samples[i] = loudness * sound * (time * 4.0 * std::f32::consts::PI).sin().abs();
            }
        }
        samples
    }

    fn add(one: &[f32], other: &[f32]) -> Vec<f32> {
        one.iter().zip(other).map(|(a, b)| a + b).collect()
    }

    /// From loudspeakers and with the walls of a room, `loudness` times as loud
    fn echo(sound: &[f32], loudness: f32) -> Vec<f32> {
        let at = |i: usize, delay: usize| if i >= delay { sound[i - delay] } else { 0.0 };
        (0..sound.len()).map(|i| loudness * (at(i, RATE / 10) + 0.4 * at(i, RATE / 6) + 0.2 * at(i, RATE / 4))).collect()
    }

    fn noise(length: usize) -> Vec<f32> {
        (0..length * RATE).map(|i| if (i * 7919) % 13 < 6 { 0.002 } else { -0.002 }).collect()
    }

    fn turn(start_s: f64, end_s: f64, key: &str) -> Turn {
        Turn { start_s, end_s, key: key.into() }
    }

    /// With a comparison of voices that knows the others, and what it was asked
    fn found(microphone: Vec<f32>, system: Vec<f32>, count: Option<usize>, others: &[Turn]) -> (Vec<Turn>, Vec<(Vec<f32>, Option<usize>)>) {
        let mix = add(&microphone, &system);
        let mut asked = Vec::new();
        let turns = find_turns(&mix, Some(&Tracks { microphone, system }), count, &|| false, |samples, count| {
            asked.push((samples.to_vec(), count));
            Ok(others.to_vec())
        });
        (turns.unwrap(), asked)
    }

    /// Who speaks at these seconds
    fn at(turns: &[Turn], seconds: &[f64]) -> Vec<String> {
        let key = |second: &f64| turns.iter().find(|turn| turn.start_s <= *second && *second < turn.end_s).map(|turn| turn.key.clone());
        seconds.iter().map(|second| key(second).unwrap_or_default()).collect()
    }

    /// The user at 1-5, 12-15 and 24-29 seconds, the others between, and one of them right after the other
    fn call() -> (Vec<f32>, Vec<f32>, [Turn; 3]) {
        let microphone = voice(30, 0.05, &[(1.0, 5.0), (12.0, 15.0), (24.0, 29.0)]);
        let system = voice(30, 0.05, &[(6.0, 11.5), (15.5, 19.0), (19.0, 23.0)]);
        (microphone, system, [turn(6.0, 11.5, "spk_0"), turn(15.5, 19.0, "spk_1"), turn(19.0, 23.0, "spk_0")])
    }

    const SECONDS: [f64; 9] = [2.0, 4.5, 6.5, 11.0, 12.6, 14.5, 17.0, 21.0, 27.0];
    const SPEAKERS: [&str; 9] = [USER, USER, "spk_0", "spk_0", USER, USER, "spk_1", "spk_0", USER];

    #[test]
    fn only_the_voices_of_the_others_are_compared() {
        let (microphone, system, others) = call();
        let microphone = add(&microphone, &noise(30));
        let (turns, asked) = found(microphone, system.clone(), Some(3), &others);
        assert_eq!(at(&turns, &SECONDS), SPEAKERS);
        assert_eq!(asked, [(system, Some(2))]);
        assert!(turns.windows(2).all(|pair| pair[0].end_s <= pair[1].start_s), "{turns:?}");
    }

    #[test]
    fn the_others_from_loudspeakers_are_not_the_user() {
        for loudness in [0.1, 0.5, 1.0, 2.0] {
            let (microphone, system, others) = call();
            let microphone = add(&add(&microphone, &echo(&system, loudness)), &noise(30));
            let (turns, _) = found(microphone, system, None, &others);
            assert_eq!(at(&turns, &SECONDS), SPEAKERS, "{loudness}");
            let user: f64 = turns.iter().filter(|turn| turn.key == USER).map(|turn| turn.end_s - turn.start_s).sum();
            assert!((user - 12.0).abs() < 1.5, "{loudness}: {user}");
        }
    }

    #[test]
    fn a_missed_remark_from_loudspeakers_is_not_the_user() {
        let microphone = voice(30, 0.05, &[(1.0, 5.0), (12.0, 15.0)]);
        // The comparison of voices finds nobody for the last one
        let system = voice(30, 0.05, &[(6.0, 11.5), (15.5, 23.0), (25.0, 27.0)]);
        let microphone = add(&add(&microphone, &echo(&system, 1.0)), &noise(30));
        let (turns, _) = found(microphone, system, None, &[turn(6.0, 11.5, "spk_0"), turn(15.5, 23.0, "spk_1")]);
        assert_eq!(at(&turns, &[2.0, 8.0, 14.5, 20.0, 25.5, 26.5]), [USER, "spk_0", USER, "spk_1", "", ""], "{turns:?}");
    }

    #[test]
    fn who_talks_over_somebody_must_be_louder() {
        for (loudness, speaker) in [(0.12, USER), (0.02, "spk_0")] {
            let (quiet, system) = (voice(30, 0.05, &[(1.0, 5.0)]), voice(30, 0.05, &[(8.0, 28.0)]));
            let microphone = add(&add(&quiet, &voice(30, loudness, &[(15.0, 18.0)])), &noise(30));
            let (turns, _) = found(microphone, system, None, &[turn(8.0, 28.0, "spk_0")]);
            assert_eq!(at(&turns, &[3.0, 12.0, 16.5, 22.0]), [USER, "spk_0", speaker, "spk_0"], "{loudness}");
        }
    }

    #[test]
    fn without_a_call_all_voices_are_compared() {
        let everybody = [turn(0.0, 30.0, "spk_0")];
        let room = add(&voice(30, 0.05, &[(1.0, 14.0), (15.0, 29.0)]), &noise(30));
        // Nothing was played, or a short video
        for system in [vec![0.0; 30 * RATE], voice(30, 0.05, &[(14.0, 15.5)])] {
            let mix = add(&room, &system);
            let (turns, asked) = found(room.clone(), system, Some(4), &everybody);
            assert_eq!((turns.as_slice(), asked), (&everybody[..], vec![(mix, Some(4))]));
        }
        // One person is no call
        let (microphone, system, _) = call();
        assert_eq!(found(microphone, system, Some(1), &everybody).0, everybody);
        // Nobody of the others was found
        let (microphone, system, _) = call();
        let (_, asked) = found(microphone, system, None, &[]);
        assert_eq!(asked.len(), 2);
    }

    #[test]
    fn a_part_that_has_only_the_mix_needs_all_voices() {
        let (microphone, system, others) = call();
        let mix = add(&microphone, &system);
        let mut tracks = Tracks { microphone, system };
        let mut ask = |tracks: Option<&Tracks>| {
            let mut asked = Vec::new();
            find_turns(&mix, tracks, None, &|| false, |samples, _| {
                asked.push(samples == mix);
                Ok(others.to_vec())
            }).unwrap();
            asked
        };
        assert_eq!((ask(Some(&tracks)), ask(None)), (vec![false], vec![true]));
        // As in a meeting whose first part is older
        tracks.microphone[..14 * RATE].fill(0.0);
        tracks.system[..14 * RATE].fill(0.0);
        assert_eq!(ask(Some(&tracks)), [true]);
        tracks.system.truncate(20 * RATE);
        assert_eq!(ask(Some(&tracks)), [true]);
    }

    #[test]
    fn it_can_be_cancelled() {
        let (microphone, system, _) = call();
        let mix = add(&microphone, &system);
        let result = find_turns(&mix, Some(&Tracks { microphone, system }), None, &|| true, |_, _| unreachable!());
        assert!(result.unwrap_err().is::<Cancelled>());
    }
}
