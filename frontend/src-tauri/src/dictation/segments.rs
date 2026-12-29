//! When the parts of a dictation were said.

use crate::diarization::Turn;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    /// Seconds from the start of the sound
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// "1", "2" and so on, if they were asked for
    pub speaker: Option<String>,
    /// What the user calls this speaker. Older dictations do not have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A piece of the sound with its text, and where something is said in it
pub struct Spoken<'a> {
    pub text: &'a str,
    /// Seconds
    pub speech: Vec<(f64, f64)>,
}

/// One for each sentence. The models do not tell times, so a sentence gets as much of the speech as it has letters:
/// good enough to find it in the sound.
pub fn by_sentence(spoken: &Spoken) -> Vec<Segment> {
    let sentences = sentences(spoken.text);
    let letters: f64 = sentences.iter().map(|sentence| sentence.chars().count() as f64).sum();
    let length: f64 = spoken.speech.iter().map(|(start, end)| end - start).sum();
    // Where this much of the speech is over
    let at = |part: f64, is_start: bool| {
        let mut left = part * length;
        for (start, end) in &spoken.speech {
            let own = end - start;
            // A sentence begins after a pause and ends before it
            if left < own - 1e-6 || !is_start && left <= own + 1e-6 {
                return start + left;
            }
            left -= own;
        }
        spoken.speech.last().map_or(0.0, |(_, end)| *end)
    };
    let mut before = 0.0;
    let segment = |text: &str| {
        let from = before / letters;
        before += text.chars().count() as f64;
        Segment { start: at(from, true), end: at(before / letters, false), text: text.to_string(), ..Default::default() }
    };
    sentences.into_iter().map(segment).collect()
}

pub fn sentences(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut from = 0;
    let mut letters = text.char_indices().peekable();
    while let Some((index, letter)) = letters.next() {
        let is_end = matches!(letter, '.' | '!' | '?' | '…') && letters.peek().is_none_or(|(_, next)| next.is_whitespace());
        // Not after "Mr." or "2."
        if is_end && text[from..index].trim().chars().count() > 4 {
            let to = index + letter.len_utf8();
            found.push(text[from..to].trim());
            from = to;
        }
    }
    found.push(text[from..].trim());
    found.retain(|sentence| !sentence.is_empty());
    found
}

/// Who speaks from when to when, without tiny pieces: a word needs some sound around it.
pub fn stretches(turns: &[Turn], length: f64) -> Vec<Turn> {
    const SHORTEST: f64 = 0.4;
    let mut joined: Vec<Turn> = Vec::new();
    for turn in turns.iter().filter(|turn| turn.end_s - turn.start_s >= SHORTEST) {
        match joined.last_mut() {
            Some(last) if last.key == turn.key => last.end_s = turn.end_s,
            _ => joined.push(turn.clone()),
        }
    }
    // Up to the middle of the pause between two people, so that no word loses its edges
    for index in 1..joined.len() {
        let middle = (joined[index - 1].end_s + joined[index].start_s) / 2.0;
        joined[index - 1].end_s = middle;
        joined[index].start_s = middle;
    }
    if let Some(first) = joined.first_mut() {
        first.start_s = 0.0;
    }
    if let Some(last) = joined.last_mut() {
        last.end_s = length;
    }
    joined
}

/// Gives a speaker a name. An empty one brings the number back.
pub fn rename(segments: &mut [Segment], speaker: &str, name: &str) {
    /// As in the field of the page
    const LONGEST: usize = 80;
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST).collect();
    let name = Some(name).filter(|name| !name.is_empty());
    segments.iter_mut().filter(|segment| segment.speaker.as_deref() == Some(speaker)).for_each(|segment| segment.name = name.clone());
}

/// Gives everything that `from` has said to `into`, if one person was taken for two. A name that only one of them has stays.
pub fn merge(segments: &mut [Segment], from: &str, into: &str) {
    let name_of = |speaker: &str| segments.iter().find(|segment| segment.speaker.as_deref() == Some(speaker)).and_then(|segment| segment.name.clone());
    let name = name_of(into).or_else(|| name_of(from));
    for segment in segments.iter_mut().filter(|segment| segment.speaker.as_deref().is_some_and(|speaker| speaker == from || speaker == into)) {
        (segment.speaker, segment.name) = (Some(into.to_string()), name.clone());
    }
}

