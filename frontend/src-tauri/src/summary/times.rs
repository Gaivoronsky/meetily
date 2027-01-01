//! The times in a summary: "[05:12]" at the end of a bullet leads to the line of the transcript that begins there.

use regex::{Captures, Regex};
use std::sync::LazyLock;

/// "[05:12]", "[75:12]" or "[1:15:12]" with the spaces before it, and the marks of bold text or code directly around it. Of several
/// in one pair of brackets the first one counts.
static TIME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([ \t]*)([*_`]*)\[(?:(\d{1,2}):)?(\d{1,3}):([0-5]\d)(?:[\s,;–—-]+(?:\d{1,3}:){1,2}\d{2})*\]([*_`]*)").unwrap());
static BULLET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:[-*+•]|\d{1,3}[.)])\s").unwrap());

/// So many seconds a model can be wrong
const NEAR: u32 = 2;

fn seconds(time: &Captures) -> u32 {
    (3..6).fold(0, |sum, part| sum * 60 + time.get(part).map_or(0, |part| part.as_str().parse().unwrap_or(0)))
}

/// "[05:12]", and "[75:12]" after more than an hour
pub fn in_minutes(seconds: u32) -> String {
    format!("[{:02}:{:02}]", seconds / 60, seconds % 60)
}

/// When the lines of a transcript begin, in seconds. The page writes them, see `transcriptLine` in speakers.ts.
pub fn times_of(transcript: &str) -> Vec<u32> {
    let begins = |line: &str| TIME.captures(line).filter(|time| time.get(0).is_some_and(|all| all.start() == 0)).map(|time| seconds(&time));
    transcript.lines().filter_map(begins).collect()
}

/// Only times at which a line begins: a wrong one would lead to the wrong place. A bullet has one of them, at its end. But a
/// template of the user can ask for them elsewhere, and then each stays where it is (`in_place`).
pub fn with_right_times(markdown: &str, times: &[u32], in_place: bool) -> String {
    let right = |time: &Captures| {
        let said = seconds(time);
        let nearest = times.iter().min_by_key(|time| time.abs_diff(said)).filter(|time| time.abs_diff(said) <= NEAR)?;
        Some(in_minutes(*nearest))
    };
    let clean = |line: &str| {
        if !TIME.is_match(line) {
            return line.to_string();
        }
        let text = line.trim_start();
        // In a table they can be one of its columns
        if in_place || text.starts_with('|') {
            let corrected = TIME.replace_all(line, |time: &Captures| right(time).map_or_else(|| rest(time), |right| [&time[1], &time[2], &right, &time[6]].concat()));
            // A time that is gone from the beginning leaves the space after it
            return line[..line.len() - text.len()].to_string() + corrected.trim_start();
        }
        let time = TIME.captures_iter(line).find_map(|time| right(&time)).filter(|_| BULLET.is_match(line));
        without_times(line) + &time.map_or(String::new(), |time| format!(" {time}"))
    };
    markdown.lines().map(clean).collect::<Vec<_>>().join("\n")
}

/// The same times in another form, where the transcript has them so
pub fn with_times_as(markdown: &str, write: fn(f64) -> String) -> String {
    TIME.replace_all(markdown, |time: &Captures| format!("{}{}[{}]{}", &time[1], &time[2], write(seconds(time).into()), &time[6])).into_owned()
}

/// What stays without a time: marks that are not only around it, because they begin or end at other words
fn rest(time: &Captures) -> String {
    match (&time[2], &time[6]) {
        (before, after) if before == after => String::new(),
        ("", after) => after.to_string(),
        (before, after) => [&time[1], before, after].concat(),
    }
}

/// Times as words: "14:30" in place of "[14:30]", where they lead to no line
pub fn as_words(text: &str) -> String {
    TIME.replace_all(text, |time: &Captures| time[0].replace(['[', ']'], "")).into_owned()
}

