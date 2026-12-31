//! Samples of the voices of people, and what is said about whose voice a speaker of a meeting has.
//!
//! The clips of the samples are files. So whatever takes samples away gives their IDs, for `voices::erased` after the
//! commit.

use crate::claude::meetings::parse_time;
use crate::voices::fingerprint::Fingerprint;
use crate::voices::Gone;
use serde::Serialize;
use sqlx::sqlite::SqliteRow;
use sqlx::{FromRow, Row, SqliteConnection, SqliteExecutor, SqlitePool};
use std::collections::BTreeSet;

/// Of one person. The pages have it too, in lib/voices.ts
const MOST_SAMPLES: i64 = 10;

/// In the order of the rows: SQLite would copy all fingerprints to sort them by anything else, and without the setting in
/// `DatabaseManager::new` into a file in the temporary folder, where nothing overwrites them.
const ALL: &str = "SELECT id, person_id, fingerprint, seconds FROM voices WHERE model = ? ORDER BY rowid";

/// Without `Debug`, because it has a fingerprint
pub struct NewVoice<'a> {
    /// From `voices::files::new_id`. The clip has this name, and is saved before the row.
    pub id: &'a str,
    pub person_id: &'a str,
    pub meeting_id: &'a str,
    pub fingerprint: &'a Fingerprint,
    /// What has made the fingerprint, see `voices::fingerprint::model`
    pub model: &'a str,
}

/// A sample of a voice as the user sees it
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sample {
    pub id: String,
    /// `None` after the meeting was deleted
    pub meeting_id: Option<String>,
    /// As the meeting is called now, or was called when it was deleted
    pub title: String,
    /// When the meeting began: RFC 3339 in local time, or `None` if the database has no readable date
    pub date: Option<String>,
    /// Of the speech that the sample was made from
    pub seconds: f64,
}

/// Whose voice a sample is
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KnownVoice {
    pub id: String,
    pub person_id: String,
    /// `None` after the meeting was deleted
    pub meeting_id: Option<String>,
    /// Of the speech that the sample was made from
    pub seconds: f64,
}

/// What cannot be read of a sample is left empty. Without an ID nobody could do anything with it.
fn sample_in(row: &SqliteRow) -> Option<Sample> {
    let date: String = row.try_get("date").unwrap_or_default();
    Some(Sample {
        id: id_in(row)?,
        meeting_id: row.try_get("meeting_id").unwrap_or_default(),
        title: row.try_get("title").unwrap_or_default(),
        date: parse_time(&date).map(|time| time.to_rfc3339()),
        seconds: row.try_get("seconds").unwrap_or_default(),
    })
}

fn id_in(row: &SqliteRow) -> Option<String> {
    let id = row.try_get("id").ok();
    if id.is_none() {
        log::warn!("The sample in row {} has no ID that can be read", row.try_get::<i64, _>("number").unwrap_or_default());
    }
    id
}

pub struct VoicesRepository;

