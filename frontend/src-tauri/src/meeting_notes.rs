//! What the user writes down during a meeting or later. It helps the summary, and is never shared with the meeting.

use crate::state::AppState;
use crate::summary::times::{as_words, in_minutes, times_of};
use regex::{Captures, Regex};
use sqlx::{SqliteConnection, SqliteExecutor, SqlitePool};
use std::sync::LazyLock;
use tauri::{command, State};

/// The page writes it behind a line that was begun during the recording, as `in_minutes` does. Anything else in brackets is text.
static TIME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^(.*\S.*) \[(\d{2}|[1-9]\d{2,3}):([0-5]\d)\]$").unwrap());
/// Titles and the marks of items have no time, so what is behind them is text too, see `readNotes` in notesText.ts
static NO_WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^ *(?:#{1,3}(?: .*)?|-(?: \[[ x]\])? *|[1-9]\d{0,2}\. *)$").unwrap());
/// Between the notes of two parts
const GAP: &str = "\n\n";

pub(crate) async fn read(db: impl SqliteExecutor<'_>, meeting_id: &str) -> Result<String, sqlx::Error> {
    let notes: Option<Option<String>> = sqlx::query_scalar("SELECT notes_markdown FROM meeting_notes WHERE meeting_id = ?").bind(meeting_id).fetch_optional(db).await?;
    Ok(notes.flatten().unwrap_or_default())
}

/// `before` is what the page knows to be stored. If the meeting was continued since then, the notes of its new part stay at the end.
async fn write(pool: &SqlitePool, meeting_id: &str, notes: &str, before: Option<&str>) -> Result<(), sqlx::Error> {
    let mut transaction = pool.begin().await?;
    // Changes nothing. A transaction that begins with reading fails if someone else writes before it does
    sqlx::query("UPDATE meeting_notes SET updated_at = updated_at WHERE meeting_id = ?").bind(meeting_id).execute(&mut *transaction).await?;
    let stored = read(&mut *transaction, meeting_id).await?;
    let added = before.and_then(|before| if before.is_empty() { Some(stored.as_str()) } else { stored.strip_prefix(before)?.strip_prefix(GAP) });
    replace(&mut transaction, meeting_id, &together(notes, added.unwrap_or_default())).await?;
    transaction.commit().await
}

/// The notes of two parts. One of them can have none
fn together(first: &str, second: &str) -> String {
    [first, second].into_iter().filter(|notes| !notes.trim().is_empty()).collect::<Vec<_>>().join(GAP)
}

async fn replace(connection: &mut SqliteConnection, meeting_id: &str, notes: &str) -> Result<(), sqlx::Error> {
    if notes.is_empty() {
        sqlx::query("DELETE FROM meeting_notes WHERE meeting_id = ?").bind(meeting_id).execute(connection).await?;
        return Ok(());
    }
    let now = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO meeting_notes (meeting_id, notes_markdown, created_at, updated_at) VALUES (?, ?, ?, ?)
         ON CONFLICT(meeting_id) DO UPDATE SET notes_markdown = excluded.notes_markdown, updated_at = excluded.updated_at",
    )
    .bind(meeting_id).bind(notes).bind(&now).bind(&now).execute(connection).await?;
    Ok(())
}

/// The notes with another text in place of each time, or nothing. Besides that nothing changes, not even the ends of the lines.
pub(crate) fn with_times(notes: &str, write: impl Fn(u32) -> Option<String>) -> String {
    let time = |line: &Captures| {
        if NO_WORDS.is_match(&line[1]) {
            return line[0].to_string();
        }
        let [minutes, seconds] = [2, 3].map(|part| line[part].parse::<u32>().unwrap_or(0));
        write(minutes * 60 + seconds).map_or_else(|| line[1].to_string(), |time| format!("{} {time}", &line[1]))
    };
    TIME.replace_all(notes, time).into_owned()
}

