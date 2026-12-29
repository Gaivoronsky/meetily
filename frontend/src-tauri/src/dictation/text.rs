//! Fits dictated text to the place where it is inserted.

use regex::Regex;
use std::sync::LazyLock;

/// Chinese and Japanese have no spaces
pub fn is_cjk(c: char) -> bool {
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

/// Sounds that are no words. "Um" is one in German and Portuguese, and "mm" is also a measure.
static FILLER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:u+h+m*|um|umm+|e+rm+|h+m{2,}|m{2,}|э+(?:-э+)+м*|м+(?:-м+)+|э{2,}м*|э+м+|х+м{2,}|м{2,})\b").expect("a valid pattern")
});

/// How many different words of English stand there, or none if one is of a language in which "um" is a word
fn english_words(text: &str) -> Option<usize> {
    const ENGLISH: [&str; 27] = [
        "the", "and", "is", "are", "of", "that", "it", "we", "you", "this", "have", "with", "for", "but", "not", "what", "my", "your", "they",
        "there", "be", "to", "i", "i'm", "yes", "think", "can",
    ];
    const OTHERS: [&str; 47] = [
        "und", "ich", "nicht", "der", "das", "ist", "zu", "wir", "es", "sie", "mit", "den", "auf", "dich", "dann", "ein", "von", "für", "bei",
        "auch", "noch", "uhr", "geht", "dem", "sich", "sind", "aber", "wie", "mich", "kann", "bitte", "que", "não", "uma", "dois", "por", "para",
        "com", "os", "é", "eu", "se", "em", "foi", "tem", "mais", "ser",
    ];
    let text = text.to_lowercase();
    let words: std::collections::HashSet<&str> = text.split(|c: char| !c.is_alphanumeric() && c != '\'').collect();
    let count = |list: &[&str]| list.iter().filter(|word| words.contains(*word)).count();
    (count(&OTHERS) == 0).then(|| count(&ENGLISH))
}