impl VoicesRepository {
    /// Takes the place of older samples of this person from this meeting, and of the oldest one if there are too many.
    /// `RowNotFound` if the person or the meeting is gone: then nothing has changed.
    pub async fn add(connection: &mut SqliteConnection, voice: &NewVoice<'_>) -> Result<Gone, sqlx::Error> {
        let added = sqlx::query(
            "INSERT INTO voices (id, person_id, fingerprint, model, seconds, meeting_id, meeting_title, meeting_date, created_at)
             SELECT ?, p.id, ?, ?, ?, m.id, m.title, m.created_at, ? FROM people p JOIN meetings m WHERE p.id = ? AND m.id = ?",
        )
        .bind(voice.id)
        .bind(voice.fingerprint.to_bytes())
        .bind(voice.model)
        .bind(voice.fingerprint.seconds)
        .bind(chrono::Utc::now())
        .bind(voice.person_id)
        .bind(voice.meeting_id)
        .execute(&mut *connection)
        .await?;
        if added.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }
        let replaced = sqlx::query_scalar("DELETE FROM voices WHERE meeting_id = ? AND person_id = ? AND id <> ? RETURNING id")
            .bind(voice.meeting_id)
            .bind(voice.person_id)
            .bind(voice.id)
            .fetch_all(&mut *connection)
            .await?;
        let mut gone = Gone(replaced);
        gone.extend(Self::drop_oldest(connection, voice.person_id, Some(voice.id)).await?);
        Ok(gone)
    }

    /// Those that are too many for one person. Never the `new` one: the others can have dates in the future, from a time when
    /// the clock of the computer was wrong.
    async fn drop_oldest(connection: &mut SqliteConnection, person_id: &str, new: Option<&str>) -> Result<Gone, sqlx::Error> {
        sqlx::query_scalar(
            "DELETE FROM voices WHERE id IN (
                 SELECT id FROM voices WHERE person_id = ? ORDER BY id IS ? DESC, created_at DESC, rowid DESC LIMIT -1 OFFSET ?)
             RETURNING id",
        )
        .bind(person_id)
        .bind(new)
        .bind(MOST_SAMPLES)
        .fetch_all(connection)
        .await
        .map(Gone)
    }

    /// The best one first: that of the most speech, and of equal ones the newest. A damaged one is there too, so that the user
    /// can delete it.
    pub async fn of_person(pool: &SqlitePool, person_id: &str) -> Result<Vec<Sample>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT v.rowid AS number, v.id, v.meeting_id, COALESCE(m.title, v.meeting_title) AS title, COALESCE(m.created_at, v.meeting_date) AS date, v.seconds
             FROM voices v
             LEFT JOIN meetings m ON m.id = v.meeting_id
             WHERE v.person_id = ?
             ORDER BY v.created_at DESC, v.rowid DESC",
        )
        .bind(person_id)
        .fetch_all(pool)
        .await?;
        let mut samples: Vec<Sample> = rows.iter().filter_map(sample_in).collect();
        // Not in SQLite, where damaged seconds would come first
        samples.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
        Ok(samples)
    }

    /// The samples of everybody, of each person in the order of `of_person`
    pub async fn list(pool: &SqlitePool) -> Result<Vec<KnownVoice>, sqlx::Error> {
        let rows = sqlx::query("SELECT rowid AS number, id, person_id, meeting_id, seconds FROM voices ORDER BY created_at DESC, rowid DESC").fetch_all(pool).await?;
        let voice_in = |row: &SqliteRow| {
            Some(KnownVoice {
                id: id_in(row)?,
                person_id: row.try_get("person_id").unwrap_or_default(),
                meeting_id: row.try_get("meeting_id").unwrap_or_default(),
                seconds: row.try_get("seconds").unwrap_or_default(),
            })
        };
        let mut voices: Vec<KnownVoice> = rows.iter().filter_map(voice_in).collect();
        voices.sort_by(|a, b| a.person_id.cmp(&b.person_id).then(b.seconds.total_cmp(&a.seconds)));
        Ok(voices)
    }

    /// The person and the fingerprint of every sample that this model has made, those of one person together. One that
    /// cannot be read is left out.
    pub async fn all(connection: &mut SqliteConnection, model: &str) -> Result<Vec<(String, Fingerprint)>, sqlx::Error> {
        let rows = sqlx::query(ALL).bind(model).fetch_all(connection).await?;
        let read = |row: &SqliteRow| anyhow::Ok((row.try_get("person_id")?, Fingerprint::from_bytes(row.try_get("fingerprint")?, row.try_get("seconds")?)?));
        let mut samples: Vec<(String, Fingerprint)> = Vec::new();
        for row in &rows {
            match read(row) {
                Ok(sample) => samples.push(sample),
                Err(_) => log::warn!("The sample {} cannot be read", row.try_get::<String, _>("id").unwrap_or_default()),
            }
        }
        samples.sort_by(|(a, _), (b, _)| a.cmp(b));
        Ok(samples)
    }

    /// Their fingerprints cannot be compared with those of this model. They can be made anew from the clips.
    pub async fn of_other_models(connection: &mut SqliteConnection, model: &str) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar("SELECT id FROM voices WHERE model <> ? ORDER BY rowid").bind(model).fetch_all(connection).await
    }

    /// Does nothing if the sample is gone.
    pub async fn replace_fingerprint(connection: &mut SqliteConnection, id: &str, fingerprint: &Fingerprint, model: &str) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE voices SET fingerprint = ?, seconds = ?, model = ? WHERE id = ?")
            .bind(fingerprint.to_bytes())
            .bind(fingerprint.seconds)
            .bind(model)
            .bind(id)
            .execute(connection)
            .await?;
        Ok(())
    }

    pub async fn any(executor: impl SqliteExecutor<'_>) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM voices)").fetch_one(executor).await
    }

    pub async fn ids(pool: &SqlitePool) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar("SELECT id FROM voices").fetch_all(pool).await
    }

    /// The user has said that a speaker of this meeting is not this person. The sample from there was made of all speakers
    /// who had this name, so it goes also if another one still has it.
    pub async fn lost(connection: &mut SqliteConnection, meeting_id: &str, person_id: &str) -> Result<Gone, sqlx::Error> {
        let gone = sqlx::query_scalar("DELETE FROM voices WHERE meeting_id = ? AND person_id = ? RETURNING id")
            .bind(meeting_id)
            .bind(person_id)
            .fetch_all(&mut *connection)
            .await?;
        if !gone.is_empty() {
            AnswersRepository::drop_questions_without_sample(connection).await?;
        }
        Ok(Gone(gone))
    }

    pub async fn delete(pool: &SqlitePool, id: &str) -> Result<Gone, sqlx::Error> {
        let mut transaction = pool.begin().await?;
        let gone = sqlx::query_scalar("DELETE FROM voices WHERE id = ? RETURNING id").bind(id).fetch_all(&mut *transaction).await?;
        AnswersRepository::drop_questions_without_sample(&mut transaction).await?;
        transaction.commit().await?;
        Ok(Gone(gone))
    }

    pub async fn delete_all(pool: &SqlitePool) -> Result<Gone, sqlx::Error> {
        let mut transaction = pool.begin().await?;
        let gone = sqlx::query_scalar("DELETE FROM voices RETURNING id").fetch_all(&mut *transaction).await?;
        AnswersRepository::drop_questions_without_sample(&mut transaction).await?;
        transaction.commit().await?;
        Ok(Gone(gone))
    }

    /// Before the person is deleted: the database would drop the rows by itself, and nobody would know the clips.
    pub async fn delete_of_person(connection: &mut SqliteConnection, person_id: &str) -> Result<Gone, sqlx::Error> {
        sqlx::query_scalar("DELETE FROM voices WHERE person_id = ? RETURNING id").bind(person_id).fetch_all(connection).await.map(Gone)
    }

    /// Both people are `into` from now on. Before `from` is deleted.
    pub async fn join_people(connection: &mut SqliteConnection, from: &str, into: &str) -> Result<Gone, sqlx::Error> {
        sqlx::query("UPDATE voices SET person_id = ? WHERE person_id = ?").bind(into).bind(from).execute(&mut *connection).await?;
        Self::drop_oldest(connection, into, None).await
    }

    /// When a meeting was continued. Two samples of a person from both parts stay two.
    pub async fn move_to_meeting(connection: &mut SqliteConnection, added: &str, meeting_id: &str) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE voices SET meeting_id = ? WHERE meeting_id = ?").bind(meeting_id).bind(added).execute(connection).await?;
        Ok(())
    }

    /// Before the meeting is deleted: its samples stay, and the user still sees where they are from.
    pub async fn keep_title(connection: &mut SqliteConnection, meeting_id: &str) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE voices SET meeting_title = m.title, meeting_date = m.created_at FROM meetings m WHERE m.id = voices.meeting_id AND m.id = ?")
            .bind(meeting_id)
            .execute(connection)
            .await?;
        Ok(())
    }
}

/// What is said about whether a speaker is a person
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(rename_all = "lowercase")]
pub enum State {
    /// Tandem has given the name, and the user has not said anything about it. It counts only while the speaker is this
    /// person in `meeting_speakers`.
    Named,
    /// Tandem asks
    Ask,
    /// The user has said no
    Refused,
}

#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Answer {
    pub speaker_key: String,
    pub person_id: String,
    pub state: State,
    /// The name stands in place of "You"
    pub is_user: bool,
}

/// Of these rows with a state all that can be read. A later version of Tandem can know more states than this one, and nobody
/// should lose a text or a name because of that.
fn known<T: for<'r> FromRow<'r, SqliteRow>>(rows: Vec<SqliteRow>) -> Vec<T> {
    let read = |row: &SqliteRow| T::from_row(row).inspect_err(|e| log::warn!("What is said about a voice cannot be read: {}", e)).ok();
    rows.iter().filter_map(read).collect()
}

/// The same for the page of a meeting
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum Shown {
    Named,
    Ask,
    /// A question while another speaker of the meeting is this person already
    Also,
    /// Not for the eyes of the user. With this the page knows whom `find_or_add_near` takes for a name, so that it can warn
    /// before two speakers become one.
    Refused,
}

/// What the page of a meeting shows about the voice of a speaker
#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct VoiceAnswer {
    pub speaker_key: String,
    pub person_id: String,
    /// Of this person, as it is now
    pub name: String,
    pub state: Shown,
    /// The name stands in place of "You"
    pub is_user: bool,
}

