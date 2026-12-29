//! Words that the user wants to see written in one way.

use super::{store, text};
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;

const FILE: &str = "dictation-vocabulary.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub word: String,
    /// What is written instead. Without it the word only has this spelling: the models are told it, and near misses
    /// are corrected.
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

/// What was heard, and the word of the vocabulary that was probably meant
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Miss {
    pub heard: String,
    meant: String,
}

impl Miss {
    /// If one of these is a real word, it was not misheard.
    pub fn forms(&self) -> Vec<String> {
        // A name can have been written with a small letter. But "apple" is one word, and "Apple" is what was meant.
        let is_only_case = self.heard.to_lowercase() == self.meant.to_lowercase();
        if is_only_case { vec![self.heard.clone()] } else { vec![self.heard.clone(), text::upper_first(&self.heard)] }
    }
}

/// Shorter words are like too many others
const FEWEST_LETTERS: usize = 5;

impl Vocabulary {
    /// Words that sound like exactly one of the vocabulary and differ from it by a letter, or two in a long word.
    /// They can still be real words: ask a dictionary before `correct`.
    pub fn near_misses(&self, text: &str) -> Vec<Miss> {
        let is_plain = |word: &&str| word.chars().all(char::is_alphabetic) && word.chars().count() >= FEWEST_LETTERS;
        let spellings: Vec<&str> = self.spellings().into_iter().map(str::trim).filter(is_plain).collect();
        // Everything that the user has written there is right as it is
        let own = self.0.iter().flat_map(|entry| [Some(entry.word.as_str()), entry.replacement.as_deref()]).flatten();
        let own: HashSet<&str> = own.flat_map(|text| text.split(|c: char| !c.is_alphabetic())).collect();
        let own_in_any_case: HashSet<String> = own.iter().map(|word| word.to_lowercase()).collect();
        let mut seen = HashSet::new();
        let mut misses = Vec::new();
        for heard in words(text).map(|place| &text[place]).filter(|word| seen.insert(*word)) {
            // Capitals are a name of their own
            if own.contains(heard) || heard.chars().count() < FEWEST_LETTERS || heard.chars().all(char::is_uppercase) {
                continue;
            }
            let lower = heard.to_lowercase();
            let is_known = own_in_any_case.contains(&lower);
            let is_meant = |meant: &str| if is_known { meant.to_lowercase() == lower } else { is_misheard(&lower, &meant.to_lowercase()) };
            let mut meant = spellings.iter().filter(|spelling| is_meant(spelling));
            if let (Some(meant), None) = (meant.next(), meant.next()) {
                // An entry in small letters says nothing about the start of a sentence
                let begins = heard.starts_with(char::is_uppercase) && meant.chars().all(char::is_lowercase);
                let meant = if begins { text::upper_first(meant) } else { meant.to_string() };
                if meant != heard {
                    misses.push(Miss { heard: heard.to_string(), meant });
                }
            }
        }
        misses
    }
}

pub fn correct(text: &str, misses: &[Miss]) -> String {
    let mut corrected = String::with_capacity(text.len());
    let mut from = 0;
    for place in words(text) {
        if let Some(miss) = misses.iter().find(|miss| miss.heard == text[place.clone()]) {
            corrected.push_str(&text[from..place.start]);
            corrected.push_str(&miss.meant);
            from = place.end;
        }
    }
    corrected + &text[from..]
}

/// Where whole words of letters stand. Not the parts of an address, of a name of a file or of a word with a hyphen.
fn words(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    static WORD: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\p{L}+").expect("a valid pattern"));
    const JOINTS: [char; 9] = ['-', '_', '@', '/', '\\', '#', '&', '=', '~'];
    WORD.find_iter(text).map(|word| word.range()).filter(|place| {
        let (before, mut after) = (text[..place.start].chars().next_back(), text[place.end..].chars());
        let next = after.next();
        let is_joint = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || JOINTS.contains(&c));
        let has_dot = before == Some('.') || matches!(next, Some('.' | ':')) && after.next().is_some_and(|c| !c.is_whitespace() && !matches!(c, '.' | '"' | '”' | '»' | ')'));
        !is_joint(before) && !is_joint(next) && !has_dot
    })
}

