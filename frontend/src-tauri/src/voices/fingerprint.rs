//! The voice of one speaker of a meeting as numbers that can be compared, from the lines and the sound of the meeting.
//!
//! Short pieces in which only this person speaks are embedded one by one, and the fingerprint is their mean. So a piece of
//! somebody else can be found and left out, and a speaker who is two people is noticed. A sample that is kept and a voice
//! that is compared with it are made in the same way: the limits for their likeness hold only for that.

use crate::diarization::cluster::{agglomerative, cosine, l2_normalize, weighted_centroid, ClusterStop};
use crate::diarization::diarizer::window_slice;
use crate::diarization::embedding::{EmbeddingModel, PATCHED_SHA256};
use crate::diarization::models::{ModelFile, EMBEDDING, SEGMENTATION, UNUSABLE};
use crate::diarization::reconstruct::{powerset_to_multilabel, FrameGeometry, NUM_LOCAL};
use crate::diarization::segmentation::SegmentationModel;
use crate::diarization::{Cancelled, Turn};
use crate::effort::{thread_count, Effort};
use crate::ensure_onnx_runtime_available;
use anyhow::{anyhow, ensure, Result};
use std::cmp::Reverse;
use std::ops::Range;
use std::path::Path;

/// Goes up when a fingerprint is computed in another way, also with the same model. Then the old ones cannot be compared.
const WAY: u32 = 1;
const RATE: usize = 16_000;
/// Of a fingerprint, as many as the model gives
pub const NUMBERS: usize = 512;

// The limits. All but the last three are in seconds.

/// Left out at the lines of others: the times of words are not exact
const MARGIN: f64 = 0.3;
/// So much of a speaker is listened to
const MOST_SPEECH: f64 = 180.0;
/// Shorter pieces are often not like their own voice
const SHORTEST_PIECE: f64 = 1.5;
/// The length to aim at. A stretch is cut into equal pieces, so that no rest is lost. They have up to 6 seconds: a longer
/// piece is more like its own voice than two short ones.
const WANTED_PIECE: f64 = 4.0;
/// A pause after which it can be somebody else
const PAUSE: f64 = 0.5;
/// Clean speech that a fingerprint needs. The page of a meeting has it too: `LEAST_SECONDS` in lib/voices.ts
pub const LEAST_SPEECH: f64 = 10.0;
const LONGEST_CLIP: f64 = 30.0;
const MOST_PIECES: usize = 15;
/// Groups of pieces that are so much alike are one voice
const SAME_VOICE: f32 = 0.45;
/// If more of the speech than this is not of the voice, the speaker is several people
const MOST_OF_OTHERS: f64 = 0.25;

/// Without `Debug`, so that it cannot get into a log
pub struct Fingerprint {
    /// Normalised
    pub numbers: Vec<f32>,
    /// Of the speech that it was made from
    pub seconds: f64,
}

pub struct Voice {
    pub fingerprint: Fingerprint,
    /// The speech that is most like the fingerprint, at 16 kHz
    pub clip: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoVoice {
    /// Clean speech
    TooLittle,
    /// The speaker is more than one person
    SeveralVoices,
}

/// The two models, or something made up in tests. The sound has 16 kHz.
pub trait Ears {
    /// The samples in which one person speaks alone, and the same one in all of a range
    fn alone(&mut self, sound: &[f32]) -> Result<Vec<Range<usize>>>;
    /// The voice in a sound. Can have NaN or only zeros.
    fn embed(&mut self, sound: &[f32]) -> Result<Vec<f32>>;
}

/// `voice_in` itself cannot be stopped, but it asks these all the time: `Cancelled` as soon as `is_over` says so.
pub struct Until<E, F> {
    pub ears: E,
    pub is_over: F,
}

impl<E, F: Fn() -> bool> Until<E, F> {
    fn go_on(&self) -> Result<(), Cancelled> {
        if (self.is_over)() { Err(Cancelled) } else { Ok(()) }
    }
}

impl<E: Ears, F: Fn() -> bool> Ears for Until<E, F> {
    fn alone(&mut self, sound: &[f32]) -> Result<Vec<Range<usize>>> {
        self.go_on()?;
        self.ears.alone(sound)
    }

    fn embed(&mut self, sound: &[f32]) -> Result<Vec<f32>> {
        self.go_on()?;
        self.ears.embed(sound)
    }
}

impl Fingerprint {
    /// The numbers, for the database
    pub fn to_bytes(&self) -> Vec<u8> {
        self.numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
    }

