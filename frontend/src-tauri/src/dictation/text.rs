//! Fits dictated text to the place where it is inserted.

use regex::Regex;
use std::sync::LazyLock;

/// Chinese and Japanese have no spaces
fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}')
}

/// Whether the text goes on right after the end of `line`, without a space
fn is_open(line: &str) -> bool {
    let mut signs = line.chars().rev();
    let (Some(last), before) = (signs.next(), signs.next()) else { return true };
    let is_start = before.is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '[' | '{' | '«' | '„' | '“' | '"' | '—' | '–'));
    match last {
        '(' | '[' | '{' | '‘' | '„' | '@' | '-' | '¿' | '¡' => true,
        // The same sign begins and ends, or it ends in another language
        '"' | '“' | '«' => is_start,
        // As in "C#"
        '#' => !before.is_some_and(char::is_alphanumeric),
        // Not after an address of the web
        '/' => !line.split_whitespace().next_back().is_some_and(|word| word.contains("://")),
        _ => false,
    }
}

/// Changes only the start: a space after a finished sentence, a small letter in the middle of one.
/// `before` is the end of the text before the cursor, if the program tells it.
pub fn fit(text: &str, before: Option<&str>, fit_capital: bool) -> String {
    let text = text.trim();
    // Editors keep signs without a width in empty lines
    let before = before.unwrap_or_default().trim_end_matches(['\u{feff}', '\u{200b}', '\u{2060}']);
    let line = before.rsplit(['\n', '\r', '\u{2028}', '\u{2029}']).next().unwrap_or_default();
    let written = line.trim();
    let (Some(last), Some(end), Some(first)) = (line.chars().last(), written.chars().last(), text.chars().next()) else { return text.to_string() };
    // A dash at the start of a line begins an item of a list, or what somebody says. So does one after a sentence.
    let is_dash = |c: char| matches!(c, '-' | '–' | '—');
    let before_dash = written.trim_end_matches(|c: char| is_dash(c) || c.is_whitespace()).chars().last();
    let is_after_dash = is_dash(end) && before_dash.is_some_and(|c| !matches!(c, '.' | '!' | '?' | '…'));
    let sentence_goes_on = end.is_alphanumeric() || matches!(end, ',' | ';' | '(') || is_after_dash;
    let text = if fit_capital && sentence_goes_on { lower_first(text) } else { text.to_string() };
    let is_closing = matches!(first, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '»' | '”' | '…' | '%');
    let needs_space = !is_closing && !last.is_whitespace() && !is_open(line) && !is_cjk(last) && !is_cjk(first);
    if needs_space { format!(" {text}") } else { text }
}

/// Not "I", and nothing with more capital letters, such as "NASA" or "McDonald"
fn lower_first(text: &str) -> String {
    let first_word: String = text.chars().take_while(|c| c.is_alphanumeric() || *c == '\'' || *c == '’').collect();
    let is_plain = first_word.chars().skip(1).all(|c| !c.is_uppercase());
    let is_i = matches!(first_word.split(['\'', '’']).next(), Some("I"));
    let mut letters = text.chars();
    match letters.next() {
        Some(first) if is_plain && !is_i => first.to_lowercase().chain(letters).collect(),
        _ => text.to_string(),
    }
}

/// Sounds that are no words. "Um" is one in German and Portuguese.
static FILLER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:u+h+m*|um|umm+|e+rm+|э{2,}м*|э+м+)\b").expect("a valid pattern"));

/// Whether words of English stand there, and none of the languages in which "um" is a word
fn is_english(text: &str) -> bool {
    const ENGLISH: [&str; 24] = [
        "the", "and", "is", "are", "of", "that", "it", "we", "you", "this", "have", "with", "for", "but", "not", "what", "my", "your", "they",
        "there", "be", "to", "i", "i'm",
    ];
    const OTHERS: [&str; 26] = [
        "und", "ich", "nicht", "der", "das", "ist", "zu", "wir", "es", "sie", "mit", "den", "auf", "dich", "dann", "ein", "que", "não", "uma",
        "dois", "por", "para", "com", "os", "é", "eu",
    ];
    let text = text.to_lowercase();
    let mut words = text.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|word| !word.is_empty());
    let has = |list: &[&str]| words.clone().any(|word| list.contains(&word));
    let is_english = has(&ENGLISH) && !has(&OTHERS);
    words.next().is_some() && is_english
}

