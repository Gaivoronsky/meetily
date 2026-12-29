//! Words that the user wants to see written in one way.

use super::{store, text};
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;

const FILE: &str = "dictation-vocabulary.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub word: String,
    /// What is written instead. Without it the word only has this spelling: the models are told it, and near misses
    /// are corrected.
    #[serde(default)]
    pub replacement: Option<String>,
    /// Claude has made this replacement, see by_claude.rs. It is the user's own one as soon as he changes it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_claude: bool,
}

impl Entry {
    pub fn is_replacement_by_claude(&self) -> bool {
        self.by_claude && self.replacement.is_some()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vocabulary(pub Vec<Entry>);

impl Vocabulary {
    pub fn load(data_dir: &Path) -> anyhow::Result<Self> {
        Ok(store::load(&data_dir.join(FILE))?.unwrap_or_default())
    }

    /// For a dictation, from its first word to its text: what was written with other words is thrown away. Nobody reads an
    /// answer before the agent gets it, and Claude must not write its own permission.
    pub fn of_dictation(data_dir: &Path, is_answer: bool) -> Self {
        let all = Self::load(data_dir).unwrap_or_else(|e| {
            log::error!("The vocabulary is not readable: {}", e);
            Self::default()
        });
        if is_answer { all.without_replacements_by_claude() } else { all }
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

    pub fn without_replacements_by_claude(self) -> Self {
        Self(self.0.into_iter().filter(|entry| !entry.is_replacement_by_claude()).collect())
    }

    /// Also if the user has said the same words, because a text does not tell where it is from
    pub fn has_replacement_by_claude(&self, text: &str) -> bool {
        let is_in_it = |replacement: &str| !replacement.is_empty() && text.contains(replacement);
        self.0.iter().filter(|entry| entry.by_claude).any(|entry| entry.replacement.as_deref().is_some_and(is_in_it))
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

/// What was heard, and what of the vocabulary was probably meant
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Miss {
    /// A word, or several with one space between them
    pub heard: String,
    meant: String,
    /// The forms of each word that was no mistake if a dictionary knows it
    doubtful: Vec<Vec<String>>,
    /// With other letters each of these words has to be a mistake. If only capitals or spaces differ, one is enough.
    has_other_letters: bool,
}

impl Miss {
    /// What a dictionary has to be asked about
    pub fn forms(&self) -> Vec<String> {
        self.doubtful.concat()
    }

    /// Real words were not misheard. `unknown`: the forms that are in no dictionary
    pub fn is_sure(&self, unknown: &[String]) -> bool {
        let is_no_word = |forms: &Vec<String>| forms.iter().all(|form| unknown.contains(form));
        if self.has_other_letters { self.doubtful.iter().all(is_no_word) } else { self.doubtful.iter().any(is_no_word) }
    }
}

/// Shorter words are like too many others. A short name is corrected only if both spellings sound the same.
const FEWEST_LETTERS: usize = 5;
const FEWEST_OF_NAME: usize = 3;

/// The words that the user has written in the vocabulary. They are right as they are.
struct Own<'a> {
    words: HashSet<&'a str>,
    in_any_case: HashSet<String>,
}

impl Own<'_> {
    /// Capitals are a name of their own
    fn is_misheard(&self, heard: &str, meant: &str) -> bool {
        let lower = heard.to_lowercase();
        !heard.chars().all(char::is_uppercase)
            && !self.in_any_case.contains(&lower)
            && (is_misheard(&lower, &meant.to_lowercase()) || is_spelled_alike(heard, meant))
    }
}

impl Vocabulary {
    fn own(&self) -> Own<'_> {
        let texts = self.0.iter().flat_map(|entry| [Some(entry.word.as_str()), entry.replacement.as_deref()]).flatten();
        let words: HashSet<&str> = texts.flat_map(|text| text.split(|c: char| !c.is_alphabetic())).collect();
        let in_any_case = words.iter().map(|word| word.to_lowercase()).collect();
        Own { words, in_any_case }
    }

    /// Words that sound like exactly one of the vocabulary and differ from it by a letter, or two in a long word, and
    /// terms of several words with such a word in them. They can still be real words: ask a dictionary before `correct`.
    pub fn near_misses(&self, text: &str) -> Vec<Miss> {
        let own = self.own();
        let is_plain = |word: &&str| {
            let length = word.chars().count();
            word.chars().all(char::is_alphabetic) && (length >= FEWEST_LETTERS || length >= FEWEST_OF_NAME && word.contains(char::is_uppercase))
        };
        let spellings: Vec<&str> = self.spellings().into_iter().map(str::trim).filter(is_plain).collect();
        let places: Vec<Range<usize>> = words(text).collect();
        let mut seen = HashSet::new();
        let mut misses = self.missed_terms(text, &places, &own);
        for heard in places.into_iter().map(|place| &text[place]).filter(|word| seen.insert(*word)) {
            if own.words.contains(heard) || heard.chars().count() < FEWEST_OF_NAME || heard.chars().all(char::is_uppercase) {
                continue;
            }
            let lower = heard.to_lowercase();
            let is_known = own.in_any_case.contains(&lower);
            let is_meant = |meant: &str| if is_known { meant.to_lowercase() == lower } else { own.is_misheard(heard, meant) };
            let mut meant = spellings.iter().filter(|spelling| is_meant(spelling));
            if let (Some(meant), None) = (meant.next(), meant.next()) {
                // A name can have been written with a small letter. But "apple" is one word, and "Apple" is what was meant.
                let forms = if is_known { vec![heard.to_string()] } else { forms_of(heard) };
                misses.extend(miss(heard, meant, vec![forms], true));
            }
        }
        misses
    }

    /// Terms of several words where one was misheard or has lost its capital, and terms that were heard in one word more
    /// or in fewer than they have, such as "Kuber netes"
    fn missed_terms(&self, text: &str, places: &[Range<usize>], own: &Own) -> Vec<Miss> {
        // By their first sound, because a long text and a long vocabulary make many pairs
        let mut terms: HashMap<char, Vec<Vec<&str>>> = HashMap::new();
        for term in self.spellings() {
            let words: Vec<&str> = term.split_whitespace().collect();
            let is_plain = words.iter().all(|word| word.chars().all(char::is_alphabetic));
            if is_plain && words.concat().chars().count() >= FEWEST_LETTERS {
                terms.entry(first_sound(words[0])).or_default().push(words);
            }
        }
        let mut seen = HashSet::new();
        let mut misses = Vec::new();
        for start in 0..places.len() {
            let Some(terms) = terms.get(&first_sound(&text[places[start].clone()])) else { continue };
            let most = terms.iter().map(Vec::len).max().unwrap_or(0) + 1;
            for count in 1..=most.min(places.len() - start) {
                let places = &places[start..start + count];
                if count > 1 && &text[places[count - 2].end..places[count - 1].start] != " " {
                    break;
                }
                let whole = &text[places[0].start..places[count - 1].end];
                let heard: Vec<&str> = whole.split(' ').collect();
                let mut found = terms.iter().filter_map(|term| Some((term, doubts(&heard, term, own)?)));
                if let (Some((term, (doubtful, has_other_letters))), None) = (found.next(), found.next()) {
                    if seen.insert(whole) {
                        misses.extend(miss(whole, &term.join(" "), doubtful, has_other_letters));
                    }
                }
            }
        }
        misses
    }
}

/// If `heard` can be `term`: the forms of the words that speak against it if they are real ones, and whether these have
/// other letters. A single word that was heard as one is not looked at here.
fn doubts(heard: &[&str], term: &[&str], own: &Own) -> Option<(Vec<Vec<String>>, bool)> {
    if heard.len() != term.len() {
        // "bnb" is no word and tells that "air bnb" was one name, but a single letter tells nothing
        let is_whole = heard.concat().to_lowercase() == term.concat().to_lowercase();
        let doubtful = || heard.iter().filter(|word| word.chars().count() >= FEWEST_OF_NAME).map(|word| forms_of(word)).collect();
        return is_whole.then(|| (doubtful(), false));
    }
    let is_same = |heard: &str, meant: &str| heard == meant || heard.to_lowercase() == meant.to_lowercase() && !heard.chars().all(char::is_uppercase);
    let mut other = Vec::new();
    for (heard, meant) in heard.iter().zip(term) {
        if term.len() < 2 || !is_same(heard, meant) && !own.is_misheard(heard, meant) {
            return None;
        }
        if !is_same(heard, meant) {
            other.push(forms_of(heard));
        }
    }
    if other.is_empty() {
        // Every word of "deep work" is one, whatever the vocabulary has in capitals. But "claude" is none.
        return Some((heard.iter().map(|word| vec![word.to_string()]).collect(), false));
    }
    Some((other, true))
}

/// Words that begin with another one do not sound alike
fn first_sound(word: &str) -> char {
    let first = word.to_lowercase().chars().next().unwrap_or_default();
    sounds(&[first]).first().copied().unwrap_or(if first == 'ё' { 'е' } else { first })
}

fn forms_of(heard: &str) -> Vec<String> {
    vec![heard.to_string(), text::upper_first(heard)]
}

/// Nothing if it is written there as it should be
fn miss(heard: &str, meant: &str, doubtful: Vec<Vec<String>>, has_other_letters: bool) -> Option<Miss> {
    // An entry in small letters says nothing about the start of a sentence
    let begins = heard.starts_with(char::is_uppercase) && !meant.contains(char::is_uppercase);
    let meant = if begins { text::upper_first(meant) } else { meant.to_string() };
    (meant != heard).then(|| Miss { heard: heard.to_string(), meant, doubtful, has_other_letters })
}

/// Of several that begin at the same word the longest counts.
pub fn correct(text: &str, misses: &[Miss]) -> String {
    let places: Vec<Range<usize>> = words(text).collect();
    let mut corrected = String::with_capacity(text.len());
    let mut from = 0;
    for place in &places {
        if place.start < from {
            continue;
        }
        let is_here = |miss: &&Miss| {
            let end = place.start + miss.heard.len();
            text[place.start..].starts_with(&miss.heard) && places.iter().any(|place| place.end == end)
        };
        if let Some(miss) = misses.iter().filter(is_here).max_by_key(|miss| miss.heard.len()) {
            corrected.push_str(&text[from..place.start]);
            corrected.push_str(&miss.meant);
            from = place.start + miss.heard.len();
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

/// Two spellings of a short name that nobody can hear apart, such as "Anja" and "Anya". Another vowel makes another name:
/// "Lida" is not "Leda". In small letters it is an ordinary word.
fn is_spelled_alike(heard: &str, meant: &str) -> bool {
    let is_name = |word: &str| word.starts_with(char::is_uppercase) && word.chars().count() >= FEWEST_OF_NAME;
    let is_short = heard.chars().count().min(meant.chars().count()) < FEWEST_LETTERS;
    is_short && is_name(heard) && is_name(meant) && as_heard(heard) == as_heard(meant)
}

/// A name without what only its spelling has: double letters, accents, and an "h" that nobody says
fn as_heard(name: &str) -> String {
    let plain = |c: char| match c {
        'à'..='å' => 'a',
        'è'..='ë' => 'e',
        'ё' | 'э' => 'е',
        'ì'..='ï' => 'i',
        'ò'..='ö' | 'ø' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        'ñ' => 'n',
        'ł' => 'l',
        other => other,
    };
    let letters: Vec<char> = name.to_lowercase().chars().map(plain).collect();
    let is_vowel = |c: Option<&char>| c.is_some_and(|c| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y'));
    let mut heard = String::new();
    for (index, letter) in letters.iter().enumerate() {
        let (last, next) = (index.checked_sub(1).and_then(|last| letters.get(last)), letters.get(index + 1));
        let letter = match letter {
            // "Sarah", "John", "Martha", "Ralph"
            'h' if last == Some(&'t') || last == Some(&'p') || is_vowel(last) && !is_vowel(next) => continue,
            'p' if next == Some(&'h') => 'f',
            'c' | 'q' if !matches!(next, Some('e' | 'i' | 'y' | 'h')) => 'k',
            // The first vowel makes another name: "Mya" is not "Mia", and "Jan" is not "Ian"
            'j' | 'y' if last.is_some() && !(is_vowel(next) && !heard.contains(['a', 'e', 'i', 'o', 'u'])) => 'i',
            'w' => 'v',
            other => *other,
        };
        if !heard.ends_with(letter) {
            heard.push(letter);
        }
    }
    heard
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
        let entries = entries.iter().map(|(word, new)| Entry { word: word.to_string(), replacement: Some(new.to_string()), ..Default::default() });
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
        let vocabulary = Vocabulary(vec![Entry { word: "Priya".into(), ..Default::default() }]);
        assert_eq!(vocabulary.replace("priya"), "priya");
        assert_eq!(vocabulary.spellings(), ["Priya"]);
        let entry = |word: &str, new: &str| Entry { word: word.into(), replacement: Some(new.into()), ..Default::default() };
        let vocabulary = Vocabulary(vec![entry("my address", "Example Street 1"), entry("meetily", "Meetily")]);
        assert_eq!(vocabulary.spellings(), ["Meetily"]);
    }

    #[test]
    fn an_answer_to_an_agent_has_no_words_of_claude_from_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let entry = |word: &str, new: &str, by_claude| Entry { word: word.into(), replacement: Some(new.into()), by_claude, ..Default::default() };
        // Those that only change capitals are told to the voice model too
        Vocabulary(vec![entry("meetily", "Meetily", false), entry("nordwind", "NordWind", true)]).save(dir.path()).unwrap();
        let spelled = |is_answer| Vocabulary::of_dictation(dir.path(), is_answer).spellings().into_iter().map(str::to_string).collect::<Vec<_>>();
        assert_eq!((spelled(false), spelled(true)), (vec!["Meetily".to_string(), "NordWind".into()], vec!["Meetily".to_string()]));
    }

    fn corrected(words: &[&str], text: &str) -> String {
        let vocabulary = Vocabulary(words.iter().map(|word| Entry { word: word.to_string(), ..Default::default() }).collect());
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
            // Short names with another vowel are other names, and so are those with another beginning
            (vec!["Лида", "Dana", "Mila"], "Леда, Люда, Лиза. Dina, Dena, Danas. Mina, Milo, Mile."),
            (vec!["Mia"], "Mya, Maya, Mea."),
            (vec!["Jan", "Theo", "Joan", "Ken"], "Ian, Yan, Jane. Leo, Cleo. Johan. Chen, Kent."),
            // In small letters it is no name, and two letters are too few
            (vec!["Priya", "Groq", "Bo"], "pria, grok, Boh."),
            // Both could be meant, or it is in the vocabulary itself
            (vec!["Marlen", "Marlin"], "Marlan came."),
            (vec!["Marlen", "Marlin", "the Marlon file"], "Marlin and Marlon."),
            // Addresses, files, parts of words, and capitals
            (vec!["Meetily"], "meetaly.com, a@meetaly.io, meetaly_2, src/meetaly, meetaly-app, #meetaly, MEETALY, https://meetaly"),
            // Entries that are no words of letters
            (vec!["C++", "GPT-4"], "C+, GPT-5"),
            // Another alphabet
            (vec!["Митяев"], "Mityaev"),
        ] {
            assert_eq!(corrected(&words, text), text, "{words:?}");
        }
    }

    #[test]
    fn a_short_name_gets_the_spelling_that_sounds_the_same() {
        for (word, heard, written) in [
            ("Priya", "Pria is here. Is Prija there?", "Priya is here. Is Priya there?"),
            ("Anya", "Ask Anja, Ania and Annya.", "Ask Anya, Anya and Anya."),
            ("Groq", "We use Grok, and groq too.", "We use Groq, and Groq too."),
            ("Zoë", "Zoe and Zoé.", "Zoë and Zoë."),
            ("Jon", "John's car.", "Jon's car."),
            ("Sara", "Sarah came.", "Sara came."),
            ("Ralf", "Ralph, Marta.", "Ralf, Marta."),
            ("Инна", "Пришла Ина.", "Пришла Инна."),
            ("Рэй", "Это Рей.", "Это Рэй."),
        ] {
            assert_eq!(corrected(&[word], heard), written, "{word}");
        }
    }

    #[test]
    fn a_term_of_several_words_gets_its_spelling() {
        for (term, heard, written) in [
            ("Claude Code", "I asked Klaude Code, and klaude code's answer.", "I asked Claude Code, and Claude Code's answer."),
            ("Anya Petrova", "Ask Anja Petrowa.", "Ask Anya Petrova."),
            ("Яндекс Трекер", "Открой Яндекс Трэкер.", "Открой Яндекс Трекер."),
            ("New York", "Nev York", "New York"),
            // Only capitals
            ("New York", "from new york", "from New York"),
            // In one word more, or in fewer
            ("Kubernetes", "We run Kuber netes here.", "We run Kubernetes here."),
            ("Airbnb", "Book an air bnb.", "Book an Airbnb."),
            ("Claude Code", "Ask Claudecode.", "Ask Claude Code."),
            ("pull request", "Pullrequest, pullrequest.", "Pull request, pull request."),
        ] {
            assert_eq!(corrected(&[term], heard), written, "{term}");
        }
        // The longer one counts where both begin
        assert_eq!(corrected(&["Kubernetes", "Kubernetes Engine"], "Cubernetes engine and Cubernetes."), "Kubernetes Engine and Kubernetes.");
    }

    #[test]
    fn words_that_are_no_term_stay() {
        for (terms, text) in [
            // Forms, another word, other signs between them, and parts of longer words
            (vec!["Anya Petrova"], "Anya Petrovas Buch. Anya Peterson. Petrova Anya."),
            (vec!["Яндекс Трекер"], "В Яндекс Трекере, у Яндекса Трекер."),
            (vec!["Claude Code"], "Klaude, Code. Klaude-Code. Klaude\nCode. Klaude  Code. Klaude Code-Review. KLAUDE CODE. Klaude Coder."),
            // Both could be meant, or it is an entry of its own
            (vec!["Marlen Code", "Marlin Code"], "Marlan Code"),
            (vec!["Marlen Code", "Marlan"], "Marlan Code"),
            (vec!["TypeScript", "Type Script"], "type script"),
            // A term with other signs is not looked at
            (vec!["GPT-4 Turbo", "C++ Builder"], "GPT-4 turbo, C++ builder"),
            (vec!["", " "], "Nothing here."),
        ] {
            assert_eq!(corrected(&terms, text), text, "{terms:?}");
        }
    }

    /// Names and terms that are close to ordinary words
    const TRICKY: [&str; 32] = [
        "Anya", "Mia", "Lea", "Jon", "Kai", "Tim", "Max", "Ben", "Roy", "Ira", "Groq", "Zoë", "Лида", "Аня", "Ира", "Ян", "Инна", "Рэй", "Мэй", "Meetily",
        "Claude Code", "Deep Work", "Open Space", "Red Team", "Offene Frage", "Neuer Plan", "Новый План", "Первый Шаг", "TypeScript", "YouTube", "Hausmeister", "Нетология",
    ];
    const ORDINARY: [&str; 33] = [
        "Can you open the space next to the red team's desk?", "Open space is rare, and deep work needs it.", "The cloud code runs in a cloud.",
        "He will type script names by hand, and you tube down the river.", "Then I ate a lemon by the lake. My aim was to be on time.", "May I leave now? Lay it down, and join us at ten.",
        "Tom, Tina and Dan went home. Any man can do it.", "Mix the milk, and tie the knot. Is it a boy or a toy?", "Air is free. Era by era, the area grew.", "Zoo tickets are cheap. So what?",
        "Grow the crop. A grog is a drink.", "Anyone here? Ann, Mya's friend, met Leo and her son.",
        "Die offene Frage ist, ob der neue Plan gut ist.", "Der Hausmeister geht im Haus, Meister Müller auch.", "Im Mai kam der Kahn an den Kai, und die Leere war groß.",
        "Leg das bitte hin. Lehrer lesen viel, und ihre Lehre ist gut.", "Mama sagt: Am See ist es im Juni schön. Miau!", "Bin ich dran? Bei ihm bin ich gern, und im Team bin ich neu.",
        "Ihr seid da. Ihre Uhr geht vor. Irre, oder?", "Ein offener Plan, eine neue Frage, neuer Mut.", "Das Rot im Raum ist mir zu laut. Rate mal!", "Ja, Jan kommt. Jonas und Tina auch. Ohne Max geht es nicht.",
        "Первый шаг сделан, а новый план ещё нет.", "Новый планшет лежит на первом этаже. Шагом марш!", "Яна и Рая ушли. Иней на окне, иней на траве.", "Люди идут. Лида, Люда и Лёня уже там.",
        "Мой май, твой май. Май был тёплым, а мыло кончилось.", "Аня, Оня и Ваня поют. А она не поёт.", "Ира спит. Ирина читает, и Ирма тоже. Мир!", "Рай далеко. Реи скрипят, рой гудит, рейс отменён.",
        "Нет, логия здесь ни при чём. Не то логика.", "Инна дома, а Ивана нет. Иная жизнь, иные дни.", "Ян пришёл. Янтарь дорог. Я не знаю, а ты?",
    ];

    #[test]
    fn ordinary_sentences_stay_as_they_are() {
        let vocabulary = Vocabulary(TRICKY.iter().map(|word| Entry { word: word.to_string(), ..Default::default() }).collect());
        for sentence in ORDINARY {
            let misses = vocabulary.near_misses(sentence);
            // No word gets other letters, even if no dictionary knew it
            let letters = |text: &str| text.to_lowercase().replace(' ', "");
            for miss in misses.iter().filter(|miss| letters(&miss.heard) != letters(&miss.meant)) {
                panic!("{sentence}: {miss:?}");
            }
            // And with a dictionary that knows them, none gets a capital or loses a space
            assert!(!misses.iter().any(|miss| miss.is_sure(&[])), "{sentence}: {misses:?}");
        }
    }

    #[test]
    fn a_term_is_corrected_only_if_a_word_of_it_is_none() {
        let sure = |terms: &[&str], text: &str, unknown: &[&str]| {
            let vocabulary = Vocabulary(terms.iter().map(|word| Entry { word: word.to_string(), ..Default::default() }).collect());
            let unknown: Vec<String> = unknown.iter().map(|word| word.to_string()).collect();
            let misses: Vec<Miss> = vocabulary.near_misses(text).into_iter().filter(|miss| miss.is_sure(&unknown)).collect();
            correct(text, &misses)
        };
        assert_eq!(sure(&["Claude Code"], "ask claude code", &["claude"]), "ask Claude Code");
        assert_eq!(sure(&["Deep Work"], "deep work helps", &[]), "deep work helps");
        // Another word must be no word in both forms: "Klaude" could be a name that begins with a capital
        assert_eq!(sure(&["Claude Code"], "ask klaude code", &["klaude"]), "ask klaude code");
        assert_eq!(sure(&["Claude Code"], "ask klaude code", &["klaude", "Klaude"]), "ask Claude Code");
        // With two other words both have to be none
        assert_eq!(sure(&["Marlen Kubernetes"], "marlan cubernetes", &["marlan", "Marlan"]), "marlan cubernetes");
        assert_eq!(sure(&["Airbnb"], "an air bnb", &["bnb", "Bnb"]), "an Airbnb");
        assert_eq!(sure(&["YouTube"], "you tube", &[]), "you tube");
        // A name that a dictionary knows is another person
        assert_eq!(sure(&["Jon"], "John is here", &[]), "John is here");
        // A letter is no sign of a mistake
        assert_eq!(sure(&["Email"], "an e mail", &["e", "E"]), "an e mail");
    }

    #[test]
    fn a_dictionary_is_asked_about_what_was_heard() {
        let entry = |word: &str, new: Option<&str>| Entry { word: word.into(), replacement: new.map(str::to_string), ..Default::default() };
        let vocabulary = Vocabulary(vec![entry("Meetily", None), entry("Slack", None), entry("budget", Some("BUDGET")), entry("Example", Some("Main Street"))]);
        // "Meatily" is a word, "slack" too
        let misses = vocabulary.near_misses("meatily, slack, budgat, and Exemple.");
        let forms: Vec<Vec<String>> = misses.iter().map(Miss::forms).collect();
        assert_eq!(forms, [vec!["meatily".to_string(), "Meatily".into()], vec!["slack".into()], vec!["budgat".into(), "Budgat".into()]]);
        assert_eq!(correct("budgat, meatily", &misses[2..]), "BUDGET, meatily");
        assert_eq!(correct("Nothing", &[]), "Nothing");
    }
}