/// Both in small letters. The first letter and the consonants have to sound the same, and another ending is no mistake.
fn is_misheard(heard: &str, meant: &str) -> bool {
    let is_cyrillic = |word: &[char]| word.iter().all(|c| matches!(c, '\u{400}'..='\u{52f}'));
    let is_latin = |word: &[char]| word.iter().all(|c| c.is_ascii() || matches!(c, '\u{c0}'..='\u{24f}'));
    let letters = |word: &str| word.chars().map(|c| if c == 'ё' { 'е' } else { c }).collect::<Vec<char>>();
    let (heard, meant) = (letters(heard), letters(meant));
    if !(is_cyrillic(&heard) && is_cyrillic(&meant) || is_latin(&heard) && is_latin(&meant)) {
        return false;
    }
    let shorter = heard.len().min(meant.len());
    let most = match shorter {
        0..FEWEST_LETTERS => 0,
        FEWEST_LETTERS..9 => 1,
        _ => 2,
    };
    let distance = distance(&heard, &meant);
    let same = heard.iter().zip(&meant).take_while(|(a, b)| a == b).count();
    let ending = heard.len().max(meant.len()) - same;
    // "Айвазовского" and "Kowalska" are forms of the name. In Russian two forms can also end with the same letter.
    let is_form = ending <= if is_cyrillic(&heard) || distance > 1 { 3 } else { 1 };
    let begins_alike = same > 0 || sounds(&heard[..1]) == sounds(&meant[..1]) && !sounds(&heard[..1]).is_empty();
    distance <= most && !is_form && begins_alike && sounds(&heard) == sounds(&meant)
}

/// The consonants, where those that are easily taken for each other are one. Vowels are left out: they are what is
/// misheard most.
fn sounds(word: &[char]) -> Vec<char> {
    let mut sounds = Vec::new();
    for (index, letter) in word.iter().enumerate() {
        let next = word.get(index + 1);
        let sound = match letter {
            'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'j' | 'h' | 'à'..='æ' | 'è'..='ï' | 'ò'..='ö' | 'ø'..='ý' | 'ÿ' | 'ā' | 'ă' | 'ą' | 'ē' | 'ę'
            | 'ě' | 'ī' | 'ı' | 'ō' | 'ő' | 'œ' | 'ū' | 'ů' | 'ű' => continue,
            'а' | 'е' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я' | 'й' | 'ь' | 'ъ' | 'і' | 'ї' | 'є' | 'ў' => continue,
            'p' if next == Some(&'h') => 'f',
            'c' if matches!(next, Some('e' | 'i' | 'y')) => 's',
            'b' | 'p' | 'б' | 'п' => 'p',
            'd' | 't' | 'д' | 'т' => 't',
            'c' | 'k' | 'q' | 'g' | 'к' | 'г' | 'х' | 'ґ' => 'k',
            's' | 'z' | 'с' | 'з' | 'ц' => 's',
            'f' | 'v' | 'w' | 'в' | 'ф' => 'f',
            'ж' | 'ш' | 'щ' | 'ч' => 'ш',
            other => *other,
        };
        if sounds.last() != Some(&sound) {
            sounds.push(sound);
        }
    }
    sounds
}

