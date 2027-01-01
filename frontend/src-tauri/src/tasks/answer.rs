//! Reads the tasks in the answer of a model. It forgives much: a small model writes around the list, or breaks a part of it.

use crate::database::repositories::task::{text_of, Found};
use crate::summary::processor::{contains_reasoning_marker, without_reasoning};
use crate::summary::times::without_times;
use chrono::{Months, NaiveDate};
use serde_json::{Map, Value};
use std::ops::Range;

/// A name or words about a day that are longer are something else
const LONGEST: usize = 100;
/// What small models write instead of null
const NOTHING: [&str; 6] = ["null", "none", "nobody", "unknown", "unassigned", "n/a"];

/// Nothing if there is neither a task nor an empty list in the answer. `numbers`: those of the lines that the model has got.
/// `day`: that of the meeting
pub fn read(answer: &str, numbers: &Range<usize>, day: NaiveDate) -> Option<Vec<Found>> {
    let answer = without_reasoning(answer);
    // Thoughts without an end can have tasks that the model has given up
    if contains_reasoning_marker(&answer) {
        return None;
    }
    let tasks = objects(&answer);
    if tasks.is_empty() && !answer.split_whitespace().collect::<String>().contains("[]") {
        return None;
    }
    Some(tasks.iter().filter_map(|task| found(task, numbers, day)).collect())
}

/// Every object with a task, wherever it is: in a list, in a list that has no end, in another object, or alone
fn objects(text: &str) -> Vec<Map<String, Value>> {
    let (mut found, mut at) = (Vec::new(), 0);
    while let Some(next) = text[at..].find('{') {
        at += next;
        let mut objects = serde_json::Deserializer::from_str(&text[at..]).into_iter::<Map<String, Value>>();
        match objects.next() {
            Some(Ok(object)) if object.contains_key("task") => {
                at += objects.byte_offset();
                found.push(object);
            }
            _ => at += 1,
        }
    }
    found
}

/// Nothing without a usable text. Everything else can be missing or wrong. The lines and the notes have their times in brackets,
/// and a small model copies them.
fn found(task: &Map<String, Value>, numbers: &Range<usize>, day: NaiveDate) -> Option<Found> {
    let words = |field: &str| {
        let words = without_times(task.get(field)?.as_str()?);
        let words = words.trim();
        let is_something = !words.is_empty() && words.chars().count() <= LONGEST && !NOTHING.contains(&words.to_lowercase().as_str());
        is_something.then(|| words.to_string())
    };
    let due_on = words("due").and_then(|due| due.get(..10)?.parse().ok()).filter(|due| (day..=day + Months::new(24)).contains(due));
    let owner = words("owner");
    Some(Found {
        text: text_of(&without_times(task["task"].as_str()?)).ok()?,
        // What somebody does for themselves is for nobody
        for_whom: words("for").filter(|name| owner.as_ref() != Some(name)),
        owner,
        due_on,
        due_words: words("due_words"),
        line: task.get("line").and_then(number).filter(|line| numbers.contains(line)),
    })
}

