//! Full-text search over the transcripts.
//!
//! SQLite cannot ignore case or word endings in Cyrillic text, so the words are compared here.

use super::meetings::{lines, Meeting, LINE_ORDER};
use anyhow::Result;
use futures_util::TryStreamExt;
use rust_stemmers::{Algorithm, Stemmer};
use sqlx::sqlite::SqliteConnection;
use sqlx::Row;
use std::collections::{BTreeMap, HashMap};

/// More words than this in a query are ignored.
const MAX_WORDS: usize = 32;
/// Fragments that match much worse than the best one are left out.
const MIN_RELATIVE_SCORE: f64 = 0.4;

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word.to_lowercase().replace('ё', "е"))
}

fn stem(word: &str) -> String {
    let is_cyrillic = word.chars().any(|c| ('а'..='я').contains(&c) || matches!(c, 'і' | 'ї' | 'є' | 'ґ'));
    let algorithm = if is_cyrillic { Algorithm::Russian } else { Algorithm::English };
    Stemmer::create(algorithm).stem(word).into_owned()
}

/// A word of the query that also matches its other forms: "сроки" finds "сроков".
struct QueryWord {
    word: String,
    stem: String,
    /// Compared first, because it rules out almost every word.
    beginning: String,
}

impl QueryWord {
    fn new(word: String) -> Self {
        let stem = stem(&word);
        let beginning = word.chars().take(3).collect();
        Self { word, stem, beginning }
    }

    fn matches(&self, word: &str) -> bool {
        if !word.starts_with(&self.beginning) {
            return false;
        }
        if word == self.word {
            return true;
        }
        // Numbers and very short words have no other forms.
        let stem_length = self.stem.chars().count();
        if stem_length < 3 || self.word.chars().any(|c| c.is_ascii_digit()) {
            return false;
        }
        // An ending longer than the stem makes another word: "кот" is not in "который".
        let has_ending = word
            .strip_prefix(self.stem.as_str())
            .is_some_and(|ending| ending.chars().count() <= stem_length.min(5));
        has_ending || stem(word) == self.stem
    }
}

pub struct Query(Vec<QueryWord>);

impl Query {
    pub fn new(text: &str) -> Self {
        let mut unique: Vec<String> = Vec::new();
        for word in words(text) {
            if !unique.contains(&word) && unique.len() < MAX_WORDS {
                unique.push(word);
            }
        }
        Self(unique.into_iter().map(QueryWord::new).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Bit n is set if the text contains word n of the query.
    fn found_in(&self, text: &str) -> u32 {
        words(text).fold(0, |found, word| {
            self.0.iter().enumerate().fold(found, |found, (n, query_word)| {
                if found & (1 << n) == 0 && query_word.matches(&word) { found | (1 << n) } else { found }
            })
        })
    }

    pub fn matches_all(&self, text: &str) -> bool {
        self.found_in(text).count_ones() as usize == self.0.len()
    }
}

/// Part of a meeting around matching lines.
pub struct Fragment {
    pub lines: Vec<String>,
}

pub struct Found<'a> {
    pub meeting: &'a Meeting,
    pub title_matches: bool,
    pub fragments: Vec<Fragment>,
}

/// The best `limit` fragments, the most relevant meeting first.
pub async fn search<'a>(
    connection: &mut SqliteConnection,
    meetings: &'a [Meeting],
    query: &Query,
    speaker: Option<&Query>,
    limit: usize,
) -> Result<Vec<Found<'a>>> {
    let positions: HashMap<&str, usize> =
        meetings.iter().enumerate().map(|(i, meeting)| (meeting.id.as_str(), i)).collect();
    let titles: Vec<u32> = meetings.iter().map(|meeting| query.found_in(&meeting.title)).collect();

    // Words found in every line, without keeping the text of all meetings in memory
    let mut found: Vec<Vec<(u32, bool)>> = meetings.iter().map(|_| Vec::new()).collect();
    let sql = format!(
        "SELECT t.meeting_id, t.speaker, t.transcript FROM transcripts t ORDER BY t.meeting_id, {}",
        LINE_ORDER
    );
    let mut rows = sqlx::query(&sql).fetch(&mut *connection);
    while let Some(row) = rows.try_next().await? {
        let Some(&position) = positions.get(row.get::<&str, _>(0)) else { continue };
        let said_by_speaker = speaker.map_or(true, |speaker| {
            meetings[position]
                .speaker_label(row.get::<Option<&str>, _>(1))
                .is_some_and(|label| speaker.matches_all(&label))
        });
        found[position].push((query.found_in(row.get::<&str, _>(2)), said_by_speaker));
    }
    drop(rows);

    // Rare words matter more, so "what did we decide about the budget" finds the budget.
    let line_count = found.iter().map(Vec::len).sum::<usize>() as f64;
    let weights: Vec<f64> = (0..query.0.len())
        .map(|n| {
            let count = found.iter().flatten().filter(|(words, _)| words & (1 << n) != 0).count();
            (1.0 + line_count / count.max(1) as f64).ln()
        })
        .collect();
    let score = |found: u32| -> f64 {
        weights.iter().enumerate().filter(|(n, _)| found & (1 << n) != 0).map(|(_, weight)| weight).sum()
    };

    let mut hits: Vec<(f64, usize, usize)> = Vec::new();
    for (position, lines) in found.iter().enumerate() {
        for (i, &(own, said_by_speaker)) in lines.iter().enumerate() {
            if own == 0 || !said_by_speaker {
                continue;
            }
            // Words next to the line and in the title count half.
            let mut nearby = titles[position];
            if i > 0 { nearby |= lines[i - 1].0 }
            if let Some(next) = lines.get(i + 1) { nearby |= next.0 }
            hits.push((score(own) + score(nearby & !own) / 2.0, position, i));
        }
    }
    // Meetings are sorted newest first, which decides between equal scores.
    hits.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let cutoff = hits.first().map_or(0.0, |best| best.0 * MIN_RELATIVE_SCORE);

    let mut order: Vec<usize> = Vec::new();
    let mut chosen: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &(_, position, line) in hits.iter().filter(|hit| hit.0 >= cutoff).take(limit) {
        if !order.contains(&position) {
            order.push(position);
        }
        chosen.entry(position).or_default().push(line);
    }
    // A title that matches as a whole is an answer even if nobody said the words.
    if speaker.is_none() {
        for (position, meeting) in meetings.iter().enumerate() {
            if !order.contains(&position) && order.len() < limit && query.matches_all(&meeting.title) {
                order.push(position);
            }
        }
    }

    let mut results = Vec::new();
    for position in order {
        let meeting = &meetings[position];
        let mut fragments = Vec::new();
        if let Some(mut hits) = chosen.remove(&position) {
            hits.sort_unstable();
            let lines = lines(&mut *connection, &meeting.id).await?;
            for range in around(&hits, lines.len()) {
                fragments.push(Fragment { lines: lines[range].iter().map(|line| meeting.format_line(line)).collect() });
            }
        }
        results.push(Found { meeting, title_matches: titles[position] != 0, fragments });
    }
    Ok(results)
}

