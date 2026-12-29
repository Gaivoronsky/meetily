//! The languages of Cohere Transcribe 2, and which one it is told.

use crate::tinyasr_engine::language::{base_code, UnsupportedLanguage};

/// `prompt_slots` in `processor_config.json` of the [models](https://huggingface.co/onnx-community/cohere-transcribe-2.0-nano-ONNX).
/// They were not trained on any other, so speech in one comes out as nonsense.
pub const LANGUAGES: [&str; 14] = ["ar", "de", "el", "en", "es", "fr", "it", "ja", "ko", "nl", "pl", "pt", "vi", "zh"];

/// The model finds the language itself, among all of its own.
pub const AUTOMATIC: &str = "unklang";

/// What the prompt gets for the language preference of Meetily. The model can be told one language, so several of them
/// ("en,de") are automatic, if it knows them all. It cannot translate: "auto-translate" is written in the spoken language.
pub fn prompt_language(preference: Option<&str>) -> Result<&'static str, UnsupportedLanguage> {
    let wanted: Vec<&str> = preference.unwrap_or_default().split(',').map(str::trim).filter(|code| !code.is_empty()).collect();
    if wanted.iter().any(|code| matches!(*code, "auto" | "auto-translate")) {
        return Ok(AUTOMATIC);
    }
    // "zh-Hant" sounds like "zh"
    let known = |code: &str| LANGUAGES.into_iter().find(|language| language.eq_ignore_ascii_case(base_code(code)));
    let languages = wanted.iter().map(|code| known(code).ok_or_else(|| UnsupportedLanguage(code.to_string()))).collect::<Result<Vec<_>, _>>()?;
    Ok(match languages[..] {
        [language] => language,
        _ => AUTOMATIC,
    })
}

/// Whether the parts of a text are put together without spaces
pub fn has_no_spaces(language: &str, text: &str) -> bool {
    if language != AUTOMATIC {
        return matches!(language, "ja" | "zh");
    }
    // Kana, and the characters of Chinese that Japanese has too
    let is_joined = |c: &char| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}');
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    text.chars().filter(is_joined).count() * 2 > letters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_is_told_and_everything_else_is_automatic() {
        assert_eq!(prompt_language(Some("de")), Ok("de"));
        assert_eq!(prompt_language(Some(" EN ")), Ok("en"));
        assert_eq!((prompt_language(Some("zh-Hant")), prompt_language(Some("en-GB"))), (Ok("zh"), Ok("en")));
        for automatic in [None, Some(""), Some("auto"), Some("auto-translate"), Some("en,de"), Some("auto,ru")] {
            assert_eq!(prompt_language(automatic), Ok(AUTOMATIC), "{automatic:?}");
        }
    }

    #[test]
    fn a_language_that_the_model_does_not_know_is_an_error() {
        for (preference, unknown) in [("ru", "ru"), ("uk", "uk"), ("en,ru", "ru")] {
            assert_eq!(prompt_language(Some(preference)), Err(UnsupportedLanguage(unknown.into())));
        }
    }

    #[test]
    fn only_chinese_and_japanese_are_written_without_spaces() {
        assert!(has_no_spaces("ja", "") && has_no_spaces("zh", "OK") && !has_no_spaces("ko", "안녕하세요") && !has_no_spaces("en", "東京"));
        assert!(has_no_spaces(AUTOMATIC, "来週の予算は OK です。") && !has_no_spaces(AUTOMATIC, "The word 東京 means Tokyo."));
        assert!(!has_no_spaces(AUTOMATIC, "안녕하세요") && !has_no_spaces(AUTOMATIC, "45."));
    }
}