/// The notes of a recording that begins `offset` seconds later now. `lines`: when those of its transcript begin. All times are cut
/// to whole seconds. So a note counts from the line that has begun in its second, or it would lead to the one before that.
fn moved(notes: &str, offset: f64, lines: &[f64]) -> String {
    with_times(notes, |second| {
        let begun = lines.iter().copied().filter(|line| line.floor() == f64::from(second)).fold(second.into(), f64::max);
        Some(in_minutes((begun + offset) as u32))
    })
}

/// The notes of `added` come after those of `meeting`, when a meeting was continued. Their times go on where the added part
/// begins, in seconds. Before its lines are moved
pub async fn join(connection: &mut SqliteConnection, meeting_id: &str, added: &str, offset: f64) -> Result<(), sqlx::Error> {
    let lines: Vec<f64> =
        sqlx::query_scalar("SELECT audio_start_time FROM transcripts WHERE meeting_id = ? AND audio_start_time IS NOT NULL").bind(added).fetch_all(&mut *connection).await?;
    let notes = [read(&mut *connection, meeting_id).await?, moved(&read(&mut *connection, added).await?, offset, &lines)];
    replace(connection, meeting_id, &together(&notes[0], &notes[1])).await?;
    sqlx::query("DELETE FROM meeting_notes WHERE meeting_id = ?").bind(added).execute(connection).await?;
    Ok(())
}

/// The transcript, and what the summary model is told besides it. Without a transcript the notes take its place.
pub async fn add_to_request(pool: &SqlitePool, meeting_id: &str, transcript: String, context: String) -> (String, String) {
    let notes = read(pool, meeting_id).await.unwrap_or_else(|e| {
        log::warn!("The summary is written without the notes: {}", e);
        String::new()
    });
    // Each gets the time of the line that it leads to, as `lineBefore` in summaryTimes.ts finds it. So a model that copies one leads
    // there too. Without such lines there are no times, and if the notes are the text, they would get into the summary
    let lines = times_of(&transcript);
    let notes = with_times(&notes, |begun| lines.iter().filter(|line| **line <= begun).max().or(lines.first()).map(|line| in_minutes(*line)));
    if transcript.trim().is_empty() && !notes.trim().is_empty() {
        let about = "There is no transcript of this meeting. The source text is what the user of this app wrote down during it.";
        // "[10:00] Plan" would be taken for a line of a transcript
        return (as_words(&notes), format!("{context}\n\n{about}").trim_start().to_string());
    }
    (transcript, with_notes(&context, &notes))
}

fn with_notes(context: &str, notes: &str) -> String {
    let notes = notes.trim();
    if notes.is_empty() {
        return context.to_string();
    }
    let about = "Notes that the user of this app took. They show what matters to the user, and how names are written. \
        Where they and the transcript differ, the transcript tells what was said.";
    let times = if with_times(notes, |_| None) != notes {
        " The time at the end of a note is when the user began to write it, so the note is about what was said shortly before. \
        Do not copy it: where your text has times, they are those of lines of the transcript."
    } else {
        ""
    };
    format!("{context}\n\n{about}{times}\n\n{notes}").trim_start().to_string()
}

#[command]
pub async fn get_meeting_notes(state: State<'_, AppState>, meeting_id: String) -> Result<String, String> {
    read(state.db_manager.pool(), &meeting_id).await.map_err(|e| e.to_string())
}

