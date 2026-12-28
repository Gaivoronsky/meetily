//! Words that the user wants to see written in one way.

use super::store;
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "dictation-vocabulary.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub word: String,
    /// What is written instead. Without it the word only tells its spelling to the language model.
    #[serde(default)]
    pub replacement: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vocabulary(pub Vec<Entry>);

impl Vocabulary {
    pub fn load(data_dir: &Path) -> anyhow::Result<Self> {
        Ok(store::load(&data_dir.join(FILE))?.unwrap_or_default())
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        store::save(&data_dir.join(FILE), self)
    }

    /// Whole words in any case. Longer entries first, and a replacement is not replaced again,
    /// also when it was in the text before.
    pub fn replace(&self, text: &str) -> String {
        let mut entries: Vec<(&str, &str)> = self
            .0
            .iter()
            .filter_map(|entry| Some((entry.word.trim(), entry.replacement.as_deref()?)))
            .filter(|(word, _)| !word.is_empty())
            .collect();
        entries.sort_by_key(|(word, _)| std::cmp::Reverse(word.chars().count()));

        // Text that is done, or still open for the next entries
        let mut parts: Vec<(String, bool)> = vec![(text.to_string(), false)];
        // A finished one stays as it is, also at the start of a sentence, where the language model writes it
        // with a capital letter. Unless only its case is what the user wants.
        let finished = entries.iter().map(|(word, replacement)| {
            let is_about_case = word.to_lowercase() == replacement.to_lowercase();
            (*replacement, None, !is_about_case)
        });
        let open = entries.iter().map(|(word, replacement)| (*word, Some(*replacement), true));
        for (word, replacement, any_case) in finished.chain(open).filter(|(word, ..)| !word.trim().is_empty()) {
            let Some(pattern) = pattern(word, any_case) else { continue };
            parts = parts
                .into_iter()
                .flat_map(|(part, is_done)| if is_done { vec![(part, true)] } else { split(&part, &pattern, replacement) })
                .collect();
        }
        parts.into_iter().map(|(part, _)| part).collect()
    }

    /// The spellings for the language model. Not what other replacements write, such as a whole address: they are
    /// applied here, and nobody else has to know them.
    pub fn spellings(&self) -> Vec<&str> {
        self.0
            .iter()
            .filter_map(|entry| match entry.replacement.as_deref() {
                None => Some(entry.word.as_str()),
                Some(replacement) => (replacement.to_lowercase() == entry.word.to_lowercase()).then_some(replacement),
            })
            .collect()
    }
}

fn pattern(word: &str, any_case: bool) -> Option<regex::Regex> {
    let words: Vec<String> = word.split_whitespace().map(regex::escape).collect();
    // \b only where the entry begins or ends with a letter: "C++" ends with none
    let edge = |letter: Option<char>| if letter.is_some_and(|c| c.is_alphanumeric() || c == '_') { r"\b" } else { "" };
    let (start, end) = (edge(word.chars().next()), edge(word.chars().last()));
    RegexBuilder::new(&format!("{start}{}{end}", words.join(r"\s+"))).case_insensitive(any_case).build().ok()
}

fn split(text: &str, pattern: &regex::Regex, replacement: Option<&str>) -> Vec<(String, bool)> {
    let mut parts = Vec::new();
    let mut from = 0;
    for found in pattern.find_iter(text) {
        parts.push((text[from..found.start()].to_string(), false));
        parts.push((replacement.unwrap_or(found.as_str()).to_string(), true));
        from = found.end();
    }
    parts.push((text[from..].to_string(), false));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replace(entries: &[(&str, &str)], text: &str) -> String {
        let entries = entries.iter().map(|(word, new)| Entry { word: word.to_string(), replacement: Some(new.to_string()) });
        Vocabulary(entries.collect()).replace(text)
    }

    #[test]
    fn whole_words_are_replaced_in_any_case() {
        assert_eq!(replace(&[("by the way", "BTW")], "By  the way, by the ways."), "BTW, by the ways.");
        assert_eq!(replace(&[("митли", "Meetily")], "Открой Митли, не митлиный."), "Открой Meetily, не митлиный.");
    }

    #[test]
    fn signs_are_only_signs() {
        assert_eq!(replace(&[("C++", "Rust")], "I like C++."), "I like Rust.");
        assert_eq!(replace(&[("price", "$1 \\0")], "the price"), "the $1 \\0");
        assert_eq!(replace(&[("a.b", "x")], "aXb a.b"), "aXb x");
    }

    #[test]
    fn longer_entries_win_and_nothing_is_replaced_twice() {
        let entries = [("york", "Y"), ("new york", "NYC"), ("nyc", "wrong")];
        assert_eq!(replace(&entries, "New York and York"), "NYC and Y");
    }

    #[test]
    fn replacing_twice_is_the_same_as_once() {
        let entries = [("budget", "BUDGET"), ("address", "my address: Main Street"), ("york", "Y")];
        let once = replace(&entries, "Yes, the budget, the address and York.");
        assert_eq!(once, "Yes, the BUDGET, the my address: Main Street and Y.");
        assert_eq!(replace(&entries, &once), once);
        let sentence = "My address: Main Street. The BUDGET.";
        assert_eq!(replace(&entries, sentence), sentence);
    }

    #[test]
    fn a_word_without_a_replacement_changes_nothing() {
        let vocabulary = Vocabulary(vec![Entry { word: "Priya".into(), replacement: None }]);
        assert_eq!(vocabulary.replace("priya"), "priya");
        assert_eq!(vocabulary.spellings(), ["Priya"]);
        let entry = |word: &str, new: &str| Entry { word: word.into(), replacement: Some(new.into()) };
        let vocabulary = Vocabulary(vec![entry("my address", "Example Street 1"), entry("meetily", "Meetily")]);
        assert_eq!(vocabulary.spellings(), ["Meetily"]);
    }
}
