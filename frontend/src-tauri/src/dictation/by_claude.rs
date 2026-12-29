//! Replacements that Claude makes over MCP, if the user has allowed it, see claude/server.rs.
//!
//! What a replacement writes goes into any program later. So Claude can only write a short line in which everything is
//! seen, and not for a word that comes up by itself. In the vocabulary it stays marked as text of a language model: after
//! it Return is not pressed in terminals and chats with an AI (process.rs), and an answer to a coding agent comes without
//! it. Every change is listed on the page Vocabulary until the user keeps or undoes it.

use super::cli::one_change;
use super::mode_file::visible;
use super::vocabulary::{Entry, Vocabulary};
use super::{store, text};
use crate::settings_files;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

const FILE: &str = "dictation-vocabulary-changes.json";
const LONGEST_WORD: usize = 60;
const LONGEST_TEXT: usize = 200;
/// Nobody reads more of them. None is left out, so Claude has to wait for the user.
const MOST_CHANGES: usize = 50;

/// All that Claude has done with a word since the user looked at it last
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// What the user had. `None`: there was no such word
    before: Option<Entry>,
    /// `None`: Claude has removed it
    after: Option<Entry>,
    /// The last time, in UTC and always with the same length
    at: String,
}

impl Change {
    fn is_about(&self, word: &str) -> bool {
        self.after.iter().chain(&self.before).any(|entry| is_same(&entry.word, word))
    }
}

fn is_same(word: &str, other: &str) -> bool {
    word.to_lowercase() == other.to_lowercase()
}

/// Returns whether the word was there before.
pub fn set(data_dir: &Path, word: &str, text: &str) -> Result<bool> {
    let (word, text) = (word.trim(), text.trim());
    check(word, text)?;
    change(data_dir, word, Some(Entry { word: word.into(), replacement: Some(text.into()), by_claude: true }))
}

pub fn remove(data_dir: &Path, word: &str) -> Result<()> {
    change(data_dir, word.trim(), None).map(|_| ())
}

fn check(word: &str, text: &str) -> Result<()> {
    if word.is_empty() || text.is_empty() {
        bail!("A replacement needs a word and a text.");
    }
    let is_plain = |text: &str, longest: usize| text.chars().count() <= longest && !text.contains(['\n', '\t']) && visible(text) == text;
    if !is_plain(word, LONGEST_WORD) || !is_plain(text, LONGEST_TEXT) {
        bail!("The word may have at most {LONGEST_WORD} characters and the text at most {LONGEST_TEXT}, each in one line and without hidden characters. The user can make other replacements in Meetily.");
    }
    if is_common(word) {
        bail!("This word is too short or too common: it would be replaced in many dictations where nobody means it. Take a longer phrase.");
    }
    Ok(())
}

/// Whether somebody says it without thinking of a replacement. Three common words, such as "by the way", can be a phrase.
fn is_common(word: &str) -> bool {
    /// A language on each line, with "е" for "ё"
    static COMMON: LazyLock<HashSet<&str>> = LazyLock::new(|| include_str!("common_words.txt").split_whitespace().collect());
    let word = word.to_lowercase().replace('ё', "е").replace('’', "'");
    let words: Vec<&str> = word.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|word| !word.is_empty()).collect();
    let fewest = if word.contains(text::is_cjk) { 2 } else { 3 };
    word.chars().filter(|c| c.is_alphabetic()).count() < fewest || words.len() <= 2 && words.iter().all(|word| COMMON.contains(word))
}

fn change(data_dir: &Path, word: &str, after: Option<Entry>) -> Result<bool> {
    let _one = one_change(data_dir);
    let mut vocabulary = Vocabulary::load(data_dir)?;
    let now = find(&vocabulary, word);
    if after.is_none() && now.as_ref().is_none_or(|entry| entry.replacement.is_none()) {
        bail!("There is no replacement for this word.");
    }
    let known = known(data_dir)?;
    let (earlier, mut changes): (Vec<Change>, Vec<Change>) = known.iter().cloned().partition(|change| change.is_about(word));
    // Several changes are one, as long as the user has not changed the word in between
    let before = earlier.into_iter().find(|change| change.after == now).map_or(now.clone(), |change| change.before);
    // What the user had is his own text
    let is_back = before.as_ref().map(|entry| &entry.replacement) == after.as_ref().map(|entry| &entry.replacement);
    let after = if is_back { before.clone() } else { after };
    if before != after {
        if changes.len() >= MOST_CHANGES {
            bail!("The user has not looked at the last {MOST_CHANGES} changes yet. They are on the page Vocabulary in Meetily.");
        }
        let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
        changes.insert(0, Change { before, after: after.clone(), at });
    }
    // The list first: nothing changes that the user is not told
    store::save(&data_dir.join(FILE), &changes)?;
    put(&mut vocabulary, word, after);
    if let Err(e) = vocabulary.save(data_dir) {
        store::save(&data_dir.join(FILE), &known)?;
        return Err(e);
    }
    Ok(now.is_some())
}

