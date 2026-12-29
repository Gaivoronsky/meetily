//! The last words of the live transcript.

use std::collections::BTreeMap;

const LETTERS: usize = 160;

#[derive(Default)]
pub struct Phrases(BTreeMap<u64, String>);

impl Phrases {
    /// Add a phrase and return the last words of all.
    pub fn add(&mut self, sequence_id: u64, text: &str) -> String {
        self.0.insert(sequence_id, text.trim().to_string());
        // Forget what no longer fits
        while self.0.values().skip(1).map(|phrase| phrase.chars().count() + 1).sum::<usize>() > LETTERS {
            self.0.pop_first();
        }
        self.text()
    }

    pub fn text(&self) -> String {
        let phrases: Vec<&str> = self.0.values().map(String::as_str).collect();
        last_words(&phrases.join(" ")).to_string()
    }
}

pub fn last_words(text: &str) -> &str {
    words_after(text, text.chars().count().saturating_sub(LETTERS))
}

/// The same for a text that grows with every moment. Its start moves only now and then, because all lines break anew with it.
pub fn last_words_steadily(text: &str) -> &str {
    const STEP: usize = 2 * LETTERS;
    words_after(text, text.chars().count().saturating_sub(LETTERS) / STEP * STEP)
}

/// The whole words after so many letters
fn words_after(text: &str, excess: usize) -> &str {
    let Some((start, _)) = text.char_indices().nth(excess).filter(|_| excess > 0) else { return text };
    let (before, end) = text.split_at(start);
    if before.ends_with(char::is_whitespace) {
        return end.trim_start();
    }
    // Some languages have no spaces
    end.find(char::is_whitespace).map_or(end, |space| end[space..].trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_are_in_order() {
        let mut phrases = Phrases::default();
        assert_eq!(phrases.add(7, "Hello."), "Hello.");
        assert_eq!(phrases.add(9, " and you? "), "Hello. and you?");
        assert_eq!(phrases.add(8, "How are you"), "Hello. How are you and you?");
        // A better version of the same phrase
        assert_eq!(phrases.add(9, "And you?"), "Hello. How are you And you?");
    }

    #[test]
    fn only_the_last_whole_words_stay() {
        let mut phrases = Phrases::default();
        let mut shown = String::new();
        for id in 0..100 {
            shown = phrases.add(id, &format!("слово{id} и ещё"));
        }
        assert!(shown.ends_with("слово99 и ещё"));
        assert!((140..=LETTERS).contains(&shown.chars().count()), "{shown}");
        assert!(["слово", "и ", "ещё "].iter().any(|word| shown.starts_with(word)), "{shown}");
        assert!(phrases.0.len() < 20);
    }

    #[test]
    fn the_start_of_a_growing_text_stays() {
        let text: String = (0..400).map(|index| format!("слово{index} ")).collect();
        let ends = text.char_indices().map(|(end, _)| end).skip(1);
        let shown: Vec<&str> = ends.map(|end| last_words_steadily(&text[..end])).collect();
        let starts = shown.windows(2).filter(|two| !two[1].starts_with(two[0])).count();
        assert_eq!(starts, (text.chars().count() - LETTERS) / (2 * LETTERS));
        assert!(shown.iter().skip(LETTERS).all(|shown| (LETTERS - 10..=3 * LETTERS).contains(&shown.chars().count())));
        assert_eq!(last_words_steadily("Hello."), "Hello.");
    }

    #[test]
    fn a_long_phrase_is_cut() {
        let words = "word ".repeat(100);
        assert_eq!(Phrases::default().add(0, &words), "word ".repeat(32).trim());
        assert_eq!(Phrases::default().add(0, &"語".repeat(500)), "語".repeat(LETTERS));
    }
}
