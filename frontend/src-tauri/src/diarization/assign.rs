//! Which speaker said which part of a transcript.
use super::Turn;
use crate::audio::vad::SpeechSegment;
use std::collections::BTreeMap;
use std::ops::Range;

/// `Turn::key` where nobody knows who speaks. Without such a turn the words would go to a speaker next to them.
pub const UNKNOWN: &str = "unknown";
/// A word this far from any turn has no known speaker.
pub const NEAREST_TURN_MAX_GAP_S: f64 = 1.0;
/// Words of one speaker surrounded by another count as a separate remark only from this length:
/// shorter ones are usually timing noise.
const MIN_REMARK_S: f64 = 0.4;
/// How far a speaker change may move to a sentence end. Word times and turns are not exact.
const SENTENCE_SNAP_WORDS: usize = 2;
const SENTENCE_SNAP_S: f64 = 0.6;
/// Shortest audio piece that is transcribed on its own: Whisper returns no text for less.
const MIN_TRANSCRIBED_PIECE_S: f64 = 1.0;

/// A word with its time in the recording, in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct TimedWord {
    pub text: String,
    pub start_s: f64,
    pub end_s: f64,
}

/// Consecutive words of one speaker.
#[derive(Debug, Clone, PartialEq)]
pub struct Remark {
    pub speaker: Option<String>,
    pub words: Range<usize>,
}

fn overlap(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.1.min(b.1) - a.0.max(b.0)).max(0.0)
}

/// The speaker heard longest between `start_s` and `end_s`, else the closest one. `turns` are in
/// time order and do not overlap.
pub fn speaker_at(start_s: f64, end_s: f64, turns: &[Turn]) -> Option<&str> {
    let first = turns.partition_point(|turn| turn.end_s + NEAREST_TURN_MAX_GAP_S < start_s);
    let near = turns[first..].iter().take_while(|turn| turn.start_s <= end_s + NEAREST_TURN_MAX_GAP_S);

    let mut heard: Vec<(&str, f64)> = Vec::new();
    let mut nearest: Option<(&str, f64)> = None;
    for turn in near {
        let seconds = overlap((start_s, end_s), (turn.start_s, turn.end_s));
        if seconds > 0.0 {
            match heard.iter_mut().find(|(key, _)| *key == turn.key) {
                Some((_, total)) => *total += seconds,
                None => heard.push((&turn.key, seconds)),
            }
        }
        let gap = (turn.start_s - end_s).max(start_s - turn.end_s).max(0.0);
        if nearest.map_or(true, |(_, best)| gap < best) {
            nearest = Some((&turn.key, gap));
        }
    }
    heard
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .or(nearest)
        .map(|(key, _)| key)
}

/// Lines of a transcript as turns. Where two overlap, the shorter one counts: it is a remark while somebody else speaks on.
pub fn without_overlap(lines: Vec<Turn>) -> Vec<Turn> {
    fill(Vec::new(), lines)
}

/// Adds the lines where nobody speaks yet, the shorter ones first.
fn fill(mut turns: Vec<Turn>, mut lines: Vec<Turn>) -> Vec<Turn> {
    lines.sort_by(|a, b| (a.end_s - a.start_s).total_cmp(&(b.end_s - b.start_s)));
    for line in lines {
        let mut free = Vec::new();
        let mut start_s = line.start_s;
        for turn in turns.iter().filter(|turn| turn.end_s > line.start_s && turn.start_s < line.end_s) {
            free.push((start_s, turn.start_s));
            start_s = turn.end_s;
        }
        free.push((start_s, line.end_s));
        free.retain(|(start_s, end_s)| start_s < end_s);
        turns.extend(free.into_iter().map(|(start_s, end_s)| Turn { start_s, end_s, key: line.key.clone() }));
        turns.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    }
    turns
}