/// At the end of an INSERT: of two answers about one speaker and person one stays, a name before a refusal before a question.
const STRONGER_STAYS: &str = "ON CONFLICT (meeting_id, speaker_key, person_id) DO UPDATE SET state = excluded.state, is_user = MAX(is_user, excluded.is_user)
    WHERE (excluded.state = 'named') * 2 + (excluded.state = 'refused') >= (state = 'named') * 2 + (state = 'refused')";

/// Whether a row `a` of `voice_answers` says of a row `s` of `meeting_speakers` that Tandem has given this name, and that the
/// user has not said anything about it
macro_rules! is_mark {
    () => {
        "a.meeting_id = s.meeting_id AND a.speaker_key = s.speaker_key AND a.person_id = s.person_id AND a.state = 'named'"
    };
}
pub(super) const IS_MARK: &str = is_mark!();

/// For a row `s` of `meeting_speakers`: there is such a mark
pub(super) const IS_GUESS: &str = concat!("EXISTS (SELECT 1 FROM voice_answers a WHERE ", is_mark!(), ")");

/// Questions, refusals and the marks at names that Tandem has given. If the user has given a name, there is none about this
/// speaker and person, and there is no question about a speaker with a name. All that changes names or keys has to change
/// these in the same transaction.
pub struct AnswersRepository;

impl AnswersRepository {
    pub async fn add(connection: &mut SqliteConnection, meeting_id: &str, answer: &Answer) -> Result<(), sqlx::Error> {
        sqlx::query(&format!("INSERT INTO voice_answers (meeting_id, speaker_key, person_id, state, is_user) VALUES (?, ?, ?, ?, ?) {STRONGER_STAYS}"))
            .bind(meeting_id)
            .bind(&answer.speaker_key)
            .bind(&answer.person_id)
            .bind(answer.state)
            .bind(answer.is_user)
            .execute(connection)
            .await?;
        Ok(())
    }

    /// Takes all of a meeting out of the database
    pub async fn take_all(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Vec<Answer>, sqlx::Error> {
        sqlx::query("DELETE FROM voice_answers WHERE meeting_id = ? RETURNING speaker_key, person_id, state, is_user").bind(meeting_id).fetch_all(connection).await.map(known)
    }

    /// What the user can answer in a meeting: names of Tandem that a speaker still has, and questions about speakers who have
    /// no name. And whom the user has refused, which is only for the order of people with one name, see `Shown::Refused`.
    pub async fn of_meeting(executor: impl SqliteExecutor<'_>, meeting_id: &str) -> Result<Vec<VoiceAnswer>, sqlx::Error> {
        sqlx::query_as(
            "SELECT a.speaker_key, a.person_id, p.name, iif(a.state = 'ask' AND EXISTS (
                 SELECT 1 FROM meeting_speakers o JOIN transcripts t ON t.meeting_id = o.meeting_id AND t.speaker = o.speaker_key
                 WHERE o.meeting_id = a.meeting_id AND o.person_id = a.person_id AND o.speaker_key <> a.speaker_key), 'also', a.state) AS state, a.is_user
             FROM voice_answers a
             JOIN people p ON p.id = a.person_id
             LEFT JOIN meeting_speakers s ON s.meeting_id = a.meeting_id AND s.speaker_key = a.speaker_key
             WHERE a.meeting_id = ?
             AND (a.state = 'named' AND s.person_id = a.person_id OR a.state = 'ask' AND s.speaker_key IS NULL OR a.state = 'refused')
             AND EXISTS (SELECT 1 FROM transcripts t WHERE t.meeting_id = a.meeting_id AND t.speaker = a.speaker_key)
             ORDER BY a.speaker_key, a.person_id",
        )
        .bind(meeting_id)
        .fetch_all(executor)
        .await
    }

    /// What is said about the voice of one speaker, and about whom
    pub async fn about(connection: &mut SqliteConnection, meeting_id: &str, key: &str) -> Result<Vec<(String, State)>, sqlx::Error> {
        sqlx::query("SELECT person_id, state FROM voice_answers WHERE meeting_id = ? AND speaker_key = ?").bind(meeting_id).bind(key).fetch_all(connection).await.map(known)
    }

    /// The speakers and the people who they are not, as the user has said
    pub async fn refused(connection: &mut SqliteConnection, meeting_id: &str) -> Result<BTreeSet<(String, String)>, sqlx::Error> {
        let refused: Vec<(String, String)> =
            sqlx::query_as("SELECT speaker_key, person_id FROM voice_answers WHERE meeting_id = ? AND state = 'refused'").bind(meeting_id).fetch_all(connection).await?;
        Ok(refused.into_iter().collect())
    }

    /// The user changes the name of this speaker, so it is not one of Tandem any more. Gives the person whose name it was, and
    /// whether it stood in place of "You".
    pub async fn take_mark(connection: &mut SqliteConnection, meeting_id: &str, key: &str) -> Result<Vec<(String, bool)>, sqlx::Error> {
        sqlx::query_as("DELETE FROM voice_answers WHERE meeting_id = ? AND speaker_key = ? AND state = 'named' RETURNING person_id, is_user")
            .bind(meeting_id)
            .bind(key)
            .fetch_all(connection)
            .await
    }

    /// The user has given a name to the speaker, with this person or without one. There is nothing left to ask, to refuse or
    /// to mark about this person, and the answer to a question about somebody else is no.
    pub async fn settle(connection: &mut SqliteConnection, meeting_id: &str, key: &str, person_id: Option<&str>) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM voice_answers WHERE meeting_id = ? AND speaker_key = ? AND person_id = ?")
            .bind(meeting_id)
            .bind(key)
            .bind(person_id)
            .execute(&mut *connection)
            .await?;
        sqlx::query("UPDATE voice_answers SET state = 'refused' WHERE meeting_id = ? AND speaker_key = ? AND state = 'ask'")
            .bind(meeting_id)
            .bind(key)
            .execute(connection)
            .await?;
        Ok(())
    }

    /// The speaker has a name of Tandem now, and nobody would see a question.
    pub async fn drop_questions(connection: &mut SqliteConnection, meeting_id: &str, key: &str) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM voice_answers WHERE meeting_id = ? AND speaker_key = ? AND state = 'ask'").bind(meeting_id).bind(key).execute(connection).await?;
        Ok(())
    }

    /// The user has said that the speaker is not this person.
    pub async fn refuse(connection: &mut SqliteConnection, meeting_id: &str, key: &str, person_id: &str) -> Result<(), sqlx::Error> {
        Self::add(connection, meeting_id, &Answer { speaker_key: key.to_string(), person_id: person_id.to_string(), state: State::Refused, is_user: false }).await
    }

    /// Whether the speaker is this person. Only if there still is a sample of the voice, see `drop_questions_without_sample`.
    pub async fn ask(connection: &mut SqliteConnection, meeting_id: &str, key: &str, person_id: &str) -> Result<(), sqlx::Error> {
        Self::add(connection, meeting_id, &Answer { speaker_key: key.to_string(), person_id: person_id.to_string(), state: State::Ask, is_user: false }).await?;
        Self::drop_questions_without_sample(connection).await
    }

    /// Two speakers are `into` from now on. After the names: a mark goes on only with its name, and a question was about the
    /// voice of `from` alone.
    pub async fn join_speakers(connection: &mut SqliteConnection, meeting_id: &str, from: &str, into: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "DELETE FROM voice_answers WHERE meeting_id = ?1 AND speaker_key = ?2 AND (state = 'ask' OR state = 'named'
             AND person_id IS NOT (SELECT person_id FROM meeting_speakers WHERE meeting_id = ?1 AND speaker_key = ?3))",
        )
        .bind(meeting_id)
        .bind(from)
        .bind(into)
        .execute(&mut *connection)
        .await?;
        sqlx::query(&format!(
            "INSERT INTO voice_answers (meeting_id, speaker_key, person_id, state, is_user)
             SELECT meeting_id, ?, person_id, state, is_user FROM voice_answers WHERE meeting_id = ? AND speaker_key = ? {STRONGER_STAYS}"
        ))
        .bind(into)
        .bind(meeting_id)
        .bind(from)
        .execute(&mut *connection)
        .await?;
        sqlx::query("DELETE FROM voice_answers WHERE meeting_id = ? AND speaker_key = ?").bind(meeting_id).bind(from).execute(connection).await?;
        Ok(())
    }

    /// Both people are `into` from now on. Before the names: they say who has got one of these people from the user. What is
    /// left of `from` goes with the person.
    pub async fn join_people(connection: &mut SqliteConnection, from: &str, into: &str) -> Result<(), sqlx::Error> {
        sqlx::query(&format!(
            "DELETE FROM voice_answers WHERE person_id IN (?1, ?2) AND (meeting_id, speaker_key) IN (
                 SELECT s.meeting_id, s.speaker_key FROM meeting_speakers s WHERE s.person_id IN (?1, ?2) AND NOT {IS_GUESS})",
        ))
        .bind(from)
        .bind(into)
        .execute(&mut *connection)
        .await?;
        sqlx::query(&format!(
            "INSERT INTO voice_answers (meeting_id, speaker_key, person_id, state, is_user)
             SELECT meeting_id, speaker_key, ?, state, is_user FROM voice_answers WHERE person_id = ? {STRONGER_STAYS}"
        ))
        .bind(into)
        .bind(from)
        .execute(connection)
        .await?;
        Ok(())
    }

    /// When a meeting was continued: a speaker of the added part has this key in the whole meeting.
    pub async fn move_to_meeting(connection: &mut SqliteConnection, added: &str, key: &str, meeting_id: &str, new_key: &str) -> Result<(), sqlx::Error> {
        sqlx::query("UPDATE voice_answers SET meeting_id = ?, speaker_key = ? WHERE meeting_id = ? AND speaker_key = ?")
            .bind(meeting_id)
            .bind(new_key)
            .bind(added)
            .bind(key)
            .execute(connection)
            .await?;
        Ok(())
    }

    /// After samples were deleted: a question about somebody without one compares with nothing any more. What the user has
    /// refused stays, and so do the names.
    async fn drop_questions_without_sample(connection: &mut SqliteConnection) -> Result<(), sqlx::Error> {
        sqlx::query("DELETE FROM voice_answers WHERE state = 'ask' AND person_id NOT IN (SELECT person_id FROM voices)").execute(connection).await?;
        Ok(())
    }

    /// Those about speakers who have no line any more
    pub async fn drop_unused(connection: &mut SqliteConnection, meeting_id: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "DELETE FROM voice_answers WHERE meeting_id = ?1
             AND speaker_key NOT IN (SELECT speaker FROM transcripts WHERE meeting_id = ?1 AND speaker IS NOT NULL)",
        )
        .bind(meeting_id)
        .execute(connection)
        .await?;
        Ok(())
    }
}