/// Without "uh", "эээ" and the like. `language` is what the voice model was told, if it was.
pub fn without_fillers(text: &str, language: Option<&str>) -> String {
    let is_told = language == Some("en");
    // There "um" is a word, also next to names and terms in English
    let english = if matches!(language, Some("de" | "pt")) { None } else { english_words(text) };
    // One word can be there by chance
    let (may_be_english, is_english) = (english.is_some_and(|count| count > 0 || is_told), english.is_some_and(|count| count > 1 || is_told));
    let mut kept = String::with_capacity(text.len());
    let mut from = 0;
    let mut starts_sentence = false;
    let is_start = |written: &str| written.is_empty() || written.ends_with(['.', '!', '?', '…', '\n']);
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
        let has_pause = after.starts_with([',', '…']) || after.starts_with("...");
        let begins = is_start(before.trim_end_matches([' ', '\t']));
        // "Meeting um 5"
        let is_time = after.trim_start().starts_with(|c: char| c.is_ascii_digit());
        let is_word = match found.as_str().to_lowercase().as_str() {
            // With a capital in the middle it is a name, unless a comma follows it
            "um" => !(may_be_english && has_pause || is_english && !is_time && (begins || found.as_str().starts_with('u'))),
            "mm" | "мм" => !(begins && (has_pause || after.starts_with('.'))),
            _ => false,
        };
        if is_part || is_name || is_word {
            continue;
        }
        keep(&mut kept, &text[from..found.start()], starts_sentence);
        starts_sentence = is_start(kept.trim_end());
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

pub fn upper_first(text: &str) -> String {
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

/// Without a `word` that a language model has put between two words which were said one after the other. If something was
/// misheard there, the two would not be neighbours.
pub fn without_added(answer: &str, said: &str, word: &str) -> String {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]+").expect("a valid pattern"));
    let neighbours = |text: &str, pair: (&str, &str)| {
        let words: Vec<String> = WORDS.find_iter(text).map(|word| word.as_str().to_lowercase()).collect();
        words.windows(2).filter(|two| (two[0].as_str(), two[1].as_str()) == pair).count()
    };
    let mut kept = answer.to_string();
    let mut from = 0;
    while let Some(start) = kept[from..].find(word).map(|at| from + at).filter(|_| !word.is_empty()) {
        let end = start + word.len();
        from = end;
        let (before, after) = (&kept[..start], &kept[end..]);
        if !before.ends_with(' ') || !after.starts_with(' ') {
            continue;
        }
        let last = before.trim_end().rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_lowercase();
        let next = after.trim_start().split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_lowercase();
        let pair = (last.as_str(), next.as_str());
        if !last.is_empty() && !next.is_empty() && neighbours(said, pair) > neighbours(&kept, pair) {
            kept.replace_range(start..end + 1, "");
            from = start;
        }
    }
    kept
}

/// The text of a language model without what small ones write around it: a first line such as "Here is the text:",
/// marks of the request, and quotation marks around the whole. What was already `given`, or what own `instructions` ask
/// for, belongs to the text.
pub fn without_wrapping(answer: &str, given: &str, instructions: &str) -> String {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"</?(?:dictation|selected_text)(?: [0-9a-f]+)?>").expect("a valid pattern"));
    /// It tells that a text follows
    static ANNOUNCEMENT: LazyLock<String> = LazyLock::new(|| {
        const HERE: &str = r"(?:here is|here['’]s|вот|ось|hier ist|voici|aquí está|aquí tienes|aqui está|ecco)";
        const DONE: &str = r"(?:the |your )?(?:corrected|cleaned|cleaned[- ]up|finished|final|polished|revised|edited|rewritten)|исправленный|исправленное|готовый|готовое";
        const TEXT: &str = r"(text|version|message|e-?mail|note|dictation|transcript|transcription|текст|вариант|версия|сообщение|письмо|заметка|nachricht|fassung|texte|texto|versión|versão|mensaje|mensagem|testo|messaggio)";
        format!(r"(?:{HERE}\b[^\n:]{{0,60}}?|{DONE}) {TEXT}\b")
    });
    /// Such a line, which ends with a colon
    static INTRODUCTION: LazyLock<Regex> = LazyLock::new(|| {
        const START: &str = r"(?:(?:sure|certainly|of course|okay|конечно|хорошо|gerne|natürlich|bien sûr|claro)[,.!]?\s+)?";
        Regex::new(&format!(r"(?i)^{START}{}[^\n:]{{0,40}}:[ \t]*\n+", *ANNOUNCEMENT)).expect("a valid pattern")
    });
    /// Said in any language, because own instructions can translate it
    static SAID: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"\b{}", *ANNOUNCEMENT)).expect("a valid pattern"));
    /// "Quote" in the languages that are dictated most: then the marks were asked for
    const QUOTE: [&str; 10] = ["quot", "кавыч", "лапк", "zitat", "anführ", "guillemet", "comilla", "aspas", "virgolett", "cudzys"];
    const PAIRS: [(char, char); 5] = [('"', '"'), ('“', '”'), ('«', '»'), ('„', '“'), ('„', '”')];

    let (given, instructions) = (given.to_lowercase(), instructions.to_lowercase());
    let mut text = if MARKS.is_match(&given) || MARKS.is_match(&instructions) { answer.trim().to_string() } else { MARKS.replace_all(answer, "").trim().to_string() };
    // Instructions often speak of "the text" without wanting this line
    let is_wanted = |line: &str, noun: &str| {
        given.contains(&noun.to_lowercase()) || SAID.is_match(&given) || instructions.contains(line.trim().trim_end_matches(':').to_lowercase().as_str())
    };
    if let Some(found) = INTRODUCTION.captures(&text).filter(|found| !is_wanted(&found[0], &found[1])) {
        text = text[found[0].len()..].trim_start().to_string();
    }
    let has_quotes = |text: &str| QUOTE.iter().any(|word| text.contains(word)) || text.contains(|c| PAIRS.iter().any(|(start, end)| c == *start || c == *end));
    let inside = PAIRS.iter().find_map(|(start, end)| {
        let inside = text.strip_prefix(*start)?.strip_suffix(*end)?;
        (!inside.contains([*start, *end])).then(|| inside.trim().to_string())
    });
    inside.filter(|_| !has_quotes(&given) && !has_quotes(&instructions)).unwrap_or(text)
}