    pub fn from_bytes(bytes: &[u8], seconds: f64) -> Result<Self> {
        let (numbers, rest) = bytes.as_chunks::<4>();
        let numbers: Vec<f32> = numbers.iter().map(|number| f32::from_le_bytes(*number)).collect();
        let is_whole = numbers.len() == NUMBERS && rest.is_empty() && numbers.iter().all(|number| number.is_finite());
        ensure!(is_whole, "A saved voice is damaged");
        Ok(Self { numbers, seconds })
    }
}

/// Which model has made a fingerprint, and in which way. Only those with the same one can be compared.
pub fn model() -> String {
    format!("{PATCHED_SHA256}/{WAY}")
}

/// From -1 to 1, which is the same voice
pub fn likeness(a: &Fingerprint, b: &Fingerprint) -> f32 {
    cosine(&a.numbers, &b.numbers)
}

/// The seconds in which this speaker is alone, as the lines of the whole meeting say. An unknown line can be of anybody.
/// Of somebody who says much they are from the beginning, the middle and the end of the meeting: a voice changes.
pub fn areas(lines: &[Turn], key: &str) -> Vec<(f64, f64)> {
    let (own, others): (Vec<&Turn>, Vec<&Turn>) = lines.iter().partition(|line| line.key == key);
    let own = joined(own.iter().map(|line| (line.start_s, line.end_s)).collect());
    let others = joined(others.iter().map(|line| (line.start_s - MARGIN, line.end_s + MARGIN)).collect());
    let mut alone = without(&own, &others);
    // Many short words would take the place of speech that can be used
    alone.retain(|(start, end)| end - start >= SHORTEST_PIECE);
    if length(&alone) <= MOST_SPEECH {
        return alone;
    }

    let end = lines.iter().map(|line| line.end_s).fold(0.0, f64::max);
    let border = |third: f64| end * third / 3.0;
    let thirds = [0.0, 1.0, 2.0].map(|third| without(&alone, &[(f64::MIN, border(third)), (border(third + 1.0), f64::MAX)]));
    let lengths = [0, 1, 2].map(|third| length(&thirds[third]));
    // What one of them does not have, the others give
    let mut shortest_first = [0, 1, 2];
    shortest_first.sort_by(|a, b| lengths[*a].total_cmp(&lengths[*b]));
    let (mut shares, mut left) = ([0.0; 3], MOST_SPEECH);
    for (third, waiting) in shortest_first.into_iter().zip([3.0, 2.0, 1.0]) {
        shares[third] = lengths[third].min(left / waiting);
        left -= shares[third];
    }
    let part = |third: usize| {
        let before = [0.0, 0.5, 1.0][third] * (lengths[third] - shares[third]);
        part_of(&thirds[third], before, shares[third])
    };
    joined([part(0), part(1), part(2)].concat())
}

/// Whether there can be a voice in these areas at all, without a look at the sound
pub fn are_enough(areas: &[(f64, f64)]) -> bool {
    length(areas) >= LEAST_SPEECH
}

fn length(times: &[(f64, f64)]) -> f64 {
    times.iter().map(|(start, end)| end - start).sum()
}

/// In their order, and those that overlap or touch as one
fn joined(mut times: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    times.retain(|(start, end)| start < end);
    times.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut joined: Vec<(f64, f64)> = Vec::new();
    for (start, end) in times {
        match joined.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => joined.push((start, end)),
        }
    }
    joined
}

/// Both as `joined` gives them
fn without(times: &[(f64, f64)], others: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut free = Vec::new();
    for &(start, end) in times {
        let mut from = start;
        for &(other_start, other_end) in others.iter().filter(|other| other.1 > start && other.0 < end) {
            free.push((from, other_start));
            from = other_end;
        }
        free.push((from, end));
    }
    free.retain(|(start, end)| start < end);
    free
}

/// So many seconds of these times, after the first ones
fn part_of(times: &[(f64, f64)], mut before: f64, mut wanted: f64) -> Vec<(f64, f64)> {
    let mut part = Vec::new();
    for &(start, end) in times {
        let from = end.min(start + before);
        let to = end.min(from + wanted);
        before -= from - start;
        wanted -= to - from;
        part.push((from, to));
    }
    part
}

/// The voice of the speaker who is alone in these areas of a sound, or why there is none. An error is one of the models.
pub fn voice_in(sound: &[f32], areas: &[(f64, f64)], ears: &mut impl Ears) -> Result<Result<Voice, NoVoice>> {
    let (pieces, voices) = pieces_and_voices(sound, areas, ears)?;

    // Not by the likeness to the mean of all: if two people speak equally long, each piece is rather like it
    let groups = agglomerative(&voices, ClusterStop::Threshold(SAME_VOICE));
    let of_group = |group: usize| (0..pieces.len()).filter(|&i| groups[i] == group).collect::<Vec<_>>();
    let count = |members: &[usize]| members.iter().map(|&i| pieces[i].len()).sum::<usize>();
    let all: usize = pieces.iter().map(|piece| piece.len()).sum();
    let own = (0..pieces.len()).map(of_group).max_by_key(|members| count(members)).unwrap_or_default();
    let others = all - count(&own);
    if all >= samples(LEAST_SPEECH) && others as f64 > MOST_OF_OTHERS * all as f64 {
        return Ok(Err(NoVoice::SeveralVoices));
    }
    if count(&own) < samples(LEAST_SPEECH) {
        return Ok(Err(NoVoice::TooLittle));
    }

    let fingerprint = mean(own.iter().map(|&i| (&pieces[i], &voices[i])));
    let nearness = |i: usize| cosine(&voices[i], &fingerprint.numbers);
    let mut nearest_first = own;
    nearest_first.sort_by(|&a, &b| nearness(b).total_cmp(&nearness(a)));
    let mut left = samples(LONGEST_CLIP);
    let mut chosen: Vec<usize> = Vec::new();
    for i in nearest_first {
        if pieces[i].len() <= left {
            left -= pieces[i].len();
            chosen.push(i);
        }
    }
    chosen.sort_unstable();
    let clip = chosen.into_iter().flat_map(|i| &sound[pieces[i].clone()]).copied().collect();
    Ok(Ok(Voice { fingerprint, clip }))
}