/// What tests of several modules need
#[cfg(test)]
pub(crate) mod made_up {
    use super::*;
    use crate::database::repositories::speaker::{Reply, Seen, SpeakersRepository, Who};
    use crate::voices::fingerprint::{model, NUMBERS};

    /// The ID of some line of a meeting, as the page of the meeting sends it
    async fn line_of(pool: &SqlitePool, meeting: &str) -> String {
        sqlx::query_scalar("SELECT id FROM transcripts WHERE meeting_id = ? LIMIT 1").bind(meeting).fetch_one(pool).await.unwrap()
    }

    /// The user, who sees the text of now, says who a speaker is.
    pub async fn say_who(pool: &SqlitePool, meeting: &str, key: &str, who: &Who) -> sqlx::Result<Gone> {
        let seen = Seen { meeting_id: meeting, line_id: &line_of(pool, meeting).await };
        SpeakersRepository::name(pool, seen, key, who).await.map(|gone| gone.expect("the text is still there"))
    }

    pub async fn put_together(pool: &SqlitePool, meeting: &str, from: &str, into: &str) -> sqlx::Result<Gone> {
        let seen = Seen { meeting_id: meeting, line_id: &line_of(pool, meeting).await };
        SpeakersRepository::merge(pool, seen, from, into).await.map(|gone| gone.expect("the text is still there"))
    }

    pub async fn answer(pool: &SqlitePool, meeting: &str, key: &str, person: &str, reply: Reply) -> sqlx::Result<Option<Gone>> {
        let seen = Seen { meeting_id: meeting, line_id: &line_of(pool, meeting).await };
        SpeakersRepository::answer(pool, seen, key, person, reply).await
    }

    /// So much like each of the first voices. Each of these has one number for itself, and the last one is for the rest.
    pub fn like(likeness: &[f32]) -> Fingerprint {
        let mut numbers = likeness.to_vec();
        numbers.resize(NUMBERS, 0.0);
        numbers[NUMBERS - 1] = (1.0 - likeness.iter().map(|x| x * x).sum::<f32>()).max(0.0).sqrt();
        Fingerprint { numbers, seconds: 20.0 }
    }

    /// The first voice is 0
    pub fn one(voice: usize) -> Fingerprint {
        let mut likeness = vec![0.0; voice + 1];
        likeness[voice] = 1.0;
        like(&likeness)
    }