/// Without "uh", "эээ" and the like
pub fn without_fillers(text: &str) -> String {
    let has_um = is_english(text);
    let mut kept = String::with_capacity(text.len());
    let mut from = 0;
    let mut starts_sentence = false;
    let keep = |kept: &mut String, part: &str, starts_sentence: bool| {
        let part = if starts_sentence { upper_first(part) } else { part.to_string() };
        // The comma before the sound has nothing to divide any more
        if part.starts_with(['.', '!', '?', '…']) {
            kept.truncate(kept.trim_end_matches([',', ' ']).len());
        }
        kept.push_str(&part);
    };
    for found in FILLER.find_iter(text) {
        let (before, after) = (&text[..found.start()], &text[found.end()..]);
        let is_part = before.ends_with(['-', '\'', '’', '.']) || after.starts_with(['-', '\'', '’']);
        let is_name = found.as_str().chars().all(char::is_uppercase);
        // In English a comma follows it
        let is_word = found.as_str().eq_ignore_ascii_case("um") && !(has_um && (after.starts_with([',', '…']) || after.starts_with("...")));
        if is_part || is_name || is_word {
            continue;
        }
        keep(&mut kept, &text[from..found.start()], starts_sentence);
        let written = kept.trim_end();
        starts_sentence = written.is_empty() || written.ends_with(['.', '!', '?', '…', '\n']);
        let marks: &[char] = if starts_sentence { &[',', '.', '…', ' '] } else { &[',', '…', ' '] };
        let rest = after.strip_prefix("...").unwrap_or(after).trim_start_matches(marks);
        from = text.len() - rest.len();
        if rest.starts_with(['.', '!', '?', '\n']) {
            kept.truncate(kept.trim_end_matches(' ').len());
        }
    }
    keep(&mut kept, &text[from..], starts_sentence);
    kept.trim().to_string()
}