/// The fingerprint of a clip that `voice_in` has given, for another model. Nobody asks again whether it is long enough and of
/// one person. `None` if this model hears no voice in it.
pub fn of_clip(clip: &[f32], ears: &mut impl Ears) -> Result<Option<Fingerprint>> {
    let (pieces, voices) = pieces_and_voices(clip, &[(0.0, clip.len() as f64 / RATE as f64)], ears)?;
    Ok((!pieces.is_empty()).then(|| mean(pieces.iter().zip(&voices))))
}

fn mean<'a>(pieces: impl Iterator<Item = (&'a Range<usize>, &'a Vec<f32>)>) -> Fingerprint {
    let seconds = |samples: usize| samples as f64 / RATE as f64;
    let (voices, lengths): (Vec<&[f32]>, Vec<usize>) = pieces.map(|(piece, voice)| (voice.as_slice(), piece.len())).unzip();
    let weights: Vec<f64> = lengths.iter().map(|length| seconds(*length)).collect();
    Fingerprint { numbers: weighted_centroid(&voices, &weights), seconds: seconds(lengths.iter().sum()) }
}

/// Those of `pieces_in` in which there is a voice, and that voice, normalised
fn pieces_and_voices(sound: &[f32], areas: &[(f64, f64)], ears: &mut impl Ears) -> Result<(Vec<Range<usize>>, Vec<Vec<f32>>)> {
    let (mut pieces, mut voices) = (Vec::new(), Vec::new());
    for piece in pieces_in(sound, areas, ears)? {
        let mut voice = ears.embed(&sound[piece.clone()])?;
        l2_normalize(&mut voice);
        if voice.iter().all(|x| x.is_finite()) && voice.iter().any(|x| *x != 0.0) {
            pieces.push(piece);
            voices.push(voice);
        }
    }
    Ok((pieces, voices))
}

/// Pieces in which one person speaks. Too many are divided into parts in their order, and the longest one of each part is
/// taken, so they are still from all of the areas.
fn pieces_in(sound: &[f32], areas: &[(f64, f64)], ears: &mut impl Ears) -> Result<Vec<Range<usize>>> {
    let (shortest, wanted) = (samples(SHORTEST_PIECE), samples(WANTED_PIECE));
    let mut pieces = Vec::new();
    for &(start, end) in areas {
        let end = samples(end).min(sound.len());
        let start = samples(start).min(end);
        if end - start < shortest {
            continue;
        }
        for stretch in ears.alone(&sound[start..end])?.into_iter().filter(|stretch| stretch.len() >= shortest) {
            let count = (stretch.len() as f64 / wanted as f64).round().max(1.0) as usize;
            let cut = |i: usize| start + stretch.start + i * stretch.len() / count;
            pieces.extend((0..count).map(|i| cut(i)..cut(i + 1)));
        }
    }
    let count = pieces.len().min(MOST_PIECES);
    let part = |i: usize| &pieces[i * pieces.len() / count..(i + 1) * pieces.len() / count];
    // Of equally long ones the first
    Ok((0..count).filter_map(|i| part(i).iter().min_by_key(|piece| Reverse(piece.len())).cloned()).collect())
}

fn samples(seconds: f64) -> usize {
    (seconds * RATE as f64).round() as usize
}

/// Both models of the diarizer
pub struct Models {
    segmentation: SegmentationModel,
    embedding: EmbeddingModel,
}

impl Models {
    /// Reads 36 MB, so once for all speakers of a meeting. They have to be there, see `diarization::models`.
    pub fn load(models_dir: &Path) -> Result<Self> {
        // The reason is in the log since the start, and it has a path
        ensure_onnx_runtime_available()
            .map_err(|_| anyhow!("The speaker models cannot be used, because a part of Tandem did not start. Restart Tandem. If that does not help, install it again."))?;
        Ok(Self {
            segmentation: usable(&SEGMENTATION, SegmentationModel::load(&models_dir.join(SEGMENTATION.file_name)))?,
            embedding: usable(&EMBEDDING, EmbeddingModel::load(&models_dir.join(EMBEDDING.file_name), thread_count()))?,
        })
    }
}

/// Neither the log nor the user gets the error itself: it has the path. Only missing files are downloaded, so a damaged one
/// has to go first.
fn usable<T>(file: &ModelFile, model: Result<T>) -> Result<T> {
    model.map_err(|_| {
        log::warn!("The speaker model {} cannot be used", file.file_name);
        anyhow!(UNUSABLE)
    })
}

impl Ears for Models {
    fn alone(&mut self, sound: &[f32]) -> Result<Vec<Range<usize>>> {
        let window = self.segmentation.window_samples;
        let mut windows = Vec::new();
        for (start, _) in windows_of(sound.len(), window) {
            let scores = Effort::Long.run(|| self.segmentation.run_batch(&[window_slice(sound, start, window)]))?;
            windows.extend(scores.iter().map(|scores| powerset_to_multilabel(scores)));
        }
        Ok(stretches(&windows, sound.len(), window, self.segmentation.geometry))
    }