/// "Speaker 1: ..." or "Anna: ..." on its own line for each change
pub fn transcript(segments: &[Segment]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut last = None;
    for segment in segments {
        match lines.last_mut().filter(|_| last == Some(&segment.speaker)) {
            Some(line) => {
                line.push(' ');
                line.push_str(&segment.text);
            }
            None => lines.push(match (&segment.name, &segment.speaker) {
                (Some(name), _) => format!("{name}: {}", segment.text),
                (None, Some(speaker)) => format!("Speaker {speaker}: {}", segment.text),
                (None, None) => segment.text.clone(),
            }),
        }
        last = Some(&segment.speaker);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_have_their_place_in_the_speech() {
        // Ten seconds of speech with a pause of two in the middle
        let spoken = Spoken { text: "Good morning all. This is longer than it.", speech: vec![(1.0, 5.0), (7.0, 13.0)] };
        let found = by_sentence(&spoken);
        assert_eq!(found.iter().map(|segment| segment.text.as_str()).collect::<Vec<_>>(), ["Good morning all.", "This is longer than it."]);
        assert_eq!((found[0].start, found[1].end), (1.0, 13.0));
        assert!((found[0].end - 7.25).abs() < 0.01 && found[1].start == found[0].end, "{found:?}");
        let even = by_sentence(&Spoken { text: "Abcdefg. Abcdefg.", speech: vec![(0.0, 2.0), (3.0, 5.0)] });
        assert_eq!((even[0].end, even[1].start), (2.0, 3.0));
        assert!(by_sentence(&Spoken { text: " ", speech: vec![(0.0, 1.0)] }).is_empty());
        assert_eq!(sentences("Mr. Smith has 2.5 dogs. No end"), ["Mr. Smith has 2.5 dogs.", "No end"]);
    }

    #[test]
    fn speakers_have_their_lines() {
        let turn = |start_s, end_s, key: &str| Turn { start_s, end_s, key: key.into() };
        let turns = [turn(0.5, 2.0, "a"), turn(2.2, 3.0, "a"), turn(4.0, 6.0, "b"), turn(6.0, 6.1, "a"), turn(6.2, 8.0, "b")];
        assert_eq!(stretches(&turns, 9.0), [turn(0.0, 3.5, "a"), turn(3.5, 9.0, "b")]);
        let text = transcript(&[said("1", "Hello."), said("1", "Are you there?"), said("2", "Yes.")]);
        assert_eq!(text, "Speaker 1: Hello. Are you there?\nSpeaker 2: Yes.");
    }

    fn said(speaker: &str, text: &str) -> Segment {
        Segment { end: 1.0, text: text.into(), speaker: Some(speaker.into()), ..Default::default() }
    }

    #[test]
    fn speakers_get_names_and_can_be_one_person() {
        // As older versions have written it
        let mut segments: Vec<Segment> = serde_json::from_str(
            r#"[{"start":0,"end":1,"text":"Hello.","speaker":"1"},{"start":1,"end":2,"text":"Yes.","speaker":"2"},{"start":2,"end":3,"text":"Good.","speaker":"3"}]"#,
        )
        .unwrap();
        rename(&mut segments, "2", "  Anna\nExample ");
        assert_eq!(transcript(&segments), "Speaker 1: Hello.\nAnna Example: Yes.\nSpeaker 3: Good.");
        merge(&mut segments, "2", "3");
        assert_eq!(transcript(&segments), "Speaker 1: Hello.\nAnna Example: Yes. Good.");
        assert!(segments[1..].iter().all(|segment| segment.speaker.as_deref() == Some("3")));
        rename(&mut segments, "3", " ");
        assert_eq!(transcript(&segments), "Speaker 1: Hello.\nSpeaker 3: Yes. Good.");
        assert!(!serde_json::to_string(&segments).unwrap().contains("name"));
        // Two people can have the same name
        rename(&mut segments, "1", "Anna");
        rename(&mut segments, "3", "Anna");
        assert_eq!(transcript(&segments), "Anna: Hello.\nAnna: Yes. Good.");
        rename(&mut segments, "1", &"a".repeat(200));
        assert_eq!(segments[0].name.as_ref().unwrap().len(), 80);
    }
}