/// For Claude, which leaves a damaged list to the app
fn known(data_dir: &Path) -> Result<Vec<Change>> {
    let known = store::load(&data_dir.join(FILE)).context("The changes that the user has not seen yet cannot be read. The user has to open the page Vocabulary in Meetily first")?;
    Ok(known.unwrap_or_default())
}

/// Claude can remove a replacement and then add its word without one, which needs no place in the list. But the replacement
/// must still come back with an undo.
pub(super) fn follow(data_dir: &Path, word: &str, now: Option<&Entry>, after: Option<&Entry>) -> Result<()> {
    let mut changes = known(data_dir)?;
    let Some(place) = changes.iter().position(|change| change.is_about(word) && change.after.as_ref() == now) else { return Ok(()) };
    changes[place].after = after.cloned();
    changes.retain(|change| change.before != change.after);
    store::save(&data_dir.join(FILE), &changes)
}

fn find(vocabulary: &Vocabulary, word: &str) -> Option<Entry> {
    vocabulary.0.iter().find(|entry| is_same(&entry.word, word)).cloned()
}

/// In the place of the old one, or at the start
fn put(vocabulary: &mut Vocabulary, word: &str, entry: Option<Entry>) {
    let place = vocabulary.0.iter().position(|entry| is_same(&entry.word, word)).unwrap_or(0);
    vocabulary.0.retain(|entry| !is_same(&entry.word, word));
    if let Some(entry) = entry {
        vocabulary.0.insert(place, entry);
    }
}

/// The vocabulary as the user has saved it. What he has changed himself is no news any more.
pub fn save_by_user(data_dir: &Path, vocabulary: &Vocabulary) -> Result<()> {
    let _one = one_change(data_dir);
    vocabulary.save(data_dir)?;
    let listed = changes(data_dir)?;
    let mut changes = listed.clone();
    changes.retain_mut(|change| {
        let now = change.after.iter().chain(&change.before).next().and_then(|entry| find(vocabulary, &entry.word));
        // The page can still have an earlier text of Claude. The user has not changed that, so it can still be undone.
        if now.as_ref().is_some_and(Entry::is_replacement_by_claude) {
            change.after = now.clone();
        }
        change.after == now && change.before != now
    });
    if changes != listed { store::save(&data_dir.join(FILE), &changes) } else { Ok(()) }
}

/// What the user has not looked at yet, the newest first
pub fn changes(data_dir: &Path) -> Result<Vec<Change>> {
    settings_files::load(&data_dir.join(FILE))
}

/// The word is again as the user had it.
pub fn undo(data_dir: &Path, word: &str) -> Result<()> {
    let _one = one_change(data_dir);
    let (found, others): (Vec<Change>, Vec<Change>) = changes(data_dir)?.into_iter().partition(|change| change.is_about(word));
    let change = found.into_iter().next().context("This change is not in the list any more.")?;
    let mut vocabulary = Vocabulary::load(data_dir)?;
    let is_untouched = find(&vocabulary, word) == change.after;
    if is_untouched {
        put(&mut vocabulary, word, change.before);
        vocabulary.save(data_dir)?;
    }
    store::save(&data_dir.join(FILE), &others)?;
    if !is_untouched {
        bail!("The word was changed after that, so it stays as it is now.");
    }
    Ok(())
}

/// The user has seen those until this time. Claude can have changed something else since.
pub fn keep(data_dir: &Path, until: &str) -> Result<()> {
    let _one = one_change(data_dir);
    let mut changes = changes(data_dir)?;
    changes.retain(|change| change.at.as_str() > until);
    store::save(&data_dir.join(FILE), &changes)
}

#[cfg(test)]
mod tests {
    use super::super::cli;
    use super::*;

    fn words(data_dir: &Path) -> Vec<String> {
        cli::words(data_dir).unwrap()
    }

    fn own(data_dir: &Path, word: &str, text: Option<&str>) {
        cli::add_word(data_dir, word, text.map(str::to_string)).unwrap();
    }