    fn embed(&mut self, sound: &[f32]) -> Result<Vec<f32>> {
        Effort::Long.run(|| self.embedding.embed(sound))
    }
}

/// Where the windows of the segmentation model begin in a sound of this length, and the samples for which each of them is
/// asked. The last one ends with the sound, and has a part of the one before. The border is in the middle of this part: at
/// the end of the one before, the rest could be too short for a piece.
fn windows_of(length: usize, window: usize) -> Vec<(usize, Range<usize>)> {
    let last = length.saturating_sub(window);
    let starts: Vec<usize> = (0..length).step_by(window).map(|start| start.min(last)).collect();
    let between = starts.windows(2).map(|pair| (pair[0] + window + pair[1]) / 2);
    let borders: Vec<usize> = std::iter::once(0).chain(between).chain([length]).collect();
    starts.iter().zip(borders.windows(2)).map(|(start, borders)| (*start, borders[0]..borders[1])).collect()
}

/// The samples in which one local speaker is active and nobody else, from what the segmentation model says about
/// `windows_of` a sound of this length. A number means somebody else in the next window, so nothing goes on there. The
/// model can also give one number to two people before and after a pause.
fn stretches(windows: &[Vec<[f32; NUM_LOCAL]>], length: usize, window: usize, geometry: FrameGeometry) -> Vec<Range<usize>> {
    let pause = (PAUSE * geometry.sample_rate as f64 / geometry.frame_shift as f64).ceil() as usize;
    // As in the diarizer: what a frame says is about its middle
    let half_gap = geometry.frame_size.saturating_sub(geometry.frame_shift) / 2;
    let mut found = Vec::new();
    for (frames, (start, used)) in windows.iter().zip(windows_of(length, window)) {
        // The speaker, and the frames from the first to after the last one
        let mut stretches: Vec<(usize, Range<usize>)> = Vec::new();
        let mut is_open = false;
        for (frame, active) in frames.iter().enumerate() {
            let mut speakers = (0..NUM_LOCAL).filter(|&local| active[local] > 0.5);
            match (speakers.next(), speakers.next()) {
                (None, _) => {}
                (Some(_), Some(_)) => is_open = false,
                (Some(one), None) => {
                    match stretches.last_mut() {
                        Some((speaker, range)) if is_open && *speaker == one && frame - range.end < pause => range.end = frame + 1,
                        _ => stretches.push((one, frame..frame + 1)),
                    }
                    is_open = true;
                }
            }
        }
        let sample = |frame: usize| start + frame * geometry.frame_shift + half_gap;
        found.extend(stretches.into_iter().map(|(_, range)| sample(range.start).max(used.start)..sample(range.end).min(used.end)));
    }
    found.retain(|range| range.start < range.end);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diarization::assign::UNKNOWN;

    fn lines(lines: &[(&str, f64, f64)]) -> Vec<Turn> {
        lines.iter().map(|&(key, start_s, end_s)| Turn { start_s, end_s, key: key.to_string() }).collect()
    }

    fn assert_near(found: &[(f64, f64)], wanted: &[(f64, f64)]) {
        let is_near = |(a, b): (&(f64, f64), &(f64, f64))| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6;
        assert!(found.len() == wanted.len() && found.iter().zip(wanted).all(is_near), "{found:?} is not {wanted:?}");
    }

    fn total(areas: &[(f64, f64)]) -> f64 {
        areas.iter().map(|(start, end)| end - start).sum()
    }

    #[test]
    fn areas_have_no_time_of_others() {
        let meeting = lines(&[("a", 0.0, 10.0), ("b", 4.0, 6.0), ("a", 12.0, 14.0)]);
        assert_near(&areas(&meeting, "a"), &[(0.0, 3.7), (6.3, 10.0), (12.0, 14.0)]);
        // Nobody knows whose line it is, so it can be of somebody else
        let meeting = lines(&[("a", 0.0, 10.0), (UNKNOWN, 4.0, 6.0), ("a", 10.0, 14.0), ("b", 14.0, 20.0)]);
        assert_near(&areas(&meeting, "a"), &[(0.0, 3.7), (6.3, 13.7)]);
        assert!(areas(&meeting, "c").is_empty());
    }

    #[test]
    fn the_same_time_counts_once() {
        // In a call lines can overlap
        let meeting = lines(&[("a", 0.0, 8.0), ("a", 5.0, 10.0), ("b", 7.0, 9.0), ("b", 7.5, 8.0), ("a", 9.5, 9.8)]);
        assert_near(&areas(&meeting, "a"), &[(0.0, 6.7)]);
        let meeting = lines(&[("a", 0.0, 8.0), ("a", 5.0, 10.0)]);
        assert_near(&areas(&meeting, "a"), &[(0.0, 10.0)]);
    }

    #[test]
    fn areas_are_from_the_whole_meeting() {
        let hour: Vec<_> = (0..180).map(|i| ("a", i as f64 * 20.0, (i + 1) as f64 * 20.0)).collect();
        assert_near(&areas(&lines(&hour), "a"), &[(0.0, 60.0), (1770.0, 1830.0), (3540.0, 3600.0)]);
        // Also between the lines of others
        let hour: Vec<_> = (0..180).map(|i| (["a", "b"][i % 2], i as f64 * 20.0, (i + 1) as f64 * 20.0)).collect();
        let found = areas(&lines(&hour), "a");
        assert!((total(&found) - 180.0).abs() < 1e-6, "{found:?}");
        assert!(found.iter().any(|(_, end)| *end < 600.0) && found.iter().any(|(start, _)| *start > 3000.0), "{found:?}");
    }

    #[test]
    fn what_a_third_does_not_have_the_others_give() {
        let meeting = lines(&[("a", 100.0, 120.0), ("b", 1000.0, 2000.0), ("a", 2500.0, 2900.0), ("b", 2950.0, 3000.0)]);
        assert_near(&areas(&meeting, "a"), &[(100.0, 120.0), (2740.0, 2900.0)]);
    }

    #[test]
    fn short_words_take_no_time_from_the_rest() {
        // Too short for a piece, but together more than all that is listened to
        let mut meeting: Vec<_> = (0..300).map(|i| ("a", i as f64 * 2.0, i as f64 * 2.0 + 1.0)).collect();
        meeting.push(("a", 700.0, 760.0));
        assert_near(&areas(&lines(&meeting), "a"), &[(700.0, 760.0)]);
    }

    /// The samples of a made-up sound say who speaks: 1.0 and 1.3 are one person who does not always sound the same, 2.0 is
    /// somebody else, and 4.44 is like 1.0 by 0.44
    fn speech(parts: &[(f32, f64)]) -> Vec<f32> {
        parts.iter().flat_map(|&(who, seconds)| vec![who; (seconds * RATE as f64).round() as usize]).collect()
    }

    const NOT_A_NUMBER: f32 = 8.0;
    const ZEROS: f32 = 9.0;

    struct MadeUp {
        alone: fn(usize) -> Vec<Range<usize>>,
        /// Who was in each piece, and its seconds
        asked: Vec<(f32, f64)>,
    }

    impl Ears for MadeUp {
        fn alone(&mut self, sound: &[f32]) -> Result<Vec<Range<usize>>> {
            assert!(sound.len() >= samples(SHORTEST_PIECE), "No piece fits into this");
            Ok((self.alone)(sound.len()))
        }

        fn embed(&mut self, sound: &[f32]) -> Result<Vec<f32>> {
            let who = sound[0];
            assert!(sound.iter().all(|sample| *sample == who), "Two people are in one piece");
            self.asked.push((who, sound.len() as f64 / RATE as f64));
            let (sin, cos) = who.fract().sin_cos();
            // Not normalised, as those of the model
            Ok(match who.trunc() {
                NOT_A_NUMBER => vec![f32::NAN; 4],
                ZEROS => vec![0.0; 4],
                1.0 => vec![7.0 * cos, 7.0 * sin, 0.0, 0.0],
                4.0 => vec![who.fract(), (1.0 - who.fract().powi(2)).sqrt(), 0.0, 0.0],
                _ => vec![0.0, 0.0, 3.0 * cos, 3.0 * sin],
            })
        }
    }

    /// In every area one person speaks without a pause
    fn ears() -> MadeUp {
        MadeUp { alone: |length| vec![0..length], asked: Vec::new() }
    }

    /// These parts one after the other, each in an area of its own
    fn listen(parts: &[(f32, f64)]) -> (Result<Voice, NoVoice>, MadeUp) {
        let mut ears = ears();
        let mut end = 0.0;
        let areas: Vec<_> = parts.iter().map(|(_, seconds)| { end += seconds; (end - seconds, end) }).collect();
        (voice_in(&speech(parts), &areas, &mut ears).unwrap(), ears)
    }

    fn voice(parts: &[(f32, f64)]) -> Voice {
        listen(parts).0.unwrap_or_else(|reason| panic!("{reason:?}"))
    }

    fn reason(parts: &[(f32, f64)]) -> Option<NoVoice> {
        listen(parts).0.err()
    }

    /// Who is in a clip, one after the other
    fn heard_in(clip: &[f32]) -> Vec<f32> {
        let mut heard = clip.to_vec();
        heard.dedup();
        heard
    }

    #[test]
    fn pieces_are_short_and_of_one_person() {
        let mut ears = MadeUp { alone: |_| vec![0..9 * RATE, 10 * RATE..11 * RATE], ..ears() };
        let sound = speech(&[(2.0, 5.0), (1.0, 9.0), (2.0, 1.0), (1.0, 1.0)]);
        let voice = voice_in(&sound, &[(5.0, 16.0)], &mut ears).unwrap();
        assert_eq!(ears.asked, [(1.0, 4.5), (1.0, 4.5)]);
        assert_eq!(voice.err(), Some(NoVoice::TooLittle));
        // Equally long and about 4 s, so that nothing is left over
        let ears = listen(&[(1.0, 5.9), (1.0, 6.1), (1.0, 1.5), (1.0, 1.4)]).1;
        assert_eq!(ears.asked, [(1.0, 5.9), (1.0, 3.05), (1.0, 3.05), (1.0, 1.5)]);
    }

    #[test]
    fn a_piece_of_somebody_else_is_left_out() {
        let parts = [(1.0, 4.0), (1.3, 4.0), (1.1, 4.0), (2.0, 4.0), (1.2, 4.0), (1.4, 4.0), (1.0, 4.0)];
        let voice = voice(&parts);
        assert_eq!(voice.fingerprint.seconds, 24.0);
        assert!(voice.fingerprint.numbers[2..].iter().all(|x| *x == 0.0));
        assert_eq!(heard_in(&voice.clip), [1.0, 1.3, 1.1, 1.2, 1.4, 1.0]);
        assert_eq!(voice.clip.len(), 24 * RATE);
    }

    #[test]
    fn two_voices_are_no_voice() {
        for (one, other) in [(5, 5), (8, 7)] {
            let parts: Vec<_> = (0..one).map(|_| (1.0, 4.0)).chain((0..other).map(|_| (2.0, 4.0))).collect();
            assert_eq!(reason(&parts), Some(NoVoice::SeveralVoices), "{one} and {other}");
        }
        // As much of somebody else as can be left out, and a little more
        assert_eq!(voice(&[(1.0, 12.0), (2.0, 3.9)]).fingerprint.seconds, 12.0);
        assert_eq!(reason(&[(1.0, 12.0), (2.0, 4.1)]), Some(NoVoice::SeveralVoices));
        // Of so little nobody can tell
        assert_eq!(reason(&[(1.0, 4.0), (2.0, 4.0)]), Some(NoVoice::TooLittle));
    }

    #[test]
    fn one_voice_can_sound_different() {
        assert_eq!(voice(&[(1.0, 8.0), (4.46, 8.0)]).fingerprint.seconds, 16.0);
        assert_eq!(reason(&[(1.0, 8.0), (4.44, 8.0)]), Some(NoVoice::SeveralVoices));
    }

    #[test]
    fn an_area_can_go_past_the_end_of_the_sound() {
        let mut ears = ears();
        let voice = voice_in(&speech(&[(1.0, 12.0)]), &[(0.0, 15.0), (16.0, 20.0)], &mut ears).unwrap();
        assert!(voice.is_ok_and(|voice| voice.fingerprint.seconds == 12.0 && voice.clip.len() == 12 * RATE));
        assert_eq!(ears.asked.len(), 3);
    }

    #[test]
    fn the_pieces_are_from_all_areas() {
        let mut ears = ears();
        let sound = speech(&[(1.0, 60.0), (2.0, 10.0), (1.1, 60.0), (2.0, 10.0), (1.2, 60.0)]);
        let voice = voice_in(&sound, &[(0.0, 60.0), (70.0, 130.0), (140.0, 200.0)], &mut ears).unwrap();
        for who in [1.0, 1.1, 1.2] {
            assert_eq!(ears.asked.iter().filter(|asked| **asked == (who, 4.0)).count(), 5, "{:?}", ears.asked);
        }
        assert_eq!(ears.asked.len(), 15);
        assert!(voice.is_ok_and(|voice| voice.fingerprint.seconds == 60.0));
    }

    #[test]
    fn of_too_many_pieces_the_longest_are_taken() {
        // Two for each of the 15 that are wanted
        let longer = listen(&[(1.0, 2.0), (1.1, 4.0)].repeat(15)).1;
        assert_eq!(longer.asked, [(1.1, 4.0)].repeat(15));
        let equal = listen(&[(1.0, 4.0), (1.1, 4.0)].repeat(15)).1;
        assert_eq!(equal.asked, [(1.0, 4.0)].repeat(15));
        // All of the long ones are at the beginning, and still some are from the end
        let parts = [vec![(1.0, 5.0); 20], vec![(1.1, 2.0); 10]].concat();
        assert_eq!(listen(&parts).1.asked, [vec![(1.0, 5.0); 10], vec![(1.1, 2.0); 5]].concat());
    }

    #[test]
    fn ten_seconds_are_needed() {
        assert_eq!(reason(&[(1.0, 9.9)]), Some(NoVoice::TooLittle));
        assert_eq!(voice(&[(1.0, 10.0)]).fingerprint.seconds, 10.0);
        // Of the voice itself, not with the pieces that are left out
        assert_eq!(reason(&[(1.0, 9.0), (2.0, 2.0)]), Some(NoVoice::TooLittle));
        assert_eq!(reason(&[]), Some(NoVoice::TooLittle));
    }

    #[test]
    fn numbers_that_are_none_are_left_out() {
        let voice = voice(&[(1.0, 4.0), (NOT_A_NUMBER, 4.0), (1.0, 4.0), (ZEROS, 4.0), (1.0, 4.0)]);
        assert_eq!(voice.fingerprint.seconds, 12.0);
        assert!(voice.fingerprint.numbers == [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(heard_in(&voice.clip), [1.0]);
        assert_eq!(reason(&[(NOT_A_NUMBER, 12.0), (ZEROS, 12.0)]), Some(NoVoice::TooLittle));
    }

    #[test]
    fn a_clip_is_a_voice_already() {
        let of = |parts: &[(f32, f64)], alone: fn(usize) -> Vec<Range<usize>>| of_clip(&speech(parts), &mut MadeUp { alone, asked: Vec::new() }).unwrap();
        // Too short for a new voice, and the other model does not find its pieces alike
        let clip = |length: usize| if length == 8 * RATE { vec![0..4 * RATE, 4 * RATE..8 * RATE] } else { vec![0..length] };
        let kept = of(&[(1.0, 4.0), (4.1, 4.0)], clip).unwrap();
        assert_eq!(kept.seconds, 8.0);
        assert!((likeness(&kept, &voice(&[(1.0, 12.0)]).fingerprint) - 0.74).abs() < 0.01);
        // The same as from the meeting itself
        let voice = voice(&[(1.3, 12.0)]);
        let again = of(&[(1.3, 12.0)], clip).unwrap();
        assert!(again.numbers == voice.fingerprint.numbers && again.seconds == 12.0);
        assert!(of(&[(ZEROS, 8.0)], clip).is_none() && of(&[(1.0, 8.0)], |_| Vec::new()).is_none() && of(&[], clip).is_none());
    }

    #[test]
    fn ears_can_be_told_to_stop() {
        let left = std::cell::Cell::new(3);
        let is_over = || left.replace(left.get() - 1) == 0;
        let mut ears = Until { ears: ears(), is_over };
        // One look at the area, and two of its three pieces
        let error = voice_in(&speech(&[(1.0, 12.0)]), &[(0.0, 12.0)], &mut ears).err().unwrap();
        assert!(error.is::<Cancelled>());
        assert_eq!(ears.ears.asked.len(), 2);
    }

    #[test]
    fn less_than_ten_seconds_in_the_lines_are_not_listened_to() {
        assert!(are_enough(&[(0.0, 6.0), (10.0, 14.0)]) && !are_enough(&[(0.0, 6.0), (10.0, 13.9)]) && !are_enough(&[]));
    }

    #[test]
    fn longer_pieces_count_more() {
        let voice = voice(&[(1.0, 4.0), (1.0, 4.0), (1.6, 2.0)]);
        let numbers = &voice.fingerprint.numbers;
        let wanted = [8.0 + 2.0 * 0.6f32.cos(), 2.0 * 0.6f32.sin()];
        assert!((numbers[1] / numbers[0] - wanted[1] / wanted[0]).abs() < 1e-5);
        assert!((numbers.iter().map(|x| x * x).sum::<f32>() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn the_clip_is_the_surest_speech_in_its_order() {
        // The mean is near 1.4: 1.0 and 1.9 are the farthest from it
        let parts = [(1.0, 4.0), (1.5, 4.0), (1.3, 4.0), (1.9, 4.0), (1.4, 4.0), (1.45, 4.0), (1.35, 4.0), (1.42, 4.0), (1.38, 4.0)];
        let voice = voice(&parts);
        assert_eq!(voice.fingerprint.seconds, 36.0);
        assert_eq!(heard_in(&voice.clip), [1.5, 1.3, 1.4, 1.45, 1.35, 1.42, 1.38]);
        assert_eq!(voice.clip.len(), 28 * RATE);
    }

    #[test]
    fn the_clip_has_no_more_than_half_a_minute() {
        // The sixth piece does not fit any more, but the short one after it does
        let parts = [vec![(1.0, 5.5); 6], vec![(1.0, 2.0)]].concat();
        assert_eq!(voice(&parts).clip.len(), 59 * RATE / 2);
    }

    /// Frames of a tenth of a second, and windows of ten seconds
    const GEOMETRY: FrameGeometry = FrameGeometry { frame_shift: 1600, frame_size: 1800, sample_rate: RATE };

    /// So many frames in which these local speakers are active
    fn frames(parts: &[(&[usize], usize)]) -> Vec<[f32; NUM_LOCAL]> {
        let frame = |speakers: &[usize]| [0, 1, 2].map(|local| if speakers.contains(&local) { 1.0 } else { 0.0 });
        parts.iter().flat_map(|(speakers, count)| vec![frame(speakers); *count]).collect()
    }

    fn stretches_in(windows: &[Vec<[f32; NUM_LOCAL]>]) -> Vec<Range<usize>> {
        let frame = |sample: usize| { assert_eq!(sample % 1600, 100); sample / 1600 };
        let found = stretches(windows, windows.len() * 100 * 1600, 100 * 1600, GEOMETRY);
        found.into_iter().map(|range| frame(range.start)..frame(range.end)).collect()
    }

    #[test]
    fn a_change_of_the_speaker_ends_a_stretch() {
        assert_eq!(stretches_in(&[frames(&[(&[0], 30), (&[1], 30)])]), [0..30, 30..60]);
    }

    #[test]
    fn pauses_other_voices_and_a_new_window_end_a_stretch() {
        let pauses = frames(&[(&[], 5), (&[2], 20), (&[], 4), (&[2], 20), (&[], 5), (&[2], 20)]);
        assert_eq!(stretches_in(&[pauses]), [5..49, 54..74]);
        let together = frames(&[(&[0], 20), (&[0, 1], 2), (&[0], 20), (&[1], 1), (&[0], 20)]);
        assert_eq!(stretches_in(&[together]), [0..20, 22..42, 42..43, 43..63]);
        // The same number is somebody else there
        let window = frames(&[(&[0], 99), (&[], 1)]);
        assert_eq!(stretches_in(&[window.clone(), window]), [0..99, 100..199]);
    }

    #[test]
    fn a_stretch_ends_with_the_sound() {
        // The window is filled up with silence, but the model can hear somebody in it
        let window = frames(&[(&[0], 60), (&[], 10), (&[1], 30)]);
        assert_eq!(stretches(&[window], 50 * 1600, 100 * 1600, GEOMETRY), [100..50 * 1600]);
    }

    #[test]
    fn windows_that_share_time_do_not_give_it_twice() {
        let window = frames(&[(&[0], 100)]);
        assert_eq!(windows_of(110 * 1600, 100 * 1600), [(0, 0..55 * 1600), (10 * 1600, 55 * 1600..110 * 1600)]);
        let found = stretches(&[window.clone(), window], 110 * 1600, 100 * 1600, GEOMETRY);
        assert_eq!(found, [100..55 * 1600, 55 * 1600..110 * 1600]);
    }

    #[test]
    fn the_windows_have_all_of_the_sound_once() {
        let window = 10 * RATE;
        for tenths in 15..450 {
            let length = tenths * RATE / 10;
            let windows = windows_of(length, window);
            let mut end = 0;
            for (start, used) in &windows {
                assert_eq!(used.start, end);
                end = used.end;
                assert!(used.start >= *start && used.end <= start + window, "{tenths}: {windows:?}");
                // None is run for a rest, and only a short sound does not fill its window
                assert!(used.len() >= samples(SHORTEST_PIECE) && (start + window <= length || windows.len() == 1), "{tenths}: {windows:?}");
            }
            assert_eq!(end, length);
        }
    }

    /// As the segmentation model answers if one person speaks all the time
    fn always_the_same(length: usize) -> Vec<Range<usize>> {
        let geometry = FrameGeometry { frame_shift: 270, frame_size: 991, sample_rate: RATE };
        let windows: Vec<_> = windows_of(length, 10 * RATE).iter().map(|_| frames(&[(&[0], 589)])).collect();
        stretches(&windows, length, 10 * RATE, geometry)
    }

    #[test]
    fn a_little_more_than_a_window_is_enough() {
        for seconds in [10.1, 10.5, 11.4, 20.2] {
            let mut ears = MadeUp { alone: always_the_same, ..ears() };
            let voice = voice_in(&speech(&[(1.0, seconds)]), &[(0.0, seconds)], &mut ears).unwrap();
            let voice = voice.unwrap_or_else(|reason| panic!("{seconds}: {reason:?}"));
            assert!(seconds - voice.fingerprint.seconds < 0.2, "{seconds}: {}", voice.fingerprint.seconds);
        }
    }

    #[test]
    fn the_models_tell_nobody_where_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Anna");
        let error = || Models::load(&folder).err().unwrap();
        let missing = error();
        std::fs::create_dir(&folder).unwrap();
        for file in [SEGMENTATION, EMBEDDING] {
            std::fs::write(folder.join(file.file_name), "No model at all").unwrap();
        }
        for error in [missing, error()] {
            assert_eq!(
                format!("{error:?}"),
                "The speaker models cannot be used. Open the folder of the models in Settings > Application > Files, delete the folder \"diarization\" in it and try again: then Tandem downloads them anew."
            );
        }
    }

    #[test]
    fn a_fingerprint_can_be_kept() {
        let mut voice = voice(&[(1.3, 12.0)]).fingerprint;
        voice.numbers.resize(NUMBERS, 0.0);
        let bytes = voice.to_bytes();
        assert_eq!(bytes[..4], voice.numbers[0].to_le_bytes());
        let kept = Fingerprint::from_bytes(&bytes, 12.0).unwrap();
        assert!(kept.numbers == voice.numbers && kept.seconds == 12.0);
        assert!((likeness(&kept, &voice) - 1.0).abs() < 1e-5);
        // A part of a number is missing, or a whole one, or all, or there is one too many
        for wrong in [&bytes[..bytes.len() - 1], &bytes[..bytes.len() - 4], &[], &[&bytes[..], &[0; 4]].concat()] {
            assert!(Fingerprint::from_bytes(wrong, 12.0).is_err(), "{}", wrong.len());
        }
        // Nothing can be compared with such a voice
        for wrong in [f32::NAN, f32::INFINITY] {
            assert!(Fingerprint::from_bytes(&[&bytes[4..], &wrong.to_le_bytes()].concat(), 12.0).is_err());
        }
    }

    #[test]
    fn likeness_is_that_of_the_voices() {
        let [one, later, other] = [1.0, 1.6, 2.0].map(|who| voice(&[(who, 12.0)]).fingerprint);
        assert!((likeness(&one, &later) - 0.6f32.cos()).abs() < 1e-5);
        assert_eq!(likeness(&one, &other), 0.0);
        // Of another model
        assert_eq!(likeness(&one, &Fingerprint { numbers: vec![1.0], seconds: 12.0 }), 0.0);
    }
}
