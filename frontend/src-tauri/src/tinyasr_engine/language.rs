//! Choosing the one language TinyASR recognizes in.
//!
//! TinyASR needs exactly one language per call. Letting the recognizer choose among several
//! writes Russian speech in Ukrainian, so automatic detection is done by the separate `tinylid` model.

/// Below these, a detection is only a guess and does not replace the meeting's known language.
const CONFIDENT_SHARE: f32 = 0.8;
const CONFIDENT_SPEECH_SECONDS: f32 = 1.0;

/// `"sr_latn"` -> `"sr"`, `"zh-Hans"` -> `"zh"`.
pub fn base_code(code: &str) -> &str {
    code.split(['-', '_']).next().unwrap_or(code)
}

/// The code the language detector uses for a pack language. It hears languages, not spellings,
/// but it does tell the two Kurdish languages apart.
fn detection_code(code: &str) -> &str {
    if base_code(code) == "ku" {
        code
    } else {
        base_code(code)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LanguageChoice {
    /// Recognize in this pack language.
    Fixed(String),
    /// Detect the language among these detector codes.
    Detect(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedLanguage(pub String);

/// Resolve Meetily's language preference against the languages of a pack.
pub fn resolve_language<S: AsRef<str>>(
    pack_languages: &[S],
    preference: Option<&str>,
) -> Result<LanguageChoice, UnsupportedLanguage> {
    let languages = || pack_languages.iter().map(AsRef::as_ref);
    let preference = preference.map(str::trim).unwrap_or_default();

    // TinyASR cannot translate, so "auto-translate" transcribes in the spoken language.
    if matches!(preference, "" | "auto" | "auto-translate") {
        let mut candidates: Vec<String> = Vec::new();
        for code in languages().map(detection_code) {
            if !candidates.iter().any(|known| known == code) {
                candidates.push(code.to_string());
            }
        }
        return match (candidates.len(), languages().next()) {
            (0 | 1, Some(only)) => Ok(LanguageChoice::Fixed(only.to_string())),
            _ => Ok(LanguageChoice::Detect(candidates)),
        };
    }

    let wanted = if preference == "nn" { "no-Nynorsk" } else { preference };
    languages()
        .find(|code| code.eq_ignore_ascii_case(wanted))
        .or_else(|| languages().find(|code| base_code(code).eq_ignore_ascii_case(wanted)))
        .map(|code| LanguageChoice::Fixed(code.to_string()))
        .ok_or_else(|| UnsupportedLanguage(preference.to_string()))
}

/// The pack language for a detector code: the first variant the pack lists.
pub fn pack_language<'a, S: AsRef<str>>(pack_languages: &'a [S], detected: &str) -> Option<&'a str> {
    pack_languages
        .iter()
        .map(AsRef::as_ref)
        .find(|code| detection_code(code) == detected)
}

/// Remembers the language of the current meeting, so that a short "ok" does not switch it.
#[derive(Debug, Default)]
pub struct LanguageTracker {
    known: Option<String>,
}

impl LanguageTracker {
    /// `scores`: detector probabilities of the candidate languages only.
    pub fn choose(&mut self, scores: &[(String, f32)], speech_seconds: f32) -> Option<String> {
        let total: f32 = scores.iter().map(|(_, score)| score).sum();
        let (best, score) = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let confident = total > 0.0
            && score / total >= CONFIDENT_SHARE
            && speech_seconds >= CONFIDENT_SPEECH_SECONDS;

        if confident {
            self.known = Some(best.clone());
        }
        Some(self.known.clone().unwrap_or_else(|| best.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN_RU_UK: &[&str] = &["en", "ru", "uk"];

    fn fixed(code: &str) -> Result<LanguageChoice, UnsupportedLanguage> {
        Ok(LanguageChoice::Fixed(code.to_string()))
    }

    fn scores(values: &[(&str, f32)]) -> Vec<(String, f32)> {
        values.iter().map(|(code, score)| (code.to_string(), *score)).collect()
    }

    #[test]
    fn explicit_language_is_used_as_is() {
        assert_eq!(resolve_language(EN_RU_UK, Some("ru")), fixed("ru"));
        assert_eq!(resolve_language(EN_RU_UK, Some(" RU ")), fixed("ru"));
    }

    #[test]
    fn language_outside_the_pack_is_an_error() {
        assert_eq!(
            resolve_language(EN_RU_UK, Some("de")),
            Err(UnsupportedLanguage("de".to_string()))
        );
    }

    #[test]
    fn plain_code_selects_the_first_variant() {
        assert_eq!(resolve_language(&["zh-Hans", "zh-Hant"], Some("zh")), fixed("zh-Hans"));
        assert_eq!(resolve_language(&["bg", "sr", "sr_latn"], Some("sr")), fixed("sr"));
        let nordic = &["nl", "no-Bokmål", "no-Nynorsk"];
        assert_eq!(resolve_language(nordic, Some("no")), fixed("no-Bokmål"));
        assert_eq!(resolve_language(nordic, Some("nn")), fixed("no-Nynorsk"));
    }

    #[test]
    fn automatic_modes_detect_among_spoken_languages() {
        let detect = |codes: &[&str]| {
            Ok(LanguageChoice::Detect(codes.iter().map(|c| c.to_string()).collect()))
        };
        for preference in [None, Some(""), Some("auto"), Some("auto-translate")] {
            assert_eq!(resolve_language(EN_RU_UK, preference), detect(&["en", "ru", "uk"]));
        }
        assert_eq!(resolve_language(&["en", "uz-Latn", "uz-Cyrl"], None), detect(&["en", "uz"]));
        assert_eq!(
            resolve_language(&["ku-Kurmanji", "ku-Sorani"], None),
            detect(&["ku-Kurmanji", "ku-Sorani"])
        );
    }

    #[test]
    fn automatic_mode_skips_detection_for_one_spoken_language() {
        assert_eq!(resolve_language(&["fa"], Some("auto")), fixed("fa"));
        assert_eq!(resolve_language(&["ja", "ja-Hira", "ja-Kana"], None), fixed("ja"));
    }

    #[test]
    fn detected_code_maps_to_the_pack_language() {
        assert_eq!(pack_language(&["en", "uz-Latn", "uz-Cyrl"], "uz"), Some("uz-Latn"));
        assert_eq!(pack_language(&["ku-Kurmanji", "ku-Sorani"], "ku-Sorani"), Some("ku-Sorani"));
        assert_eq!(pack_language(EN_RU_UK, "de"), None);
    }

    #[test]
    fn short_or_unsure_speech_keeps_the_known_language() {
        let mut tracker = LanguageTracker::default();
        assert_eq!(tracker.choose(&scores(&[("en", 0.01), ("ru", 0.93)]), 6.0).as_deref(), Some("ru"));
        assert_eq!(tracker.choose(&scores(&[("en", 0.95), ("ru", 0.01)]), 0.4).as_deref(), Some("ru"));
        assert_eq!(tracker.choose(&scores(&[("en", 0.40), ("ru", 0.30)]), 6.0).as_deref(), Some("ru"));
        assert_eq!(tracker.choose(&scores(&[("en", 0.95), ("ru", 0.01)]), 6.0).as_deref(), Some("en"));
    }

    #[test]
    fn first_unsure_detection_uses_the_best_guess_without_remembering_it() {
        let mut tracker = LanguageTracker::default();
        assert_eq!(tracker.choose(&scores(&[("en", 0.5), ("ru", 0.4)]), 0.5).as_deref(), Some("en"));
        assert_eq!(tracker.choose(&scores(&[("en", 0.4), ("ru", 0.5)]), 0.5).as_deref(), Some("ru"));
        assert_eq!(tracker.choose(&[], 5.0), None);
    }
}