pub fn without_times(line: &str) -> String {
    TIME.replace_all(line, rest).trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRANSCRIPT: &str = "[00:04] You: Shall we begin?\n[05:12] Anna: The price stays, as I said at [09:09].\n[05:15] Boris: Good.\nWithout a time\n[75:12] Anna: Bye.";

    fn cleaned(line: &str) -> String {
        with_right_times(line, &times_of(TRANSCRIPT), false)
    }

    #[test]
    fn a_time_is_one_at_which_a_line_begins() {
        assert_eq!([4, 312, 4512].map(in_minutes), ["[00:04]", "[05:12]", "[75:12]"]);
        assert_eq!(times_of(TRANSCRIPT), [4, 312, 315, 4512]);
        assert!(times_of("14:30:05 Anna: An old transcript\nBoris: An imported one").is_empty());
    }

    #[test]
    fn a_time_that_is_nearly_right_becomes_right_and_a_wrong_one_goes() {
        assert_eq!(cleaned("- The price stays [05:12]"), "- The price stays [05:12]");
        assert_eq!([cleaned("- Good [05:16]"), cleaned("- Good [05:13]"), cleaned("- Good [05:17]")], ["- Good [05:15]", "- Good [05:12]", "- Good [05:15]"]);
        assert_eq!([cleaned("- Good [05:18]"), cleaned("- Good [44:00]")], ["- Good"; 2]);
        // More than an hour, in both forms
        assert_eq!([cleaned("1. Bye [75:12]"), cleaned("1. Bye [1:15:11]")], ["1. Bye [75:12]"; 2]);
    }

    #[test]
    fn a_bullet_has_one_time_at_its_end() {
        assert_eq!(cleaned("  * The price [44:00] stays [05:12], Boris agrees [05:15]."), "  * The price stays, Boris agrees. [05:12]");
        assert_eq!([cleaned("- [05:12] The price stays"), cleaned("- The price stays [05:12, 05:15]"), cleaned("- The price stays [05:12–05:15]")], ["- The price stays [05:12]"; 3]);
    }

    #[test]
    fn there_are_no_times_outside_of_bullets() {
        let summary = "# Price [05:12]\n\nThe price stays [05:12]. Boris agrees.\n\n- The price stays [05:12]\n\n## Open questions [05:15]\n- [ ] Ask [x] about [2027] [05:15]";
        let expected = "# Price\n\nThe price stays. Boris agrees.\n\n- The price stays [05:12]\n\n## Open questions\n- [ ] Ask [x] about [2027] [05:15]";
        assert_eq!(cleaned(summary), expected);
        // In a table of the user they stay in their column
        assert_eq!(cleaned("| Anna | [05:13] | [44:00] |"), "| Anna | [05:12] | |");
    }

    #[test]
    fn a_template_of_the_user_has_its_times_where_it_wants_them() {
        let summary = "## [05:13] Price\n\n[05:12] The price stays. Boris agrees [05:15].\n\n**[75:12]** Anna leaves.\n\n- [05:12] The price, and [05:15] Boris\n| [05:13] | Anna |";
        let expected = "## [05:12] Price\n\n[05:12] The price stays. Boris agrees [05:15].\n\n**[75:12]** Anna leaves.\n\n- [05:12] The price, and [05:15] Boris\n| [05:12] | Anna |";
        let in_place = |text: &str| with_right_times(text, &times_of(TRANSCRIPT), true);
        assert_eq!(in_place(summary), expected);
        // A wrong one goes, and nothing else changes
        let wrong = "## [44:00] Price\n[44:00] The price [33:00] stays [05:12]  \n  **[44:00]** Good\n- [44:00] Bye **[33:00]**";
        assert_eq!(in_place(wrong), "## Price\nThe price stays [05:12]  \n  Good\n- Bye");
    }

    #[test]
    fn the_marks_around_a_time_go_with_it() {
        for line in ["- The price stays **[05:12]**", "- The price stays `[05:12]`", "- The price stays __[05:13]__", "- **[05:12]** The price stays", "- The price **[44:00]** stays *[05:12]*"] {
            assert_eq!(cleaned(line), "- The price stays [05:12]", "{line}");
        }
        assert_eq!(cleaned("The price stays **[05:12]**"), "The price stays");
        // Those of other words stay
        assert_eq!([cleaned("- **The price stays [05:12]**"), cleaned("- The price **stays**[05:12]")], ["- **The price stays** [05:12]", "- The price **stays** [05:12]"]);
        assert_eq!(with_times_as("- The price stays **[75:12]**", |_| "1:15:12".into()), "- The price stays **[1:15:12]**");
        assert_eq!(as_words("[10:00] Plan, then **[1:15:12]** and [x]"), "10:00 Plan, then **1:15:12** and [x]");
    }

    #[test]
    fn a_transcript_without_times_gives_a_summary_without_them() {
        let summary = "Ours.\n\n- The price stays [05:12]\n- At 05:12 in the morning  \n  they left";
        for in_place in [false, true] {
            assert_eq!(with_right_times(summary, &[], in_place), "Ours.\n\n- The price stays\n- At 05:12 in the morning  \n  they left");
        }
    }
}