/// Without control characters, which a terminal would obey
pub fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// For a terminal, where a line break runs the line and a tab completes a word
pub fn one_line(text: &str) -> String {
    text.split(['\n', '\t']).map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Up to here a text that grows has only whole words. It never goes back: "iPhone" can also stand between two characters.
pub fn end_of_words(text: &str) -> usize {
    let ends = |(at, c): (usize, char)| if is_cjk(c) { Some(at + c.len_utf8()) } else { c.is_whitespace().then_some(at) };
    text.char_indices().rev().find_map(ends).unwrap_or(0)
}

pub fn count_words(text: &str) -> i64 {
    text.split_whitespace().filter(|word| word.chars().any(char::is_alphanumeric)).count() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_word_between_neighbours_is_added() {
        let without = |answer: &str, said: &str| without_added(answer, said, "Kubernetes");
        assert_eq!(without("Send us the Kubernetes contract.", "send us the contract"), "Send us the contract.");
        assert_eq!(without("Kubernetes a Kubernetes b, a Kubernetes b.", "a b a b"), "Kubernetes a b, a b.");
        assert_eq!(without("Привет, это Kubernetes новый план.", "привет это новый план"), "Привет, это новый план.");
        for (answer, said) in [
            // Misheard, also where the neighbours stand together somewhere else
            ("Move the Kubernetes cluster.", "move the cube are netties cluster"),
            ("Move the Kubernetes cluster, the cluster.", "move the cube netties cluster the cluster"),
            // Not between two words
            ("Kubernetes runs.", "runs"),
            ("It runs Kubernetes.", "it runs"),
            ("the (Kubernetes) contract", "the contract"),
        ] {
            assert_eq!(without(answer, said), answer);
        }
        assert_eq!(without_added("a b", "a b", ""), "a b");
    }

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
            ("So um I think we should go.", "So I think we should go."),
            ("Um, yes.", "Yes."),
            ("Um I think you can do it.", "I think you can do it."),
            ("Hmm, let me see. Mmm, yes.", "Let me see. Yes."),
            ("Mm, that is good.", "That is good."),
            ("Ммм, давайте. Хмм, э-э, да.", "Давайте. Да."),
            ("Это э-э-э важно.", "Это важно."),
            // A measure, a yes and a no, names, and a German sentence with a word that is English too
            ("It is 5 mm, or 35 mm wide.", "It is 5 mm, or 35 mm wide."),
            ("Толщина 10 мм, не больше.", "Толщина 10 мм, не больше."),
            ("Mm-hmm, that is it.", "Mm-hmm, that is it."),
            ("I think Professor Um is there.", "I think Professor Um is there."),
            ("An HMM is a model of the text.", "An HMM is a model of the text."),
            ("Wer hat um Hilfe gebeten? Yes!", "Wer hat um Hilfe gebeten? Yes!"),
            ("Se for um problema, ligue.", "Se for um problema, ligue."),
            ("Só preciso de um for loop.", "Só preciso de um for loop."),
            ("Geht um State of the Art.", "Geht um State of the Art."),
            ("Meeting um 5 with the team.", "Meeting um 5 with the team."),
            ("Nothing here.", "Nothing here."),
        ] {
            assert_eq!(without_fillers(said, None), written, "{said}");
        }
        // The voice model was told that it is English
        assert_eq!(without_fillers("Go um home.", Some("en")), "Go home.");
        assert_eq!(without_fillers("Go um home.", None), "Go um home.");
        assert_eq!(without_fillers("Er kam, um zu helfen.", Some("en")), "Er kam, um zu helfen.");
        // Or that it is not
        assert_eq!(without_fillers("Preciso de um update of the app.", Some("pt")), "Preciso de um update of the app.");
    }

    #[test]
    fn credits_of_subtitles_were_not_said() {
        assert_eq!(without_inventions(" Thanks for watching! "), "");
        assert_eq!(without_inventions("Субтитры сделал DimaTorzok"), "");
        assert_eq!(without_inventions("Привет, давай созвонимся завтра в три часа. Субтитры создавал DimaTorzok"), "Привет, давай созвонимся завтра в три часа.");
        assert_eq!(without_inventions("Tell them thanks for watching the kids."), "Tell them thanks for watching the kids.");
    }

    #[test]
    fn only_the_text_of_an_answer_is_used() {
        for (answer, given, text) in [
            ("Here is the corrected text:\n\nHello, Anna.", "hello anna", "Hello, Anna."),
            ("Sure! Here's the message:\nHello.", "hello", "Hello."),
            ("Corrected version:\nHello.", "hello", "Hello."),
            ("Вот исправленный текст:\nПривет.", "привет", "Привет."),
            ("\"Hello, Anna.\"", "hello anna", "Hello, Anna."),
            ("«Привет.»", "привет", "Привет."),
            ("<dictation 7f>\nHello.\n</dictation 7f>", "hello", "Hello."),
            ("Here is the text:\n“Hello.”", "hello", "Hello."),
            // What was said, and what is no introduction
            ("Here is the message for Anna:\nCome home.", "here's the message for anna come home", "Here is the message for Anna:\nCome home."),
            ("Here is what we need:\nMilk and eggs.", "this is what we need milk and eggs", "Here is what we need:\nMilk and eggs."),
            ("Here is the text: hello.", "hello", "Here is the text: hello."),
            ("Вот что нужно:\nМолоко.", "вот что нужно молоко", "Вот что нужно:\nМолоко."),
            ("\"Hello.\"", "quote hello end of quote", "\"Hello.\""),
            ("«Привет.»", "открой кавычки привет закрой кавычки", "«Привет.»"),
            ("\"Yes\" is not \"no\"", "yes is not no", "\"Yes\" is not \"no\""),
            ("The tag <dictation> is new.", "the tag <dictation> is new", "The tag <dictation> is new."),
            // Own instructions can translate what was said
            ("Here is the message for Anna:\nCome home.", "вот сообщение для анны приходи домой", "Here is the message for Anna:\nCome home."),
            ("Here is the e-mail for Anna:\nCome home.", "here is the email for anna come home", "Here is the e-mail for Anna:\nCome home."),
            ("Here is the text:\nCome home.", "вот что, приходи домой", "Come home."),
        ] {
            assert_eq!(without_wrapping(answer, given, ""), text, "{answer}");
        }
        let answer = "Here is the text:\n\"Hello.\"";
        assert_eq!(without_wrapping(answer, "hello", "Translate the text into English."), "Hello.");
        assert_eq!(without_wrapping(answer, "hello", "Begin with: Here is the text"), "Here is the text:\n\"Hello.\"");
        assert_eq!(without_wrapping(answer, "hello", "Put the text into quotation marks."), "\"Hello.\"");
    }

    #[test]
    fn dashes_are_not_words() {
        assert_eq!(count_words("Раз — два, three."), 3);
    }
}
