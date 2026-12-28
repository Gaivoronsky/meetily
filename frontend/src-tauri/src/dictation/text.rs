//! Fits dictated text to the place where it is inserted.

/// Changes only the start: a space after a finished sentence, a small letter in the middle of one.
/// `before` is the end of the text before the cursor, if the program tells it.
pub fn fit(text: &str, before: Option<&str>, fit_capital: bool) -> String {
    let text = text.trim();
    let Some(last) = before.and_then(|before| before.chars().last()) else { return text.to_string() };
    let sentence_goes_on = before
        .and_then(|before| before.trim_end_matches([' ', '\u{a0}']).chars().last())
        .is_some_and(|c| c.is_alphanumeric() || matches!(c, ',' | ';' | '-' | '–' | '—' | '('));
    let text = if fit_capital && sentence_goes_on { lower_first(text) } else { text.to_string() };
    let starts_word = text.chars().next().is_some_and(|c| c.is_alphanumeric() || matches!(c, '"' | '«' | '“' | '('));
    let needs_space = starts_word && !last.is_whitespace() && !matches!(last, '(' | '[' | '{' | '"' | '«' | '“' | '/' | '@' | '#' | '-');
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
    fn dashes_are_not_words() {
        assert_eq!(count_words("Раз — два, three."), 3);
    }
}