/// In Markdown, up to about this many characters
pub fn in_words(found: &[Found], longest: usize) -> String {
    let mut text = String::new();
    for result in found {
        text += &format!("## {}\n", result.meeting.describe());
        if result.fragments.is_empty() && result.title_matches {
            text += "(the title matches)\n";
        }
        let fragments: Vec<String> = result.fragments.iter().map(|fragment| fragment.lines.join("\n")).collect();
        text += &format!("{}\n\n", fragments.join("\n...\n"));
        if text.chars().count() > longest {
            text += "More was found. Narrow the search to see it.\n";
            break;
        }
    }
    text
}

/// Every line with the one before and after it; neighbouring ranges are joined.
fn around(lines: &[usize], count: usize) -> Vec<std::ops::Range<usize>> {
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    for &line in lines {
        let range = line.saturating_sub(1)..(line + 2).min(count);
        match ranges.last_mut() {
            Some(last) if range.start <= last.end => last.end = range.end.max(last.end),
            _ if range.start < range.end => ranges.push(range),
            _ => {}
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::super::meetings::{list, open, tests::sample, Period};
    use super::*;

    #[test]
    fn other_forms_of_a_word_match() {
        for (query, text) in [
            ("сроки", "Обсудим сроков"), ("СРОК", "по срокам"), ("ещё", "и еще раз"), ("договорились", "договорились"),
            ("встреча", "после встречи"), ("бюджет", "бюджетом"), ("decisions", "a decision"), ("companies", "the company"),
            ("20", "by 20 percent"), ("рішення", "це рішення"),
        ] {
            assert!(Query::new(query).matches_all(text), "{} / {}", query, text);
        }
        for (query, text) in [("срок", "сорок"), ("20", "2026"), ("кот", "который"), ("он", "онлайн"), ("plan", "planetarium")] {
            assert!(!Query::new(query).matches_all(text), "{} / {}", query, text);
        }
    }

    #[test]
    fn neighbouring_lines_are_shown_once() {
        assert_eq!(around(&[0, 1, 5], 10), vec![0..3, 4..7]);
        assert_eq!(around(&[2, 4], 5), vec![1..5]);
        assert!(around(&[], 5).is_empty());
    }

    async fn find(query: &str, speaker: Option<&str>) -> Vec<(String, Vec<Vec<String>>)> {
        let dir = sample().await;
        let mut db = open(dir.path()).await.unwrap();
        let meetings = list(&mut db, Period::default()).await.unwrap();
        let speaker = speaker.map(Query::new);
        search(&mut db, &meetings, &Query::new(query), speaker.as_ref(), 10)
            .await
            .unwrap()
            .into_iter()
            .map(|found| (found.meeting.id.clone(), found.fragments.into_iter().map(|f| f.lines).collect()))
            .collect()
    }

    #[tokio::test]
    async fn a_question_finds_the_passage_with_its_context() {
        let found = find("что решили по переносу релиза", None).await;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "old");
        let text = found[0].1.concat().join("\n");
        assert!(text.contains("[01:10] Анна: Тогда переносим релиз на понедельник"), "{}", text);
        assert!(text.contains("Speaker 2: Я думаю, что мы не успеем"), "{}", text);
    }

    #[tokio::test]
    async fn a_speaker_a_title_and_nothing() {
        let found = find("релиз", Some("Анна")).await;
        assert_eq!(found[0].1.len(), 1);
        assert!(find("релиз", Some("Борис")).await.is_empty());

        assert_eq!(find("review", None).await, vec![("new".to_string(), vec![])]);
        assert!(find("holiday", None).await.is_empty());
    }
}
