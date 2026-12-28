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
pub fn detection_code(code: &str) -> &str {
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
    /// Detect the spoken language among these pack languages.
    Detect(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedLanguage(pub String);

/// Resolve Meetily's language preference against the languages of a pack. The preference is
/// one code, several separated by commas ("ru,en"), or automatic: every language of the pack.
pub fn resolve_language<S: AsRef<str>>(
    pack_languages: &[S],
    preference: Option<&str>,
) -> Result<LanguageChoice, UnsupportedLanguage> {
    let wanted: Vec<&str> = preference
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|code| !code.is_empty())
        .collect();
    // TinyASR cannot translate, so "auto-translate" transcribes in the spoken language.
    let automatic =
        wanted.is_empty() || wanted.iter().any(|code| matches!(*code, "auto" | "auto-translate"));
    let selected: Vec<&str> = if automatic {
        pack_languages.iter().map(AsRef::as_ref).collect()
    } else {
        wanted
            .into_iter()
            .map(|code| {
                find_language(pack_languages, code)
                    .ok_or_else(|| UnsupportedLanguage(code.to_string()))
            })
            .collect::<Result<_, _>>()?
    };

    // Spellings of one language sound the same: the first of them stands for the language.
    let mut candidates: Vec<String> = Vec::new();
    for code in selected {
        if !candidates.iter().any(|known| detection_code(known) == detection_code(code)) {
            candidates.push(code.to_string());
        }
    }
    Ok(if candidates.len() == 1 {
        LanguageChoice::Fixed(candidates.remove(0))
    } else {
        LanguageChoice::Detect(candidates)
    })
}

/// The pack language for one of Meetily's codes: the same code, or the first variant of it.
fn find_language<'a, S: AsRef<str>>(pack_languages: &'a [S], code: &str) -> Option<&'a str> {
    let languages = || pack_languages.iter().map(AsRef::as_ref);
    let wanted = if code == "nn" { "no-Nynorsk" } else { code };
    languages()
        .find(|language| language.eq_ignore_ascii_case(wanted))
        .or_else(|| languages().find(|language| base_code(language).eq_ignore_ascii_case(wanted)))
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
        // The known language may have been deselected since.
        let known = self.known.clone().filter(|known| scores.iter().any(|(code, _)| code == known));
        Some(known.unwrap_or_else(|| best.clone()))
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
        assert_eq!(resolve_language(&["en", "uz-Latn", "uz-Cyrl"], None), detect(&["en", "uz-Latn"]));
        assert_eq!(
            resolve_language(&["ku-Kurmanji", "ku-Sorani"], None),
            detect(&["ku-Kurmanji", "ku-Sorani"])
        );
    }

    #[test]
    fn several_languages_are_detected_only_among_themselves() {
        let detect = |codes: &[&str]| {
            Ok(LanguageChoice::Detect(codes.iter().map(|c| c.to_string()).collect()))
        };
        assert_eq!(resolve_language(EN_RU_UK, Some("ru,en")), detect(&["ru", "en"]));
        assert_eq!(resolve_language(EN_RU_UK, Some(" ru , en, ru,")), detect(&["ru", "en"]));
        assert_eq!(resolve_language(EN_RU_UK, Some("ru,")), fixed("ru"));
        assert_eq!(resolve_language(EN_RU_UK, Some("auto,ru")), detect(&["en", "ru", "uk"]));
        // Both spellings sound the same, so the detector could not choose between them.
        assert_eq!(resolve_language(&["nl", "no-Bokmål", "no-Nynorsk"], Some("nn,no")), fixed("no-Nynorsk"));
    }

    #[test]
    fn every_selected_language_must_be_in_the_pack() {
        assert_eq!(
            resolve_language(EN_RU_UK, Some("ru,de")),
            Err(UnsupportedLanguage("de".to_string()))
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
    fn a_language_that_is_no_longer_selected_is_forgotten() {
        let mut tracker = LanguageTracker::default();
        tracker.choose(&scores(&[("en", 0.01), ("uk", 0.93)]), 6.0);
        assert_eq!(tracker.choose(&scores(&[("en", 0.5), ("ru", 0.4)]), 0.5).as_deref(), Some("en"));
    }

    #[test]
    fn first_unsure_detection_uses_the_best_guess_without_remembering_it() {
        let mut tracker = LanguageTracker::default();
        assert_eq!(tracker.choose(&scores(&[("en", 0.5), ("ru", 0.4)]), 0.5).as_deref(), Some("en"));
        assert_eq!(tracker.choose(&scores(&[("en", 0.4), ("ru", 0.5)]), 0.5).as_deref(), Some("ru"));
        assert_eq!(tracker.choose(&[], 5.0), None);
    }
}