/// The lines of the user of a call and those of the others, as turns. `user` and `others` are the times at which each side
/// says something now.
///
/// A speaker is on one side, the one that covers more of all the lines with this key. One side does not say two things at
/// once, so what another speaker of a side has already does not count for it. So the surest speakers come first, and whoever
/// speaks only during the words of the other side comes last. An unknown line can be of anybody: it goes to the side that
/// covers more of it, and to both if they cover the same.
pub fn by_side(lines: Vec<Turn>, user: &[(f64, f64)], others: &[(f64, f64)]) -> (Vec<Turn>, Vec<Turn>) {
    /// Seconds. Less is not a difference
    const SAME: f64 = 0.01;
    let (unknown, known): (Vec<Turn>, Vec<Turn>) = lines.into_iter().partition(|line| line.key == UNKNOWN);
    let mut by_key: BTreeMap<String, Vec<Turn>> = BTreeMap::new();
    for line in known {
        by_key.entry(line.key.clone()).or_default().push(line);
    }
    // And how many seconds more the side of the user covers
    let mut speakers: Vec<(Vec<Turn>, f64)> =
        by_key.into_values().map(|lines| { let more = covered(&lines, user) - covered(&lines, others); (lines, more) }).collect();
    // Of two who are equally sure, whoever says less comes first. Otherwise a short word could lose its side to a longer line around it
    let compare = |(one, one_more): &(Vec<Turn>, f64), (other, other_more): &(Vec<Turn>, f64)| {
        let sureness = |more: &f64| (more.abs() / SAME).round();
        sureness(one_more).total_cmp(&sureness(other_more)).then(length(other).total_cmp(&length(one)))
    };
    let (mut of_user, mut of_others) = (Vec::new(), Vec::new());
    while let Some(surest) = (0..speakers.len()).max_by(|a, b| compare(&speakers[*a], &speakers[*b])) {
        let (lines, more) = speakers.swap_remove(surest);
        // If there is no difference, the parts around the lines are more likely theirs if they are short
        let is_user = if more.abs() > SAME { more > 0.0 } else { around(&lines, user) < around(&lines, others) };
        let taken: Vec<_> = lines.iter().map(|line| (line.start_s, line.end_s)).collect();
        for (lines, more) in &mut speakers {
            let seconds = covered(lines, &taken);
            *more += if is_user { -seconds } else { seconds };
        }
        for line in lines {
            // Where only one side says anything, it is that one, and without any the line tells nothing
            let line = [line];
            match (covered(&line, user) > 0.0, covered(&line, others) > 0.0) {
                (false, false) => {}
                (true, by_others) if is_user || !by_others => of_user.extend(line),
                _ => of_others.extend(line),
            }
        }
    }
    // Of an unknown line only the times tell the side. It takes nothing from anybody who is known there
    let more = |line: &Turn| { let line = std::slice::from_ref(line); covered(line, user) - covered(line, others) };
    let unknown_of_user = unknown.iter().filter(|line| more(line) > -SAME).cloned().collect();
    let unknown_of_others = unknown.iter().filter(|line| more(line) < SAME).cloned().collect();
    (fill(without_overlap(of_user), unknown_of_user), fill(without_overlap(of_others), unknown_of_others))
}

fn length(lines: &[Turn]) -> f64 {
    lines.iter().map(|line| line.end_s - line.start_s).sum()
}

/// Seconds of the lines that are in these times
fn covered(lines: &[Turn], times: &[(f64, f64)]) -> f64 {
    lines.iter().flat_map(|line| times.iter().map(|time| overlap((line.start_s, line.end_s), *time))).sum()
}

/// Seconds of the parts in which the lines are
fn around(lines: &[Turn], parts: &[(f64, f64)]) -> f64 {
    let lengths = |line: &Turn| parts.iter().filter(|part| overlap((line.start_s, line.end_s), **part) > 0.0).map(|(start, end)| end - start).sum::<f64>();
    lines.iter().map(lengths).sum()
}

pub fn ends_sentence(word: &str) -> bool {
    word.trim_end_matches(['"', '»', '”', ')'])
        .ends_with(['.', '?', '!', '…', '。', '？', '！'])
}

/// Split the words of a segment into remarks, one speaker each.
pub fn split_into_remarks(words: &[TimedWord], turns: &[Turn]) -> Vec<Remark> {
    let mut speakers: Vec<Option<&str>> =
        words.iter().map(|word| speaker_at(word.start_s, word.end_s, turns)).collect();

    // Noise: a few words given to someone else in the middle of a remark.
    let runs = runs_of(&speakers);
    for window in runs.windows(3) {
        let [before, run, after] = window else { continue };
        let seconds = words[run.end - 1].end_s - words[run.start].start_s;
        if speakers[before.start] == speakers[after.start] && seconds < MIN_REMARK_S {
            let speaker = speakers[before.start];
            speakers[run.clone()].fill(speaker);
        }
    }

    // People change at sentence ends far more often than next to them.
    let changes: Vec<usize> = runs_of(&speakers).iter().skip(1).map(|run| run.start).collect();
    for change in changes {
        let (before, after) = (speakers[change - 1], speakers[change]);
        let near = |i: usize| (words[i - 1].end_s - words[change - 1].end_s).abs() <= SENTENCE_SNAP_S;
        let sentence_start = (change.saturating_sub(SENTENCE_SNAP_WORDS).max(1)
            ..=(change + SENTENCE_SNAP_WORDS).min(words.len() - 1))
            .filter(|&i| ends_sentence(&words[i - 1].text) && near(i))
            .min_by_key(|&i| i.abs_diff(change));
        match sentence_start {
            Some(i) if i < change => speakers[i..change].fill(after),
            Some(i) if i > change => speakers[change..i].fill(before),
            _ => {}
        }
    }

    runs_of(&speakers)
        .into_iter()
        .map(|words| Remark { speaker: speakers[words.start].map(str::to_string), words })
        .collect()
}