    /// A sample that can be compared now
    pub async fn add_voice(pool: &SqlitePool, id: &str, person_id: &str, meeting_id: &str, fingerprint: &Fingerprint) {
        let _ = VoicesRepository::add(&mut *pool.acquire().await.unwrap(), &NewVoice { id, person_id, meeting_id, fingerprint, model: &model() }).await.unwrap();
    }

    pub async fn add_meeting(pool: &SqlitePool, id: &str) {
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?1, 'About ' || ?1, '2026-12-20T09:00:00+00:00', '')").bind(id).execute(pool).await.unwrap();
    }

    /// The IDs are the names in small letters
    pub async fn add_people(pool: &SqlitePool, ids: &[&str]) {
        for id in ids {
            sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES (?1, upper(substr(?1, 1, 1)) || substr(?1, 2), '', '')").bind(id).execute(pool).await.unwrap();
        }
    }

    /// Speakers and who they are, without anything else
    pub async fn add_names(pool: &SqlitePool, meeting: &str, names: &[(&str, &str)]) {
        for (key, person) in names {
            sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id) SELECT ?, ?, name, id FROM people WHERE id = ?")
                .bind(meeting).bind(key).bind(person).execute(pool).await.unwrap();
        }
    }

    /// Saved on this day of December
    pub async fn add_sample(pool: &SqlitePool, id: &str, person: &str, meeting: &str, day: u32) {
        let voice = Fingerprint { numbers: vec![0.5; NUMBERS], seconds: 20.0 };
        sqlx::query("INSERT INTO voices (id, person_id, fingerprint, model, seconds, meeting_id, meeting_title, meeting_date, created_at) VALUES (?, ?, ?, 'made-up', ?, ?, 'Old', '', ?)")
            .bind(id).bind(person).bind(voice.to_bytes()).bind(voice.seconds).bind(meeting).bind(format!("2026-12-{day:02}T12:00:00+00:00")).execute(pool).await.unwrap();
    }

    /// Those that there are, as "person: ID"
    pub async fn samples(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_scalar("SELECT person_id || ': ' || id FROM voices ORDER BY 1").fetch_all(pool).await.unwrap()
    }

    /// Written as `answers` gives them: "m spk_0 named anna", and "user" at the end if it stands in place of "You"
    pub async fn add_answers(pool: &SqlitePool, answers: &[&str]) {
        for answer in answers {
            let words: Vec<&str> = answer.split(' ').collect();
            sqlx::query("INSERT INTO voice_answers (meeting_id, speaker_key, state, person_id, is_user) VALUES (?, ?, ?, ?, ?)")
                .bind(words[0]).bind(words[1]).bind(words[2]).bind(words[3]).bind(words.get(4) == Some(&"user")).execute(pool).await.unwrap();
        }
    }

    pub async fn answers(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_scalar("SELECT meeting_id || ' ' || speaker_key || ' ' || state || ' ' || person_id || iif(is_user, ' user', '') FROM voice_answers ORDER BY 1")
            .fetch_all(pool).await.unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::made_up::*;
    use super::*;
    use crate::database::manager::MIGRATIONS;
    use crate::database::repositories::person::PeopleRepository;
    use crate::database::repositories::speaker::{Reply, SpeakersRepository, Who};
    use crate::voices::fingerprint::NUMBERS;
    use crate::voices::promise;
    use sqlx::migrate::Migrator;

    async fn empty() -> SqlitePool {
        sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap()
    }

    /// With Anna and Boris, and the meetings `m` and `n`
    async fn database() -> SqlitePool {
        let pool = empty().await;
        MIGRATIONS.run(&pool).await.unwrap();
        add_people(&pool, &["anna", "boris"]).await;
        add_meeting(&pool, "m").await;
        add_meeting(&pool, "n").await;
        pool
    }

    /// With these numbers at the beginning
    fn voice(numbers: &[f32], seconds: f64) -> Fingerprint {
        let mut numbers = numbers.to_vec();
        numbers.resize(NUMBERS, 0.0);
        Fingerprint { numbers, seconds }
    }

    /// The person, the first two numbers and the seconds of each
    fn heard(all: &[(String, Fingerprint)]) -> Vec<(&str, &[f32], f64)> {
        all.iter().map(|(person, voice)| (person.as_str(), &voice.numbers[..2], voice.seconds)).collect()
    }

    async fn add(pool: &SqlitePool, id: &str, person: &str, meeting: &str, seconds: f64) -> Result<Gone, sqlx::Error> {
        let new = NewVoice { id, person_id: person, meeting_id: meeting, fingerprint: &voice(&[0.6, 0.8], seconds), model: "made-up" };
        VoicesRepository::add(&mut *pool.acquire().await.unwrap(), &new).await
    }

    fn gone(ids: &[&str]) -> Gone {
        Gone(ids.iter().map(|id| id.to_string()).collect())
    }

    #[tokio::test]
    async fn a_new_sample_takes_the_place_of_those_of_the_same_meeting() {
        let pool = database().await;
        // As after a meeting was continued in which Anna was in both parts
        for (id, person, meeting) in [("a", "anna", "m"), ("b", "anna", "m"), ("c", "anna", "n"), ("d", "boris", "m")] {
            add_sample(&pool, id, person, meeting, 1).await;
        }
        let mut replaced = add(&pool, "new", "anna", "m", 20.0).await.unwrap();
        replaced.0.sort();
        assert_eq!(replaced, gone(&["a", "b"]));
        assert_eq!(samples(&pool).await, ["anna: c", "anna: new", "boris: d"]);
    }

    #[tokio::test]
    async fn the_oldest_sample_goes_if_there_are_too_many() {
        let pool = database().await;
        // The oldest sample is not that of the oldest meeting, and not the first row
        for day in 1..=10 {
            let meeting = format!("m{day}");
            add_meeting(&pool, &meeting).await;
            add_sample(&pool, &format!("s{day:02}"), "anna", &meeting, if day == 4 { 1 } else { day + 10 }).await;
            add_sample(&pool, &format!("other{day:02}"), "boris", &meeting, 1).await;
        }
        assert_eq!(add(&pool, "new", "anna", "m", 20.0).await.unwrap(), gone(&["s04"]));
        assert_eq!(add(&pool, "newer", "anna", "n", 20.0).await.unwrap(), gone(&["s01"]));
        // One that is replaced makes room
        assert_eq!(add(&pool, "newest", "anna", "n", 20.0).await.unwrap(), gone(&["newer"]));
        assert_eq!(samples(&pool).await.iter().filter(|sample| sample.starts_with("anna")).count(), 10);
        assert_eq!(samples(&pool).await.len(), 20);
    }

    #[tokio::test]
    async fn a_new_sample_stays_also_if_the_others_are_from_the_future() {
        let pool = database().await;
        for day in 1..=10 {
            let meeting = format!("m{day}");
            add_meeting(&pool, &meeting).await;
            add_sample(&pool, &format!("s{day:02}"), "anna", &meeting, day).await;
        }
        // The clock of the computer was wrong then
        sqlx::query("UPDATE voices SET created_at = replace(created_at, '2026', '2199')").execute(&pool).await.unwrap();
        assert_eq!(add(&pool, "new", "anna", "m", 20.0).await.unwrap(), gone(&["s01"]));
        assert!(samples(&pool).await.contains(&"anna: new".to_string()));
    }

    #[tokio::test]
    async fn nothing_is_saved_for_a_person_or_a_meeting_that_is_gone() {
        let pool = database().await;
        add_sample(&pool, "a", "anna", "m", 1).await;
        for (person, meeting) in [("gone", "m"), ("anna", "gone")] {
            assert!(matches!(add(&pool, "new", person, meeting, 20.0).await, Err(sqlx::Error::RowNotFound)));
        }
        assert_eq!(samples(&pool).await, ["anna: a"]);
    }

    #[tokio::test]
    async fn the_best_sample_comes_first_with_the_title_and_date_of_now() {
        let pool = database().await;
        add_meeting(&pool, "later").await;
        for (id, meeting, seconds) in [("short", "m", 12.0), ("first", "n", 40.0), ("second", "later", 40.0)] {
            let _ = add(&pool, id, "anna", meeting, seconds).await.unwrap();
        }
        let _ = add(&pool, "other", "boris", "m", 90.0).await.unwrap();
        // Another form of a time, as older versions have written it
        sqlx::query("UPDATE meetings SET title = 'Plan', created_at = '2026-12-21 12:00:00' WHERE id = 'm'").execute(&pool).await.unwrap();
        sqlx::query("UPDATE meetings SET created_at = 'yesterday' WHERE id = 'later'").execute(&pool).await.unwrap();
        let local = |time: &str| Some(chrono::DateTime::parse_from_rfc3339(time).unwrap().with_timezone(&chrono::Local).to_rfc3339());
        let sample = |id: &str, meeting: &str, title: &str, date: Option<String>, seconds: f64| Sample { id: id.into(), meeting_id: Some(meeting.into()), title: title.into(), date, seconds };
        assert_eq!(
            VoicesRepository::of_person(&pool, "anna").await.unwrap(),
            [
                sample("second", "later", "About later", None, 40.0),
                sample("first", "n", "About n", local("2026-12-20T09:00:00Z"), 40.0),
                sample("short", "m", "Plan", local("2026-12-21T12:00:00Z"), 12.0),
            ]
        );
        assert!(VoicesRepository::of_person(&pool, "gone").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_list_has_the_best_sample_of_each_person_first() {
        let pool = database().await;
        assert!(VoicesRepository::list(&pool).await.unwrap().is_empty());
        add_meeting(&pool, "later").await;
        let new = [("a", "boris", "m", 12.0), ("b", "anna", "m", 40.0), ("c", "boris", "n", 30.0), ("d", "anna", "n", 40.0), ("e", "anna", "later", 90.0)];
        for (id, person, meeting, seconds) in new {
            let _ = add(&pool, id, person, meeting, seconds).await.unwrap();
        }
        sqlx::query("DELETE FROM meetings WHERE id = 'n'").execute(&pool).await.unwrap();
        // Nobody knows how long it is
        sqlx::query("UPDATE voices SET seconds = 'long' WHERE id = 'e'").execute(&pool).await.unwrap();
        let voice = |id: &str, person: &str, meeting: Option<&str>, seconds: f64| KnownVoice { id: id.into(), person_id: person.into(), meeting_id: meeting.map(str::to_string), seconds };
        assert_eq!(
            VoicesRepository::list(&pool).await.unwrap(),
            [
                voice("d", "anna", None, 40.0),
                voice("b", "anna", Some("m"), 40.0),
                voice("e", "anna", Some("later"), 0.0),
                voice("c", "boris", None, 30.0),
                voice("a", "boris", Some("m"), 12.0),
            ]
        );
    }

    #[tokio::test]
    async fn nobody_is_asked_about_after_the_last_sample() {
        let all = ["m spk_0 ask anna", "m spk_1 ask boris", "m spk_2 named anna", "n spk_0 ask anna", "n spk_1 refused anna"];
        let without_anna = ["m spk_1 ask boris", "m spk_2 named anna", "n spk_1 refused anna"];
        let start = || async {
            let pool = database().await;
            for (id, person, meeting) in [("a", "anna", "m"), ("b", "anna", "n"), ("c", "boris", "m")] {
                add_sample(&pool, id, person, meeting, 1).await;
            }
            add_answers(&pool, &all).await;
            pool
        };
        let pool = start().await;
        assert_eq!(VoicesRepository::delete(&pool, "a").await.unwrap(), gone(&["a"]));
        assert_eq!(answers(&pool).await, all);
        assert_eq!(VoicesRepository::delete(&pool, "b").await.unwrap(), gone(&["b"]));
        assert_eq!(answers(&pool).await, without_anna);

        // The user has corrected both meetings
        let pool = start().await;
        for (meeting, left) in [("m", &all[..]), ("n", &without_anna)] {
            let _ = VoicesRepository::lost(&mut *pool.acquire().await.unwrap(), meeting, "anna").await.unwrap();
            assert_eq!(answers(&pool).await, left);
        }

        let pool = start().await;
        assert_eq!(VoicesRepository::delete_all(&pool).await.unwrap().0.len(), 3);
        assert_eq!(answers(&pool).await, ["m spk_2 named anna", "n spk_1 refused anna"]);

        // The samples are those of somebody else now, and so are the questions
        let pool = start().await;
        add_people(&pool, &["vera"]).await;
        let _ = PeopleRepository::merge(&pool, "anna", "vera").await.unwrap();
        assert_eq!(answers(&pool).await, ["m spk_0 ask vera", "m spk_1 ask boris", "m spk_2 named vera", "n spk_0 ask vera", "n spk_1 refused vera"]);
        let _ = PeopleRepository::delete(&pool, "vera").await.unwrap();
        assert_eq!(answers(&pool).await, ["m spk_1 ask boris"]);
    }

    #[tokio::test]
    async fn a_page_gets_only_answers_that_still_fit_the_speakers() {
        let pool = database().await;
        // Everybody says something, only spk_9 does not
        for (id, key) in ["spk_0", "spk_1", "spk_2", "spk_3", "spk_4", "spk_5"].into_iter().enumerate() {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, speaker) VALUES (?, 'm', '', '', ?)").bind(id.to_string()).bind(key).execute(&pool).await.unwrap();
        }
        add_people(&pool, &["vera"]).await;
        add_names(&pool, "m", &[("spk_0", "anna"), ("spk_1", "boris"), ("spk_9", "vera")]).await;
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES ('m', 'spk_5', 'Speaker 7')").execute(&pool).await.unwrap();
        add_answers(&pool, &[
            "m spk_0 named anna user", "m spk_2 ask anna", "m spk_2 refused boris", "m spk_3 ask vera", "n spk_0 ask anna",
            // The user has given another name by now, or none is left, or nobody speaks
            "m spk_1 named anna", "m spk_1 ask vera", "m spk_4 named boris", "m spk_5 ask anna", "m spk_9 ask boris", "m spk_9 refused anna",
            // What the user has refused is still true with another name
            "m spk_5 refused vera",
        ]).await;
        let answer = |key: &str, person: &str, name: &str, state: Shown| VoiceAnswer { speaker_key: key.into(), person_id: person.into(), name: name.into(), state, is_user: false };
        let shown = || AnswersRepository::of_meeting(&pool, "m");
        // Vera has a name there, but says nothing
        assert_eq!(shown().await.unwrap(), [
            VoiceAnswer { is_user: true, ..answer("spk_0", "anna", "Anna", Shown::Named) }, answer("spk_2", "anna", "Anna", Shown::Also), answer("spk_2", "boris", "Boris", Shown::Refused),
            answer("spk_3", "vera", "Vera", Shown::Ask), answer("spk_5", "vera", "Vera", Shown::Refused),
        ]);

        // Anna is nobody there any more, and has another name
        sqlx::query("DELETE FROM meeting_speakers WHERE speaker_key = 'spk_0'").execute(&pool).await.unwrap();
        sqlx::query("UPDATE people SET name = 'Maria' WHERE id = 'anna'").execute(&pool).await.unwrap();
        assert_eq!(shown().await.unwrap(), [
            answer("spk_2", "anna", "Maria", Shown::Ask), answer("spk_2", "boris", "Boris", Shown::Refused),
            answer("spk_3", "vera", "Vera", Shown::Ask), answer("spk_5", "vera", "Vera", Shown::Refused),
        ]);
        assert!(AnswersRepository::of_meeting(&pool, "gone").await.unwrap().is_empty());
        assert_eq!(
            serde_json::to_value(answer("spk_2", "anna", "Anna", Shown::Also)).unwrap(),
            serde_json::json!({"speaker_key": "spk_2", "person_id": "anna", "name": "Anna", "state": "also", "is_user": false})
        );
    }

    #[tokio::test]
    async fn a_state_that_nobody_knows_is_left_out() {
        promise::listen();
        // As a later version can write it: about a speaker with a question, and about one with a name
        let place = || async {
            let pool = database().await;
            for (id, key) in [("a", "spk_0"), ("b", "spk_1"), ("c", "spk_2")] {
                sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, speaker) VALUES (?, 'm', '', '', 1, 2, ?)").bind(id).bind(key).execute(&pool).await.unwrap();
            }
            add_people(&pool, &["vera"]).await;
            add_sample(&pool, "sample", "boris", "n", 1).await;
            add_names(&pool, "m", &[("spk_1", "vera")]).await;
            add_answers(&pool, &["m spk_0 later anna", "m spk_0 ask boris", "m spk_1 later anna"]).await;
            pool
        };
        let pool = place().await;
        let shown = AnswersRepository::of_meeting(&pool, "m").await.unwrap();
        assert_eq!(shown.iter().map(|answer| (answer.speaker_key.as_str(), answer.name.as_str())).collect::<Vec<_>>(), [("spk_0", "Boris")]);
        let mut connection = pool.acquire().await.unwrap();
        assert_eq!(AnswersRepository::about(&mut connection, "m", "spk_0").await.unwrap(), [("boris".to_string(), State::Ask)]);
        assert!(AnswersRepository::refused(&mut connection, "m").await.unwrap().is_empty());
        // As for a new text. What has no meaning does not go on to other speakers
        let all = AnswersRepository::take_all(&mut connection, "m").await.unwrap();
        assert_eq!(all, [Answer { speaker_key: "spk_0".into(), person_id: "boris".into(), state: State::Ask, is_user: false }]);
        drop(connection);
        assert!(answers(&pool).await.is_empty());
        assert!(!promise::told_in_log(&["for enum State".into()]).is_empty());

        // The user can say everything as before
        let pool = place().await;
        assert!(answer(&pool, "m", "spk_0", "anna", Reply::Yes).await.unwrap().is_none());
        assert!(answer(&pool, "m", "spk_0", "boris", Reply::Yes).await.unwrap().is_some());
        let typed = |name: &str| Who::Name { name: name.into() };
        let _ = say_who(&pool, "m", "spk_2", &typed("Anna")).await.unwrap();
        let _ = say_who(&pool, "m", "spk_1", &typed("Anna")).await.unwrap();
        let names: Vec<_> = SpeakersRepository::list(&pool, "m").await.unwrap().iter().map(|speaker| speaker.label()).collect();
        assert_eq!(names, ["Boris", "Anna"]);
        let pool = place().await;
        let _ = put_together(&pool, "m", "spk_0", "spk_1").await.unwrap();
        let _ = PeopleRepository::merge(&pool, "anna", "vera").await.unwrap();
    }

    #[tokio::test]
    async fn a_damaged_sample_can_be_seen_and_deleted() {
        let pool = database().await;
        let _ = add(&pool, "short", "anna", "m", 12.0).await.unwrap();
        for (id, change) in [("endless", "seconds = 'long'"), ("untold", "meeting_id = NULL, meeting_title = x'ff', meeting_date = x'ff'"), ("nameless", "id = x'ff'")] {
            add_sample(&pool, id, "anna", "n", 1).await;
            sqlx::query(&format!("UPDATE voices SET {change} WHERE id = ?")).bind(id).execute(&pool).await.unwrap();
        }
        let found = VoicesRepository::of_person(&pool, "anna").await.unwrap();
        let about: Vec<_> = found.iter().map(|sample| (sample.id.as_str(), sample.meeting_id.as_deref(), sample.title.as_str(), sample.date.is_some(), sample.seconds)).collect();
        // Nobody knows how long the last one is, so it is not the best one
        assert_eq!(about, [("untold", None, "", false, 20.0), ("short", Some("m"), "About m", true, 12.0), ("endless", Some("n"), "About n", true, 0.0)]);
        assert_eq!(VoicesRepository::delete(&pool, "endless").await.unwrap(), gone(&["endless"]));
    }

    #[tokio::test]
    async fn fingerprints_are_not_sorted_in_a_file() {
        let pool = database().await;
        let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(&format!("EXPLAIN QUERY PLAN {ALL}")).bind("made-up").fetch_all(&pool).await.unwrap();
        assert!(!plan.is_empty() && plan.iter().all(|(_, _, _, step)| !step.contains("TEMP B-TREE")), "{plan:?}");
        // Those of one person are together all the same
        for (id, person) in [("a", "boris"), ("b", "anna"), ("c", "boris"), ("d", "anna")] {
            add_sample(&pool, id, person, "m", 1).await;
        }
        let all = VoicesRepository::all(&mut *pool.acquire().await.unwrap(), "made-up").await.unwrap();
        assert_eq!(all.iter().map(|(person, _)| person.as_str()).collect::<Vec<_>>(), ["anna", "anna", "boris", "boris"]);
    }

    #[tokio::test]
    async fn a_damaged_sample_does_not_hide_the_others() {
        let pool = database().await;
        let _ = add(&pool, "good", "anna", "m", 20.0).await.unwrap();
        let _ = add(&pool, "whole", "boris", "m", 30.0).await.unwrap();
        // The third one has one number less than the model gives
        let changes = [
            ("cut", "fingerprint = substr(fingerprint, 1, 2047)"), ("empty", "fingerprint = x''"), ("other", "fingerprint = substr(fingerprint, 1, 2044)"),
            ("endless", "seconds = 'long'"), ("nameless", "id = x'ff', fingerprint = x''"),
        ];
        for (id, change) in changes {
            add_sample(&pool, id, "anna", "n", 1).await;
            sqlx::query(&format!("UPDATE voices SET {change} WHERE id = ?")).bind(id).execute(&pool).await.unwrap();
        }
        add_sample(&pool, "older", "anna", "n", 1).await;
        sqlx::query("UPDATE voices SET model = 'older' WHERE id = 'older'").execute(&pool).await.unwrap();
        let mut connection = pool.acquire().await.unwrap();
        let all = VoicesRepository::all(&mut connection, "made-up").await.unwrap();
        assert_eq!(heard(&all), [("anna", &[0.6, 0.8][..], 20.0), ("boris", &[0.6, 0.8][..], 30.0)]);
        assert_eq!(VoicesRepository::of_other_models(&mut connection, "made-up").await.unwrap(), ["older"]);
    }

    #[tokio::test]
    async fn a_new_model_gives_new_fingerprints() {
        let pool = database().await;
        let _ = add(&pool, "a", "anna", "m", 60.0).await.unwrap();
        let mut connection = pool.acquire().await.unwrap();
        VoicesRepository::replace_fingerprint(&mut connection, "a", &voice(&[1.0], 30.0), "newer").await.unwrap();
        // It was deleted meanwhile
        VoicesRepository::replace_fingerprint(&mut connection, "gone", &voice(&[1.0], 30.0), "newer").await.unwrap();
        assert!(VoicesRepository::all(&mut connection, "made-up").await.unwrap().is_empty());
        let all = VoicesRepository::all(&mut connection, "newer").await.unwrap();
        assert_eq!(heard(&all), [("anna", &[1.0, 0.0][..], 30.0)]);
        assert!(VoicesRepository::of_other_models(&mut connection, "newer").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn one_sample_or_all_can_be_deleted() {
        let pool = database().await;
        assert!(!VoicesRepository::any(&pool).await.unwrap());
        for (id, person) in [("a", "anna"), ("b", "anna"), ("c", "boris")] {
            add_sample(&pool, id, person, "m", 1).await;
        }
        add_answers(&pool, &["m spk_0 refused anna"]).await;
        assert!(VoicesRepository::any(&pool).await.unwrap());
        assert_eq!(VoicesRepository::delete(&pool, "b").await.unwrap(), gone(&["b"]));
        assert_eq!(VoicesRepository::delete(&pool, "b").await.unwrap(), gone(&[]));
        assert_eq!(VoicesRepository::ids(&pool).await.unwrap().len(), 2);
        let mut all = VoicesRepository::delete_all(&pool).await.unwrap();
        all.0.sort();
        assert_eq!(all, gone(&["a", "c"]));
        assert!(!VoicesRepository::any(&pool).await.unwrap());
        // The people and the answers of the user stay
        assert_eq!(answers(&pool).await, ["m spk_0 refused anna"]);
    }

    #[tokio::test]
    async fn an_older_database_gets_the_tables() {
        let pool = empty().await;
        let known = MIGRATIONS.iter().filter(|migration| migration.version < 20270601000000);
        Migrator { migrations: known.cloned().collect(), ..Migrator::DEFAULT }.run(&pool).await.unwrap();
        add_people(&pool, &["anna"]).await;
        add_meeting(&pool, "m").await;
        add_names(&pool, "m", &[("spk_0", "anna"), ("spk_2", "anna")]).await;
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES ('m', 'spk_1', 'You')").execute(&pool).await.unwrap();
        let rows = || sqlx::query_as::<_, (String, String, Option<String>)>("SELECT speaker_key, display_name, person_id FROM meeting_speakers ORDER BY 1").fetch_all(&pool);
        let before = rows().await.unwrap();
        for _ in 0..2 {
            MIGRATIONS.run(&pool).await.unwrap();
        }
        assert_eq!((rows().await.unwrap(), before.len()), (before, 3));
        assert!(samples(&pool).await.is_empty() && answers(&pool).await.is_empty());

        // The tables can be there already
        let added = MIGRATIONS.iter().find(|migration| migration.version == 20270601000000).unwrap();
        sqlx::raw_sql(&added.sql).execute(&pool).await.unwrap();

        // Rows need a person and a meeting, and go or stay with them
        assert_eq!(sqlx::query_scalar::<_, i64>("PRAGMA foreign_keys").fetch_one(&pool).await.unwrap(), 1);
        for wrong in [
            "INSERT INTO voice_answers (meeting_id, speaker_key, person_id, state) VALUES ('gone', 'spk_0', 'anna', 'ask')",
            "INSERT INTO voice_answers (meeting_id, speaker_key, person_id, state) VALUES ('m', 'spk_0', 'gone', 'ask')",
            "INSERT INTO voices (id, person_id, fingerprint, model, seconds, meeting_title, meeting_date, created_at) VALUES ('a', 'gone', x'00', '', 1, '', '', '')",
        ] {
            assert!(sqlx::query(wrong).execute(&pool).await.is_err(), "{wrong}");
        }
        add_sample(&pool, "a", "anna", "m", 1).await;
        add_answers(&pool, &["m spk_0 named anna"]).await;
        sqlx::query("DELETE FROM meetings").execute(&pool).await.unwrap();
        assert_eq!((samples(&pool).await, answers(&pool).await), (vec!["anna: a".to_string()], Vec::new()));
        sqlx::query("DELETE FROM people").execute(&pool).await.unwrap();
        assert!(samples(&pool).await.is_empty());
    }
}