    #[test]
    fn only_a_short_line_for_a_rare_word_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let is_taken = |word: &str, text: &str| set(dir.path(), word, text).is_ok();
        for (word, text) in [
            ("", "text"), (" ", "text"), ("my address", ""), ("my address", " \n"),
            // Everything has to be seen, and nothing can run a line
            ("my address", "a\nb"), ("my address", "a\rb"), ("my address", "a\u{2028}b"), ("my address", "a\tb"), ("my address", "a\u{1b}[31mb"), ("my address", "a\u{202e}b"),
            ("my address", "a\u{200b}b"), ("my\naddress", "a"), ("my\u{ad}address", "a"),
            ("my address", &"x".repeat(LONGEST_TEXT + 1)), (&"x".repeat(LONGEST_WORD + 1), "a"),
            // Said all the time
            ("the", "a"), ("Yes", "a"), ("Thank you", "a"), ("of the", "a"), ("нет", "a"), ("Ещё", "a"), ("Не надо", "a"), ("nicht", "a"), ("don’t", "a"), ("the!", "a"), ("no", "yes"),
            ("ab", "a"), ("...", "a"), ("я", "a"), ("我", "a"), ("2026", "a"),
        ] {
            assert!(!is_taken(word, text), "{word:?} {text:?}");
        }
        assert!(words(dir.path()).is_empty() && changes(dir.path()).unwrap().is_empty());
        for word in ["my address", "by the way", "Nordwind", "мой адрес", "地址", "team-sync", &"x".repeat(LONGEST_WORD)] {
            assert!(is_taken(word, &"y".repeat(LONGEST_TEXT)), "{word}");
        }
    }

    #[test]
    fn every_change_can_be_undone() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        for (word, text) in [("Priya", None), ("my address", Some("Main Street 1\nBerlin")), ("sign", Some("Best, Anna"))] {
            own(dir, word, text);
        }
        let before = Vocabulary::load(dir).unwrap();
        assert!(!set(dir, "nordwind", "Nordwind GmbH").unwrap());
        assert!(set(dir, "My Address", "Side Street 2").unwrap() && set(dir, "my address", "Side Street 3").unwrap() && set(dir, "priya", "Priya K.").unwrap());
        remove(dir, "SIGN").unwrap();
        assert!(remove(dir, "sign").is_err() && remove(dir, "nobody").is_err());
        // Twice the same word is one change, back to what the user had
        assert_eq!(words(dir), ["nordwind -> Nordwind GmbH", "my address -> Side Street 3", "priya -> Priya K."]);
        let listed = changes(dir).unwrap();
        assert_eq!(listed.len(), 4);
        assert!(listed[0].after.is_none() && listed.windows(2).all(|pair| pair[0].at > pair[1].at));
        for word in ["nordwind", "MY ADDRESS", "priya", "sign"] {
            undo(dir, word).unwrap();
        }
        let sorted = |vocabulary: Vocabulary| { let mut all = vocabulary.0; all.sort_by(|a, b| a.word.cmp(&b.word)); all };
        assert_eq!(sorted(Vocabulary::load(dir).unwrap()), sorted(before));
        assert!(changes(dir).unwrap().is_empty() && undo(dir, "sign").is_err());
    }

    #[test]
    fn a_word_that_is_added_again_does_not_hide_its_old_text() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        own(dir, "sign", Some("Best, Anna"));
        for removes_again in [false, true] {
            remove(dir, "sign").unwrap();
            cli::add_spelling(dir, "Sign").unwrap();
            if removes_again {
                cli::remove_spelling(dir, "sign").unwrap();
            }
            assert_eq!(changes(dir).unwrap().len(), 1);
            undo(dir, "sign").unwrap();
            assert_eq!(words(dir), ["sign -> Best, Anna"]);
        }
        // Back to what the user had
        own(dir, "Priya", None);
        set(dir, "Priya", "Priya K.").unwrap();
        remove(dir, "Priya").unwrap();
        cli::add_spelling(dir, "Priya").unwrap();
        assert!(changes(dir).unwrap().is_empty());
        // Nothing else that Claude does with a word without a replacement is in the list
        cli::add_spelling(dir, "Meetily").unwrap();
        cli::remove_spelling(dir, "Priya").unwrap();
        assert!(changes(dir).unwrap().is_empty());
    }

    #[test]
    fn what_the_user_has_changed_since_stays() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        set(dir, "my address", "Side Street 2").unwrap();
        own(dir, "my address", Some("Main Street 1"));
        assert!(undo(dir, "my address").unwrap_err().to_string().contains("changed after that"));
        assert_eq!((words(dir), changes(dir).unwrap().len()), (vec!["my address -> Main Street 1".to_string()], 0));
        // And it is what the next change goes back to
        set(dir, "my address", "Side Street 2").unwrap();
        own(dir, "my address", Some("Main Street 5"));
        set(dir, "my address", "Side Street 3").unwrap();
        undo(dir, "my address").unwrap();
        assert_eq!(words(dir), ["my address -> Main Street 5"]);
        // The text of the user is his own, whoever writes it again
        set(dir, "my address", "Main Street 5").unwrap();
        assert!(changes(dir).unwrap().is_empty() && !Vocabulary::load(dir).unwrap().0[0].by_claude);
        set(dir, "my address", "Side Street 3").unwrap();
        set(dir, "my address", "Main Street 5").unwrap();
        assert!(changes(dir).unwrap().is_empty() && !Vocabulary::load(dir).unwrap().0[0].by_claude);
    }

    #[test]
    fn what_the_user_saves_himself_is_no_news() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        own(dir, "sign", Some("Best, Anna"));
        for word in ["my address", "nordwind", "team-sync"] {
            set(dir, word, "Side Street 2").unwrap();
        }
        remove(dir, "sign").unwrap();
        let mut vocabulary = Vocabulary::load(dir).unwrap();
        // The page sends all entries, with the marks of those that it did not touch
        let entry = |word: &str, text: &str| Entry { word: word.into(), replacement: Some(text.into()), by_claude: false };
        vocabulary.0.retain(|entry| entry.word != "nordwind");
        put(&mut vocabulary, "my address", Some(entry("my address", "Side Street 2")));
        save_by_user(dir, &vocabulary).unwrap();
        let left: Vec<String> = changes(dir).unwrap().into_iter().map(|change| change.after.or(change.before).unwrap().word).collect();
        assert_eq!(left, ["sign", "team-sync"]);
        vocabulary.0.push(entry("sign", "Bye"));
        save_by_user(dir, &vocabulary).unwrap();
        assert_eq!(changes(dir).unwrap().len(), 1);
    }

    #[test]
    fn an_older_text_on_the_page_does_not_hide_what_the_user_had() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        own(dir, "my address", Some("Main Street 1"));
        set(dir, "my address", "Side Street 2").unwrap();
        let mut on_page = Vocabulary::load(dir).unwrap();
        // While the page is open, and nobody tells it
        set(dir, "my address", "Side Street 3").unwrap();
        on_page.0.push(Entry { word: "Priya".into(), ..Default::default() });
        save_by_user(dir, &on_page).unwrap();
        assert_eq!((words(dir)[0].as_str(), changes(dir).unwrap().len()), ("my address -> Side Street 2", 1));
        undo(dir, "my address").unwrap();
        assert_eq!(words(dir), ["my address -> Main Street 1", "Priya"]);
        // Back to one that the user has kept is no change
        set(dir, "team-sync", "Monday").unwrap();
        keep(dir, &changes(dir).unwrap()[0].at).unwrap();
        let on_page = Vocabulary::load(dir).unwrap();
        set(dir, "team-sync", "Tuesday").unwrap();
        save_by_user(dir, &on_page).unwrap();
        assert!(changes(dir).unwrap().is_empty() && Vocabulary::load(dir).unwrap() == on_page);
    }

    #[test]
    fn nothing_changes_that_the_user_is_not_told() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        (0..MOST_CHANGES).for_each(|number| { set(dir, &format!("word {number}"), "text").unwrap(); });
        assert!(set(dir, "another word", "text").is_err() && set(dir, "word 3", "other").is_ok());
        assert_eq!((words(dir).len(), changes(dir).unwrap().len()), (MOST_CHANGES, MOST_CHANGES));
        // Only what was on the page is seen
        let seen = changes(dir).unwrap()[1].at.clone();
        keep(dir, &seen).unwrap();
        assert_eq!(changes(dir).unwrap().len(), 1);
        // A damaged list is told by the app, and Claude waits until then
        std::fs::write(dir.join(FILE), "[{").unwrap();
        assert!(set(dir, "another word", "text").is_err() && words(dir).len() == MOST_CHANGES);
        assert!(changes(dir).unwrap().is_empty() && set(dir, "another word", "text").is_ok());
    }

    #[test]
    fn a_replacement_stays_marked() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        own(dir, "my mail", Some("me@example.com"));
        set(dir, "clean up", "rm -r build").unwrap();
        let vocabulary = Vocabulary::load(dir).unwrap();
        assert!(vocabulary.has_replacement_by_claude(&vocabulary.replace("Please clean up.")) && !vocabulary.has_replacement_by_claude(&vocabulary.replace("Ask my mail.")));
        let without = vocabulary.clone().without_replacements_by_claude();
        assert_eq!(without.replace("Clean up my mail"), "Clean up me@example.com");
        // Also after the user has looked at the list, until he writes it himself
        keep(dir, &changes(dir).unwrap()[0].at).unwrap();
        assert!(Vocabulary::load(dir).unwrap().has_replacement_by_claude("rm -r build"));
        own(dir, "clean up", Some("rm -r build"));
        assert!(!Vocabulary::load(dir).unwrap().has_replacement_by_claude("rm -r build"));
        // A vocabulary of an older version has no such mark
        let old: Vocabulary = serde_json::from_str(r#"[{"word":"a","replacement":"b"},{"word":"c"}]"#).unwrap();
        assert!(old.0.iter().all(|entry| !entry.by_claude) && !serde_json::to_string(&old).unwrap().contains("by_claude"));
    }
}