fn upper_first(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// Whisper has learned from subtitles, and writes their credits when it hears nothing.
pub fn without_inventions(text: &str) -> String {
    const WHOLE: [&str; 9] = [
        "thank you for watching", "thanks for watching", "thank you for watching and see you next time", "please subscribe to my channel",
        "продолжение следует", "спасибо за просмотр", "подписывайтесь на канал", "ставьте лайки и подписывайтесь на канал", "you",
    ];
    const CREDITS: [&str; 6] = ["dimatorzok", "amara.org", "субтитры создавал", "субтитры сделал", "субтитры делал", "редактор субтитров"];
    let plain = text.trim().trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    if WHOLE.contains(&plain.as_str()) {
        return String::new();
    }
    // Usually the last sentence, in the silence after the words
    let sentences = super::segments::sentences(text).into_iter();
    let real = sentences.filter(|sentence| {
        let sentence = sentence.to_lowercase();
        !CREDITS.iter().any(|credit| sentence.contains(credit))
    });
    real.collect::<Vec<_>>().join(" ")
}

/// Without control characters, which a terminal would obey
pub fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// For a terminal, where a line break runs the line and a tab completes a word
pub fn one_line(text: &str) -> String {
    text.split(['\n', '\t']).map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ")
}

pub fn count_words(text: &str) -> i64 {
    text.split_whitespace().filter(|word| word.chars().any(char::is_alphanumeric)).count() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_continues_what_is_there() {
        assert_eq!(fit(" Hello there. ", None, true), "Hello there.");
        assert_eq!(fit("Hello.", Some(""), true), "Hello.");
        assert_eq!(fit("Next one.", Some("First one."), true), " Next one.");
        assert_eq!(fit("Next one.", Some("First one. "), true), "Next one.");
        assert_eq!(fit("И потом домой.", Some("Мы пошли"), true), " и потом домой.");
        assert_eq!(fit("And home.", Some("We went, "), true), "and home.");
        assert_eq!(fit("And home.", Some("We went, "), false), "And home.");
        assert_eq!(fit("New line", Some("one\n"), true), "New line");
        assert_eq!(fit("Word", Some("("), true), "word");
        assert_eq!(fit(", he said", Some("word"), true), ", he said");
        for (before, text, expected) in [
            // The start of an item, and a dash in the middle
            ("List:\n- ", "Buy milk.", "Buy milk."), ("Он вошёл.\n— ", "Привет!", "Привет!"), ("It was — ", "Well, late.", "well, late."),
            ("The price is", "$50 is enough.", " $50 is enough."), ("Hola.", "¿Qué tal?", " ¿Qué tal?"), ("look at", "/Users/me/1.png", " /Users/me/1.png"),
            ("Она сказала \"да\"", "Потом ушла.", " Потом ушла."), ("She said \"", "Hello.", "Hello."), ("„Ja“", "Dann ging er.", " Dann ging er."),
            ("«Да»", "Потом ушла.", " Потом ушла."), ("»Ja«", "Dann ging er.", " Dann ging er."), ("(\"", "Yes", "Yes"),
            ("day after this morning\"", "Then she left.", " Then she left."), ("monday\" she said, and then \"", "Hello.", "Hello."),
            ("Look at https://example.com/", "Then tell me.", " Then tell me."), ("src/", "main", "main"), ("I like C#", "Then", " Then"), ("see #", "Four", "Four"),
            ("— Привет, — сказал он. — ", "Как дела?", "Как дела?"), ("— Привет, — ", "Сказал он.", "сказал он."), ("\u{feff}", "Hello.", "Hello."), ("one\n\u{200b}", "Two", "Two"),
            ("你好。", "再见。", "再见。"), ("你好", "再见。", "再见。"), ("Done", ":)", ":)"), ("one\n  ", "Two", "Two"),
        ] {
            assert_eq!(fit(text, Some(before), true), expected, "{before:?}");
        }
    }

    #[test]
    fn names_with_capitals_stay() {
        assert_eq!(fit("NASA said", Some("then "), true), "NASA said");
        assert_eq!(fit("I'm here", Some("then "), true), "I'm here");
        assert_eq!(fit("In time", Some("then "), true), "in time");
    }

    #[test]
    fn a_terminal_gets_no_commands() {
        assert_eq!(printable("a\u{1b}[31mb\r\n\tc\u{7}"), "a[31mb\n\tc");
        assert_eq!(one_line("ls -la\n\n\trm x \n"), "ls -la rm x");
    }

    #[test]
    fn sounds_are_no_words() {
        for (said, written) in [
            ("Um, so we start.", "So we start."),
            ("I think, uh, we should go.", "I think, we should go."),
            ("I uh think so.", "I think so."),
            ("Yes, uh. And no.", "Yes. And no."),
            ("Uh... what now?", "What now?"),
            ("Эээ, давайте начнём, эм, завтра.", "Давайте начнём, завтра."),
            ("Done. Uhm, next one.", "Done. Next one."),
            ("Uh-huh, that's right.", "Uh-huh, that's right."),
            ("Er kam, um zu helfen.", "Er kam, um zu helfen."),
            ("Um homem e uma mulher.", "Um homem e uma mulher."),
            ("Um, dois, três.", "Um, dois, três."),
            ("Só um, por favor.", "Só um, por favor."),
            ("Vendemos um, o azul.", "Vendemos um, o azul."),
            ("Ich ziehe um, sobald es geht.", "Ich ziehe um, sobald es geht."),
            ("Schau dich um, dann komm.", "Schau dich um, dann komm."),
            ("The UM, in Michigan.", "The UM, in Michigan."),
            ("Uh.", ""),
            ("Nothing here.", "Nothing here."),
        ] {
            assert_eq!(without_fillers(said), written, "{said}");
        }
    }

    #[test]
    fn credits_of_subtitles_were_not_said() {
        assert_eq!(without_inventions(" Thanks for watching! "), "");
        assert_eq!(without_inventions("Субтитры сделал DimaTorzok"), "");
        assert_eq!(without_inventions("Привет, давай созвонимся завтра в три часа. Субтитры создавал DimaTorzok"), "Привет, давай созвонимся завтра в три часа.");
        assert_eq!(without_inventions("Tell them thanks for watching the kids."), "Tell them thanks for watching the kids.");
    }

    #[test]
    fn dashes_are_not_words() {
        assert_eq!(count_words("Раз — два, three."), 3);
    }
}