#[command]
pub async fn save_meeting_notes(state: State<'_, AppState>, meeting_id: String, notes: String, before: Option<String>) -> Result<(), String> {
    write(state.db_manager.pool(), &meeting_id, &notes, before.as_deref()).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With two meetings, "a" and "b"
    async fn database() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for id in ["a", "b"] {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, '', '', '')").bind(id).execute(&pool).await.unwrap();
        }
        pool
    }

    #[tokio::test]
    async fn notes_are_kept_joined_and_deleted() {
        let pool = database().await;
        let joins = async || join(&mut *pool.acquire().await.unwrap(), "a", "b", 600.0).await.unwrap();
        assert_eq!(read(&pool, "a").await.unwrap(), "");
        write(&pool, "b", "Ask about the budget", None).await.unwrap();
        write(&pool, "b", "Budget: ask Anna", None).await.unwrap();
        // The first part has none, then one has
        joins().await;
        assert_eq!((read(&pool, "a").await.unwrap().as_str(), read(&pool, "b").await.unwrap().as_str()), ("Budget: ask Anna", ""));
        write(&pool, "b", "Launch in May", None).await.unwrap();
        joins().await;
        assert_eq!(read(&pool, "a").await.unwrap(), "Budget: ask Anna\n\nLaunch in May");
        joins().await;
        assert_eq!(read(&pool, "a").await.unwrap(), "Budget: ask Anna\n\nLaunch in May");
        // The model gets them with the transcript, or as the text if nothing was said
        let request = |text: &str| add_to_request(&pool, "a", text.to_string(), "A sales call".to_string());
        let (text, context) = request("Hello").await;
        assert!(text == "Hello" && context.starts_with("A sales call") && context.ends_with("Launch in May"));
        let (text, context) = request(" ").await;
        assert!(text.starts_with("Budget: ask Anna") && context.contains("no transcript") && !context.contains("Launch"));
        write(&pool, "a", " ", None).await.unwrap();
        assert_eq!(request("").await, (String::new(), "A sales call".to_string()));
        assert_eq!(read(&pool, "a").await.unwrap(), "");
        assert!(write(&pool, "none", "x", None).await.is_err());
    }

    #[tokio::test]
    async fn the_notes_of_a_second_part_stay_if_the_page_knows_only_the_first_ones() {
        let pool = database().await;
        for (first, typed, both) in [("First", "First!", "First!\n\nSecond [10:08]"), ("", "First", "First\n\nSecond [10:08]"), ("First", "", "Second [10:08]")] {
            for id in ["a", "b"] {
                write(&pool, id, "", None).await.unwrap();
            }
            write(&pool, "a", first, Some("")).await.unwrap();
            write(&pool, "b", "Second [00:08]", None).await.unwrap();
            join(&mut *pool.acquire().await.unwrap(), "a", "b", 600.0).await.unwrap();
            write(&pool, "a", typed, Some(first)).await.unwrap();
            assert_eq!(read(&pool, "a").await.unwrap(), both);
            // The page still has only its own part
            write(&pool, "a", "New", Some(typed)).await.unwrap();
            assert_eq!(read(&pool, "a").await.unwrap(), "New\n\nSecond [10:08]");
        }
        // What has become longer in another way is not from a second part
        write(&pool, "a", "First and more", None).await.unwrap();
        write(&pool, "a", "Last", Some("First")).await.unwrap();
        assert_eq!(read(&pool, "a").await.unwrap(), "Last");
    }

    #[tokio::test]
    async fn the_times_of_the_added_part_go_on_where_it_begins() {
        let pool = database().await;
        write(&pool, "a", "- Budget [05:12]", None).await.unwrap();
        write(&pool, "b", "- Launch in May [00:04]\n  - Ask Anna [75:12]\n", None).await.unwrap();
        join(&mut *pool.acquire().await.unwrap(), "a", "b", 3599.5).await.unwrap();
        assert_eq!(read(&pool, "a").await.unwrap(), "- Budget [05:12]\n\n- Launch in May [60:03]\n  - Ask Anna [135:11]\n");
    }

    #[test]
    fn only_the_time_at_the_end_of_a_line_moves() {
        for (before, after) in [
            ("Budget [00:00]", "Budget [01:30]"),
            ("1. Ask [x] about [05:12] and [2027] [59:59]", "1. Ask [x] about [05:12] and [2027] [61:29]"),
            ("Plan [100:00]\n- [ ] Call Anna  [00:31]\n\n- [x] 😀 [00:32]", "Plan [101:30]\n- [ ] Call Anna  [02:01]\n\n- [x] 😀 [02:02]"),
            ("#tag [00:31]\n  -5 [00:32]\n- 7. [00:33]", "#tag [02:01]\n  -5 [02:02]\n- 7. [02:03]"),
        ] {
            assert_eq!(moved(before, 90.0, &[]), after);
        }
    }

    #[test]
    fn a_note_leads_to_the_same_line_also_if_the_added_part_does_not_begin_at_a_whole_second() {
        let lines: Vec<f64> = (0..200).map(|line| f64::from(line) * 4.3).collect();
        // As `lineBefore` of the page
        let line_of = |second: f64, offset: f64| lines.iter().rposition(|line| (line + offset).floor() <= second).unwrap_or(0);
        for offset in [600.0, 600.3, 600.5, 600.8] {
            for second in 0..800 {
                let note = moved(&format!("Budget {}", in_minutes(second)), offset, &lines);
                assert_eq!(line_of(times_of(note.trim_start_matches("Budget "))[0].into(), offset), line_of(second.into(), 0.0), "{second} {offset}");
            }
        }
    }

    #[test]
    fn notes_without_times_stay_as_they_are() {
        for notes in [
            "", "\n\n\n\n\n", " a\t\n", "*a* _b_ <b>c</b> \\ #tag $1 ${2}\n3. x\n1. x\r\n", "Anna\r\n\r\nBoris\r", "😀 \u{2028}x",
            // Not what the page writes: somebody has typed these
            "# Final score [21:15]", "  ### [05:12]", "- [05:12]", "  - [ ] [05:12]", "- [x]  [05:12]", "12. [05:12]", "Call [01234:00]", "Call [012:00]",
            "[05:12]", "  [05:12]", "Call[05:12]", "Call [5:12]", "Call [1:05:12]", "Call [05:60]", "Call [05:12] ", "Call [05:12].", "[05:12] Call", "Call (05:12)", "Call 05:12", "Call [05:12\n]",
        ] {
            assert_eq!(moved(notes, 90.0, &[]), notes, "{notes:?}");
        }
    }

    #[tokio::test]
    async fn the_model_learns_what_the_times_of_the_notes_are() {
        const TIMES: &str = "when the user began to write it";
        let pool = database().await;
        write(&pool, "a", "# At [14:30]\n- Budget [05:12]\n\n[10:00] Plan, split it [70:30]!\n  - Ask Boris [75:12]\n- Hello [00:00]", None).await.unwrap();
        let request = async |transcript: &str| add_to_request(&pool, "a", transcript.to_string(), String::new()).await;
        // Each has the time of the line that it leads to, in case that the model copies it. What the user has typed stays
        let (_, context) = request("[00:04] You: Hello\n[05:08] Anna: The budget stays.\n[05:13] Boris: Good.\n[75:12] Anna: Bye.").await;
        assert!(context.contains(TIMES) && context.ends_with("\n\n# At [14:30]\n- Budget [05:08]\n\n[10:00] Plan, split it [70:30]!\n  - Ask Boris [75:12]\n- Hello [00:04]"), "{context}");
        // An imported transcript has no times to which they could lead
        let (_, context) = request("Anna: The budget stays.").await;
        assert!(!context.contains(TIMES) && context.ends_with("\n\n# At [14:30]\n- Budget\n\n[10:00] Plan, split it [70:30]!\n  - Ask Boris\n- Hello"), "{context}");
        // The summary of a text has its times, so this one has none
        let (text, context) = request("").await;
        assert_eq!((text.as_str(), times_of(&text).len()), ("# At 14:30\n- Budget\n\n10:00 Plan, split it 70:30!\n  - Ask Boris\n- Hello", 0));
        assert!(context.contains("no transcript") && !context.contains(TIMES));
    }

    #[test]
    fn the_context_stays_as_it_is_without_notes() {
        assert_eq!(with_notes("A sales call", " \n"), "A sales call");
        assert!(with_notes("", "Anna").starts_with("Notes that") && with_notes("", "Anna").ends_with("\n\nAnna"));
        assert!(with_notes("A sales call", "Anna").starts_with("A sales call\n\nNotes that") && !with_notes("", "Anna").contains(" time "));
    }
}
