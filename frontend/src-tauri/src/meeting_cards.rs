//! What the list of meetings shows about each of them.

use crate::claude::meetings::{self, Period};
use crate::database::repositories::speaker::MeetingSpeaker;
use crate::meeting_program::{self, Program};
use crate::state::AppState;
use crate::summary::times::without_times;
use serde::Serialize;
use sqlx::SqliteConnection;
use std::collections::HashMap;
use tauri::State;

const EXCERPT_CHARS: usize = 220;

#[derive(Serialize)]
pub struct MeetingCard {
    id: String,
    title: String,
    /// RFC 3339 in local time, or `None` if the database has no readable date
    started: Option<String>,
    seconds: f64,
    speakers: Vec<MeetingSpeaker>,
    /// Beginning of the summary, or `None` if there is no summary
    excerpt: Option<String>,
    /// ID of the template of the summary
    template: Option<String>,
    /// Who was invited, as the calendar says
    attendees: Vec<String>,
    /// In which the call was held
    program: Option<Program>,
}

/// The first sentence or two of a summary, without headings, times and Markdown marks.
pub(crate) fn excerpt(markdown: &str) -> Option<String> {
    let line = markdown.lines().map(str::trim).find(|line| {
        let is_heading = line.starts_with('#') || (line.starts_with("**") && line.ends_with("**"));
        !is_heading && line.chars().any(char::is_alphanumeric) && !line.starts_with('|')
    })?;
    let text = without_times(line.trim_start_matches(['-', '*', '>', ' '])).replace("**", "").replace('`', "");
    if text.chars().count() <= EXCERPT_CHARS {
        return Some(text);
    }
    let start: String = text.chars().take(EXCERPT_CHARS).collect();
    let words = start.rsplit_once(' ').map_or(start.as_str(), |(words, _)| words);
    Some(format!("{}…", words.trim_end_matches([',', ';', ':', '-', '—'])))
}

/// Newest first.
async fn cards(connection: &mut SqliteConnection) -> anyhow::Result<Vec<MeetingCard>> {
    // Summaries from before the template was remembered may have it in their cache
    let summaries: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT meeting_id, json_extract(result, '$.markdown'),
                COALESCE(CASE WHEN json_valid(metadata) THEN json_extract(metadata, '$.template_id') END, json_extract(result, '$.english_cache.source.template_id'))
         FROM summary_processes WHERE json_valid(result)",
    )
    .fetch_all(&mut *connection)
    .await?;
    let mut templates: HashMap<String, String> = summaries.iter().filter_map(|(id, _, template)| Some((id.clone(), template.clone()?))).collect();
    let mut excerpts: HashMap<String, String> = summaries
        .into_iter()
        .filter_map(|(id, markdown, _)| Some((id, excerpt(&markdown?)?)))
        .collect();
    let mut attendees = crate::meeting_events::all_attendees(&mut *connection).await?;
    let mut programs = meeting_program::all(&mut *connection).await?;
    let meetings = meetings::list(connection, Period::default()).await?;
    Ok(meetings
        .into_iter()
        .map(|meeting| MeetingCard {
            started: meeting.started.map(|time| time.to_rfc3339()),
            excerpt: excerpts.remove(&meeting.id),
            template: templates.remove(&meeting.id),
            attendees: attendees.remove(&meeting.id).unwrap_or_default(),
            program: programs.remove(&meeting.id),
            seconds: meeting.seconds,
            speakers: meeting.speakers,
            title: meeting.title,
            id: meeting.id,
        })
        .collect())
}

#[tauri::command]
pub async fn get_meeting_cards(state: State<'_, AppState>) -> Result<Vec<MeetingCard>, String> {
    let mut connection = state.db_manager.pool().acquire().await.map_err(|e| e.to_string())?;
    cards(&mut connection).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::meetings::tests::sample;
    use sqlx::ConnectOptions;

    #[test]
    fn an_excerpt_is_the_first_text_of_the_summary() {
        assert_eq!(excerpt("**Резюме**\n\nКоманда **решила** перенести релиз.\n\nЕщё").unwrap(), "Команда решила перенести релиз.");
        assert_eq!(excerpt("# Title\n## Decisions\n- Ship on `Thursday`").unwrap(), "Ship on Thursday");
        assert_eq!(excerpt("## Done\n- Anna has sent the draft [75:12]").unwrap(), "Anna has sent the draft");
        assert_eq!(excerpt("# Title\n\n| a | b |\n---\n"), None);
        let long = excerpt(&"слово ".repeat(100)).unwrap();
        assert!(long.ends_with("слово…") && long.chars().count() <= EXCERPT_CHARS + 1);
    }

    #[tokio::test]
    async fn cards_are_newest_first_and_work_without_a_summary() {
        let directory = sample().await;
        let mut db = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(directory.path().join("meeting_minutes.sqlite"))
            .connect()
            .await
            .unwrap();
        sqlx::query("INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result) VALUES ('old', 'completed', '', '', ?), ('new', 'failed', '', '', 'broken')")
            .bind(r##"{"markdown":"**Итоги**\n\nРелиз в понедельник.","english_cache":{"source":{"template_id":"retrospective"}}}"##).execute(&mut db).await.unwrap();
        sqlx::query("INSERT INTO meeting_events VALUES ('old', 'Release', '[\"Anna\"]')").execute(&mut db).await.unwrap();
        let cards = cards(&mut db).await.unwrap();
        assert_eq!((cards[0].attendees.len(), cards[1].attendees.join(",").as_str()), (0, "Anna"));
        assert_eq!((&cards[0].program, cards[1].program.as_ref().map(|program| program.name.as_str())), (&None, Some("Zoom")));
        assert_eq!(cards.iter().map(|card| card.id.as_str()).collect::<Vec<_>>(), ["new", "old"]);
        assert_eq!(cards[0].excerpt, None);
        assert_eq!(cards[1].excerpt.as_deref(), Some("Релиз в понедельник."));
        assert_eq!((cards[0].template.as_deref(), cards[1].template.as_deref()), (None, Some("retrospective")));
        sqlx::query("UPDATE summary_processes SET metadata = json_object('template_id', 'daily_standup')").execute(&mut db).await.unwrap();
        assert_eq!(super::cards(&mut db).await.unwrap()[1].template.as_deref(), Some("daily_standup"));
        assert_eq!(cards[1].speakers.len(), 2);
        assert!(cards[1].started.as_deref().unwrap().starts_with("2026-11-02T") && cards[1].seconds > 3600.0);
    }
}