/// 12, 12.0, "12", "line 12" or "12 [05:12]". A time alone is no line, also without brackets
fn number(value: &Value) -> Option<usize> {
    match value {
        Value::Number(number) => number.as_f64().map(|number| number as usize),
        Value::String(text) => {
            let parts = text.split(|letter: char| !letter.is_ascii_digit() && letter != ':').map(|part| part.trim_matches(':'));
            parts.filter(|part| !part.contains(':')).find(|part| !part.is_empty())?.parse().ok()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::request::INSTRUCTIONS;
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    /// Of a meeting on a Wednesday with 20 lines
    fn tasks(answer: &str) -> Option<Vec<Found>> {
        read(answer, &(1..21), day("2027-01-06"))
    }

    fn one(answer: &str) -> Found {
        let mut tasks = tasks(answer).unwrap();
        assert_eq!(tasks.len(), 1, "{answer}");
        tasks.remove(0)
    }

    fn texts(answer: &str) -> Vec<String> {
        tasks(answer).unwrap().into_iter().map(|task| task.text).collect()
    }

    #[test]
    fn the_examples_in_the_instructions_are_right_answers() {
        let answers: Vec<&str> = INSTRUCTIONS.split("Answer:\n").skip(1).map(|rest| rest.lines().next().unwrap()).collect();
        assert_eq!(answers.len(), 2);
        let draft = Found {
            text: "Send the draft of the contract to Boris".into(),
            owner: Some("Anna".into()),
            for_whom: Some("Boris".into()),
            due_on: Some(day("2027-01-08")),
            due_words: Some("on Friday".into()),
            line: Some(14),
        };
        let licence = Found { text: "Renew the licence".into(), due_on: Some(day("2027-01-31")), due_words: Some("before the end of the month".into()), line: Some(17), ..Default::default() };
        assert_eq!(tasks(answers[0]).unwrap(), [draft, licence]);
        assert_eq!(tasks(answers[1]), Some(vec![]));
        let weekday = |text: &str| day(text).format("%A").to_string();
        assert_eq!((weekday("2027-01-06"), weekday("2027-01-08")), ("Wednesday".into(), "Friday".into()));
    }

    #[test]
    fn what_is_written_around_the_list_does_not_matter() {
        let list = r#"[{"task": "Call Anna", "line": 3}, {"task": "Написать Борису", "line": 4}]"#;
        for answer in [
            list.to_string(),
            format!("```json\n{list}\n```"),
            format!("Here are the tasks [from line 3 on]:\n\n{list}\n\nI have left out [] and {{ideas}}."),
            format!(r#"{{"tasks": {list}, "count": 2}}"#),
            format!("<think>Maybe [{{\"task\": \"Call Clara\"}}]? No.</think>{list}"),
            list.replace("}, {", "}\n{"),
        ] {
            assert_eq!(texts(&answer), ["Call Anna", "Написать Борису"], "{answer}");
        }
        assert_eq!(texts(r#"{"task": "Call Anna"}"#), ["Call Anna"]);
    }

    #[test]
    fn no_tasks_and_no_answer_are_not_the_same() {
        for answer in ["[]", "```json\n[ ]\n```", "{\"tasks\": [\n]}", "There are no tasks: []"] {
            assert_eq!(tasks(answer), Some(vec![]), "{answer}");
        }
        for answer in ["", "There are no tasks in this meeting.", r#"[{"text": "Call Anna"}]"#, "<think>Anna will call. [] or", r#"<think>[{"task": "Call Anna"}]"#] {
            assert_eq!(tasks(answer), None, "{answer}");
        }
    }

    #[test]
    fn a_broken_task_does_not_take_the_others_with_it() {
        let broken = r#"[{"task": "Say "hello" to Anna"}, {"task": ""}, {"task": null}, {"task": 5}, {"task": "Call Boris"}, "x", {"owner": "Anna"}, {"task": "Call Cla"#;
        assert_eq!(texts(broken), ["Call Boris"]);
        let long = |length: usize| format!(r#"[{{"task": "{}"}}]"#, "я".repeat(length));
        assert_eq!((texts(&long(500)).len(), texts(&long(501)).len()), (1, 0));
        // Something was read, and it is no task
        assert_eq!(tasks(r#"[{"task": null, "owner": null}]"#), Some(vec![]));
    }

    #[test]
    fn what_has_another_type_is_left_out_or_understood() {
        let line = |value: &str| one(&format!(r#"[{{"task": "Call", "line": {value}}}]"#)).line;
        for value in ["12", "12.0", r#""12""#, r#""line 12""#, r#""line 12: [05:12]""#, r#""12 [05:12]""#, r#""(05:12) 12""#, r#""1:05:12, 12""#] {
            assert_eq!(line(value), Some(12), "{value}");
        }
        for value in ["null", "0", "-1", "21", "1e30", r#""the last""#, r#""05:12""#, r#""at [05:12]""#, "[12]", "true"] {
            assert_eq!(line(value), None, "{value}");
        }
        assert_eq!(one(r#"[{"task": " Call\n Anna ", "owner": 3, "for": ["Anna"], "due": 2027, "due_words": {}}]"#), Found { text: "Call Anna".into(), ..Default::default() });
        for nobody in ["null", "", " ", "None", "N/A", "Unassigned"] {
            assert_eq!(one(&format!(r#"[{{"task": "Call", "owner": "{nobody}"}}]"#)).owner, None, "{nobody}");
        }
        let anna = one(r#"[{"task": "Call", "owner": " Anna (Sales) ", "for": "Anna (Sales)"}]"#);
        assert_eq!((anna.owner.as_deref(), anna.for_whom), (Some("Anna (Sales)"), None));
    }

    #[test]
    fn a_time_that_a_model_has_copied_is_in_no_task() {
        let clean = Found { text: "Call Anna at 14:30".into(), owner: Some("Boris".into()), for_whom: Some("Clara".into()), due_on: Some(day("2027-01-08")), due_words: Some("by Friday".into()), line: Some(12) };
        for answer in [
            r#"{"task": "Call Anna at 14:30 [05:12]", "owner": "Boris [05:12]", "for": "[05:12] Clara", "due": "2027-01-08 [05:12]", "due_words": "by Friday [05:12]", "line": "[05:12] 12"}"#,
            r#"{"task": "[1:05:12] Call Anna **[05:12]** at 14:30", "owner": "Boris", "for": "Clara", "due": "2027-01-08", "due_words": "[05:12] by Friday", "line": "12 [05:12]"}"#,
        ] {
            assert_eq!(one(answer), clean, "{answer}");
        }
        // Nothing else was said, and it is not the line 5
        let only_times = r#"[{"task": "Call Anna", "owner": "[05:12]", "due": "[05:12]", "due_words": "[05:12]", "line": "[05:12]"}, {"task": "[05:12]"}]"#;
        assert_eq!(one(only_times), Found { text: "Call Anna".into(), ..Default::default() });
    }

    #[test]
    fn a_day_is_not_before_the_meeting_and_not_far_away() {
        let due = |text: &str| one(&format!(r#"[{{"task": "Call", "due": "{text}", "due_words": "then"}}]"#));
        for (text, expected) in [("2027-01-06", "2027-01-06"), ("2029-01-06", "2029-01-06"), ("2027-01-08T12:00:00Z", "2027-01-08")] {
            assert_eq!(due(text).due_on, Some(day(expected)), "{text}");
        }
        for text in ["2027-01-05", "2029-01-07", "2027-02-30", "08.01.2027", "Friday", "в пятницу, 8-го", "null"] {
            assert_eq!(due(text).due_on, None, "{text}");
        }
        assert_eq!(due("Friday").due_words.as_deref(), Some("then"));
    }
}