/// How many letters have to be changed, added or left out
fn distance(from: &[char], to: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=to.len()).collect();
    for (index, letter) in from.iter().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], index + 1);
        for (column, other) in to.iter().enumerate() {
            let changed = diagonal + usize::from(letter != other);
            diagonal = row[column + 1];
            row[column + 1] = changed.min(diagonal + 1).min(row[column] + 1);
        }
    }
    row[to.len()]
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

    fn corrected(words: &[&str], text: &str) -> String {
        let vocabulary = Vocabulary(words.iter().map(|word| Entry { word: word.to_string(), replacement: None }).collect());
        correct(text, &vocabulary.near_misses(text))
    }

    #[test]
    fn a_misheard_word_gets_its_spelling() {
        for (word, heard, written) in [
            ("Kubernetes", "We run Cubernetes, and kubernetis too.", "We run Kubernetes, and Kubernetes too."),
            ("Meetily", "Meetaly's window. (Meetely)", "Meetily's window. (Meetily)"),
            ("Tailwind", "Use Tailwynd.", "Use Tailwind."),
            ("Zoetrope", "a zoetrop, a Zoitrope", "a zoetrop, a Zoetrope"),
            ("Айвазовский", "Картина Айвозовский, музей Айвазофский.", "Картина Айвазовский, музей Айвазовский."),
            ("Кандинский", "Это Кондинский.", "Это Кандинский."),
            // Only its case, and an entry in small letters
            ("PostgreSQL", "a postgresql base", "a PostgreSQL base"),
            ("kubectl", "Kubektl runs, kubektl too.", "Kubectl runs, kubectl too."),
        ] {
            assert_eq!(corrected(&[word], heard), written, "{word}");
        }
    }

    #[test]
    fn other_words_stay() {
        for (words, text) in [
            // Forms of a name
            (vec!["Айвазовский"], "Картины Айвазовского, об Айвазовском, к Айвазовской, Айвазовские."),
            (vec!["Кандинский", "Пушкин"], "У Кандинской. Пушкина, Пушкину, Пушкины."),
            (vec!["Kowalski", "Meetily"], "Kowalska, Kowalskiej, Kowalskim. Two Meetilys."),
            (vec!["Virtanen"], "Virtasen talo."),
            // Another sound, another beginning, too many letters
            (vec!["Mariya", "Tailwind"], "Marina and Tailbind."),
            (vec!["Anika"], "Onika came."),
            (vec!["Meetily"], "Mitaly, Metal, Meetingly."),
            // Too short
            (vec!["Priya", "Groq", "Лида"], "Pria, Grok, Леда."),
            // Both could be meant, or it is in the vocabulary itself
            (vec!["Marlen", "Marlin"], "Marlan came."),
            (vec!["Marlen", "Marlin", "the Marlon file"], "Marlin and Marlon."),
            // Addresses, files, parts of words, and capitals
            (vec!["Meetily"], "meetaly.com, a@meetaly.io, meetaly_2, src/meetaly, meetaly-app, #meetaly, MEETALY, https://meetaly"),
            // Entries that are no single word
            (vec!["New York", "C++", "GPT-4"], "Nev York, C+, GPT-5"),
            // Another alphabet
            (vec!["Митяев"], "Mityaev"),
        ] {
            assert_eq!(corrected(&words, text), text, "{words:?}");
        }
    }

    #[test]
    fn a_dictionary_is_asked_about_what_was_heard() {
        let entry = |word: &str, new: Option<&str>| Entry { word: word.into(), replacement: new.map(str::to_string) };
        let vocabulary = Vocabulary(vec![entry("Meetily", None), entry("Slack", None), entry("budget", Some("BUDGET")), entry("Example", Some("Main Street"))]);
        // "Meatily" is a word, "slack" too
        let misses = vocabulary.near_misses("meatily, slack, budgat, and Exemple.");
        let forms: Vec<Vec<String>> = misses.iter().map(Miss::forms).collect();
        assert_eq!(forms, [vec!["meatily".to_string(), "Meatily".into()], vec!["slack".into()], vec!["budgat".into(), "Budgat".into()]]);
        assert_eq!(correct("budgat, meatily", &misses[2..]), "BUDGET, meatily");
        assert_eq!(correct("Nothing", &[]), "Nothing");
    }
}