/// Renumber speaker keys in the order the speakers appear in the transcript, so that a speaker
/// whose words were not recognized leaves no gap.
pub fn number_by_appearance(speakers: Vec<Option<String>>) -> Vec<Option<String>> {
    let mut seen: Vec<String> = Vec::new();
    speakers
        .into_iter()
        .map(|speaker| {
            let speaker = speaker?;
            let index = seen.iter().position(|known| *known == speaker).unwrap_or_else(|| {
                seen.push(speaker);
                seen.len() - 1
            });
            Some(format!("spk_{}", index))
        })
        .collect()
}

fn runs_of(speakers: &[Option<&str>]) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for i in 0..speakers.len() {
        match runs.last_mut() {
            Some(run) if speakers[run.start] == speakers[i] => run.end = i + 1,
            _ => runs.push(i..i + 1),
        }
    }
    runs
}

/// Cut speech segments where the speaker changes, for engines that do not report word times.
pub fn split_segments_at_turns(
    segments: Vec<SpeechSegment>,
    turns: &[Turn],
    sample_rate: usize,
) -> Vec<SpeechSegment> {
    let mut pieces = Vec::with_capacity(segments.len());
    for segment in segments {
        let (start, end) = (segment.start_timestamp_ms / 1000.0, segment.end_timestamp_ms / 1000.0);
        let mut cuts: Vec<f64> = Vec::new();
        let mut last_key: Option<&str> = None;
        for turn in turns.iter().filter(|t| overlap((start, end), (t.start_s, t.end_s)) > 0.0) {
            let previous = cuts.last().copied().unwrap_or(start);
            let is_change = last_key.is_some_and(|key| key != turn.key);
            if is_change
                && turn.start_s - previous >= MIN_TRANSCRIBED_PIECE_S
                && end - turn.start_s >= MIN_TRANSCRIBED_PIECE_S
            {
                cuts.push(turn.start_s);
            }
            last_key = Some(&turn.key);
        }
        if cuts.is_empty() {
            pieces.push(segment);
            continue;
        }
        let index = |seconds: f64| {
            (((seconds - start) * sample_rate as f64) as usize).min(segment.samples.len())
        };
        let edges: Vec<f64> = [start].into_iter().chain(cuts).chain([end]).collect();
        for edge in edges.windows(2) {
            let last = edge[1] == end;
            let to = if last { segment.samples.len() } else { index(edge[1]) };
            pieces.push(SpeechSegment {
                samples: segment.samples[index(edge[0]).min(to)..to].to_vec(),
                start_timestamp_ms: edge[0] * 1000.0,
                end_timestamp_ms: edge[1] * 1000.0,
                confidence: segment.confidence,
            });
        }
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(start_s: f64, end_s: f64, key: &str) -> Turn {
        Turn { start_s, end_s, key: key.to_string() }
    }

    /// Words of 0.5 s each, one after another.
    fn words(text: &str) -> Vec<TimedWord> {
        text.split(' ')
            .enumerate()
            .map(|(i, word)| TimedWord {
                text: word.to_string(),
                start_s: i as f64 * 0.5,
                end_s: i as f64 * 0.5 + 0.5,
            })
            .collect()
    }

    fn remarks(text: &str, turns: &[Turn]) -> Vec<(Option<String>, String)> {
        let words = words(text);
        split_into_remarks(&words, turns)
            .into_iter()
            .map(|remark| {
                let text: Vec<&str> = words[remark.words].iter().map(|w| w.text.as_str()).collect();
                (remark.speaker, text.join(" "))
            })
            .collect()
    }

    fn said(speaker: &str, text: &str) -> (Option<String>, String) {
        (Some(speaker.to_string()), text.to_string())
    }

    #[test]
    fn a_segment_is_split_where_the_speaker_changes() {
        let turns = [turn(0.0, 1.5, "a"), turn(1.5, 3.0, "b")];
        assert_eq!(
            remarks("we should start now go ahead", &turns),
            [said("a", "we should start"), said("b", "now go ahead")]
        );
        assert_eq!(remarks("one two", &turns), [said("a", "one two")]);
        assert!(split_into_remarks(&[], &turns).is_empty());
    }

    #[test]
    fn a_change_moves_to_a_sentence_end_nearby() {
        // The turn changes one word too late, then one word too early.
        let late = [turn(0.0, 2.0, "a"), turn(2.0, 4.0, "b")];
        assert_eq!(
            remarks("shall we begin? yes let us begin now", &late),
            [said("a", "shall we begin?"), said("b", "yes let us begin now")]
        );
        let early = [turn(0.0, 1.0, "a"), turn(1.0, 4.0, "b")];
        assert_eq!(
            remarks("shall we begin? yes let us begin now", &early),
            [said("a", "shall we begin?"), said("b", "yes let us begin now")]
        );
        let far = [turn(0.0, 3.0, "a"), turn(3.0, 4.0, "b")];
        assert_eq!(remarks("shall we begin? yes let us begin now", &far)[1], said("b", "begin now"));
    }

    #[test]
    fn noise_inside_a_remark_does_not_split_it() {
        let turns = [turn(0.0, 1.05, "a"), turn(1.05, 1.4, "b"), turn(1.4, 4.0, "a")];
        let mut words = words("this is just one remark");
        words[2].start_s = 1.05;
        words[2].end_s = 1.4;
        assert_eq!(split_into_remarks(&words, &turns).len(), 1);
        // A whole word from someone else is a remark.
        let turns = [turn(0.0, 1.0, "a"), turn(1.0, 1.5, "b"), turn(1.5, 4.0, "a")];
        assert_eq!(remarks("I agree. Yes. So then", &turns).len(), 3);
    }

    #[test]
    fn words_outside_turns_go_to_the_nearest_speaker_or_nobody() {
        let turns = [turn(1.0, 2.0, "a"), turn(6.0, 7.0, "b")];
        assert_eq!(speaker_at(0.2, 0.5, &turns), Some("a"));
        assert_eq!(speaker_at(2.4, 2.6, &turns), Some("a"));
        assert_eq!(speaker_at(3.5, 4.0, &turns), None);
        assert_eq!(speaker_at(5.5, 5.8, &turns), Some("b"));
        assert_eq!(speaker_at(1.0, 1.5, &[]), None);
    }

    #[test]
    fn of_two_lines_at_once_the_shorter_one_counts() {
        let lines = vec![turn(0.0, 20.0, "a"), turn(5.0, 6.0, "b"), turn(5.5, 9.0, "c"), turn(19.0, 22.0, "b"), turn(30.0, 31.0, "a"), turn(30.0, 31.0, "a")];
        let expected = [
            turn(0.0, 5.0, "a"), turn(5.0, 6.0, "b"), turn(6.0, 9.0, "c"), turn(9.0, 19.0, "a"), turn(19.0, 22.0, "b"), turn(30.0, 31.0, "a"),
        ];
        assert_eq!(without_overlap(lines), expected);
        assert!(without_overlap(Vec::new()).is_empty());
        // What is added gets only the time that is left, also if it is shorter
        let filled = fill(vec![turn(2.0, 5.0, "a")], vec![turn(1.0, 3.0, "b"), turn(3.0, 4.0, "b"), turn(8.0, 9.0, "b")]);
        assert_eq!(filled, [turn(1.0, 2.0, "b"), turn(2.0, 5.0, "a"), turn(8.0, 9.0, "b")]);
    }

    #[test]
    fn speakers_are_numbered_in_the_order_they_appear() {
        let keys = |keys: &[&str]| -> Vec<Option<String>> {
            keys.iter().map(|key| (!key.is_empty()).then(|| key.to_string())).collect()
        };
        assert_eq!(
            number_by_appearance(keys(&["spk_4", "", "spk_0", "spk_4", "spk_2"])),
            keys(&["spk_0", "", "spk_1", "spk_0", "spk_2"])
        );
    }

    #[test]
    fn segments_are_cut_at_changes_but_not_into_slivers() {
        let segment = SpeechSegment {
            samples: (0..100).map(|n| n as f32).collect(),
            start_timestamp_ms: 10_000.0,
            end_timestamp_ms: 20_000.0,
            confidence: 1.0,
        };
        let turns = [turn(9.0, 14.0, "a"), turn(14.0, 14.5, "b"), turn(14.5, 19.5, "a"), turn(19.5, 21.0, "b")];
        let pieces = split_segments_at_turns(vec![segment.clone()], &turns, 10);
        let spans: Vec<(f64, f64, usize)> = pieces
            .iter()
            .map(|p| (p.start_timestamp_ms, p.end_timestamp_ms, p.samples.len()))
            .collect();
        assert_eq!(spans, [(10_000.0, 14_000.0, 40), (14_000.0, 20_000.0, 60)]);
        assert_eq!(split_segments_at_turns(vec![segment], &turns[..1], 10).len(), 1);
    }
}
