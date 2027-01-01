//! The documents of docs/ that tell how to use Tandem, for the page Help. They are a part of the app: so they fit this
//! version, and need no network.

use tauri::command;

/// By the names that they have in the links to each other. lib/help.ts has the same.
const DOCUMENTS: [(&str, &str); 11] = [
    ("DICTATION", include_str!("../../../docs/DICTATION.md")),
    ("RECORDING_WINDOW", include_str!("../../../docs/RECORDING_WINDOW.md")),
    ("MEETINGS", include_str!("../../../docs/MEETINGS.md")),
    ("SPEAKERS", include_str!("../../../docs/SPEAKERS.md")),
    ("TASKS", include_str!("../../../docs/TASKS.md")),
    ("CALLS", include_str!("../../../docs/CALLS.md")),
    ("AGENTS_BY_VOICE", include_str!("../../../docs/AGENTS_BY_VOICE.md")),
    ("CLAUDE_SUMMARIES", include_str!("../../../docs/CLAUDE_SUMMARIES.md")),
    ("CLAUDE_CONNECTION", include_str!("../../../docs/CLAUDE_CONNECTION.md")),
    ("UPDATES", include_str!("../../../docs/UPDATES.md")),
    ("PRIVACY_POLICY", include_str!("../../../PRIVACY_POLICY.md")),
];

/// Only for those who work on the code
const NOT_SHOWN: [&str; 3] = ["## How it works", "## Code", "## Credits"];

#[command]
pub async fn get_help(document: String) -> Result<String, String> {
    let found = DOCUMENTS.iter().find(|(name, _)| *name == document);
    found.map(|(_, text)| for_users(text)).ok_or_else(|| "There is no such topic.".to_string())
}

fn for_users(text: &str) -> String {
    let mut is_shown = true;
    let lines = text.lines().filter(|line| {
        if line.starts_with("## ") {
            is_shown = !NOT_SHOWN.contains(line);
        }
        is_shown
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_help_has_what_a_user_needs() {
        for (name, _) in DOCUMENTS {
            let text = get_help(name.to_string()).await.unwrap();
            assert!(text.starts_with("# ") && text.lines().any(|line| line.starts_with("## ")), "{name}");
            assert!(!text.contains(".rs)") && !text.contains(".tsx)"), "{name} shows the source code");
        }
        assert!(get_help("../DICTATION".into()).await.is_err());
    }

    #[test]
    fn a_part_ends_where_the_next_one_begins() {
        assert_eq!(for_users("# A\n## Use\nb\n## Code\nc\n### More\nd\n## Files\ne"), "# A\n## Use\nb\n## Files\ne");
    }
}
