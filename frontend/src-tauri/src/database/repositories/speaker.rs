//! Speakers of a meeting: `transcripts.speaker` keys and the names given to them.

use super::person::{is_person, PeopleRepository};
use super::task::TasksRepository;
use super::voice::{Answer, AnswersRepository, Shown, State, VoicesRepository, IS_GUESS, IS_MARK};
use crate::diarization::{assign, Turn};
use crate::voices::Gone;
use serde::{Deserialize, Serialize};
use sqlx::{Sqlite, SqliteConnection, SqliteExecutor, SqlitePool, Transaction};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct MeetingSpeaker {
    pub key: String,
    /// `None` until the user names the speaker.
    pub name: Option<String>,
    /// Seconds of speech attributed to the speaker.
    pub seconds: f64,
    /// `None` without a name, for names like "You", and after the person was deleted. The list of meetings does not read it.
    pub person_id: Option<String>,
}

/// Who a speaker is, as the user says
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Who {
    /// Whoever has this name, or somebody new
    Name { name: String },
    Person { id: String },
    /// Somebody new, also if others have this name
    New { name: String },
    Nobody,
}

/// What the user says to a name that Tandem has given by the voice, or to its question
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Yes,
    /// The speaker is this person, and so is another one of the meeting: both become one
    Both,
    No,
}

impl MeetingSpeaker {
    pub fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| default_label(&self.key))
    }
}

/// `spk_0` -> "Speaker 1".
pub(super) fn default_label(key: &str) -> String {
    match key.strip_prefix("spk_").and_then(|index| index.parse::<usize>().ok()) {
        Some(index) => format!("Speaker {}", index + 1),
        None => key.to_string(),
    }
}

/// The text that the user sees while they say something about its speakers
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    pub meeting_id: &'a str,
    /// Any line of it. Naming, joining speakers and continuing the meeting leave the lines there, and a new text has other
    /// ones. After a search for speakers the same key means somebody else.
    pub line_id: &'a str,
}

pub struct SpeakersRepository;

impl SpeakersRepository {
    /// Speakers in the order they first speak.
    pub async fn list(pool: &SqlitePool, meeting_id: &str) -> Result<Vec<MeetingSpeaker>, sqlx::Error> {
        sqlx::query_as(
            "SELECT t.speaker AS key, s.display_name AS name, COALESCE(SUM(t.duration), 0.0) AS seconds, s.person_id
             FROM transcripts t
             LEFT JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             WHERE t.meeting_id = ? AND t.speaker IS NOT NULL
             GROUP BY t.speaker
             ORDER BY MIN(t.audio_start_time)",
        )
        .bind(meeting_id)
        .fetch_all(pool)
        .await
    }

    /// Say who a speaker is; nobody and an empty name restore the default name. If the user has said of another speaker of
    /// the meeting that it is this person, both become that one, but not if the speaker was this person before, or if a name
    /// is the same as before without regard to capitals. Such a name can still make a person of a speaker who was none. If
    /// only Tandem has said it of the other one, that one loses the name. Gives the sample of the voice of whoever this
    /// speaker was, if it is somebody else now, or `None` if there is another text by now: then nothing has changed.
    pub async fn name(pool: &SqlitePool, seen: Seen<'_>, key: &str, who: &Who) -> Result<Option<Gone>, sqlx::Error> {
        let Some(mut transaction) = Self::begin(pool, seen).await? else { return Ok(None) };
        let gone = Self::say_who(&mut transaction, seen.meeting_id, key, who).await?;
        transaction.commit().await?;
        Ok(Some(gone))
    }

    /// For what the user says about a speaker. Nothing if there is another text than the one that they see.
    async fn begin(pool: &SqlitePool, seen: Seen<'_>) -> Result<Option<Transaction<'static, Sqlite>>, sqlx::Error> {
        let mut transaction = pool.begin().await?;
        // Changes nothing. A transaction that begins with reading fails if someone else writes before it does
        sqlx::query("UPDATE meetings SET updated_at = updated_at WHERE id = ?").bind(seen.meeting_id).execute(&mut *transaction).await?;
        let is_there: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM transcripts WHERE id = ? AND meeting_id = ?)")
            .bind(seen.line_id)
            .bind(seen.meeting_id)
            .fetch_one(&mut *transaction)
            .await?;
        Ok(is_there.then_some(transaction))
    }

    /// What the user says to a name of Tandem, or to its question whether this speaker is this person. `None` if there is no
    /// such name or question any more, if this is no answer to it, or if there is another text by now: it can have the same
    /// question about another voice. Then nothing has changed.
    pub async fn answer(pool: &SqlitePool, seen: Seen<'_>, key: &str, person_id: &str, reply: Reply) -> Result<Option<Gone>, sqlx::Error> {
        let Some(mut transaction) = Self::begin(pool, seen).await? else { return Ok(None) };
        let meeting_id = seen.meeting_id;
        let shown = AnswersRepository::of_meeting(&mut *transaction, meeting_id).await?;
        let Some(shown) = shown.into_iter().find(|shown| shown.speaker_key == key && shown.person_id == person_id) else { return Ok(None) };
        let gone = match (reply, shown.state) {
            (Reply::Yes, Shown::Named | Shown::Ask) => Self::say_who(&mut transaction, meeting_id, key, &Who::Person { id: shown.person_id }).await?,
            (Reply::Both, Shown::Also) => {
                let others = Self::people_of(&mut transaction, meeting_id).await?;
                let Some(other) = others.iter().find(|other| other.person_id == person_id) else { return Ok(None) };
                let gone = Self::join(&mut transaction, meeting_id, key, &other.key).await?;
                AnswersRepository::settle(&mut transaction, meeting_id, &other.key, Some(person_id)).await?;
                gone
            }
            (Reply::No, Shown::Named) => Self::say_who(&mut transaction, meeting_id, key, &Who::Nobody).await?,
            (Reply::No, Shown::Ask | Shown::Also) => {
                AnswersRepository::refuse(&mut transaction, meeting_id, key, person_id).await?;
                Gone::default()
            }
            (Reply::Yes, Shown::Also) | (Reply::Both, Shown::Named | Shown::Ask) | (_, Shown::Refused) => return Ok(None),
        };
        transaction.commit().await?;
        Ok(Some(gone))
    }

    /// `name` in a transaction of somebody else
    async fn say_who(connection: &mut SqliteConnection, meeting_id: &str, key: &str, who: &Who) -> Result<Gone, sqlx::Error> {
        // First, because a transaction that begins with reading fails if someone else writes before it does
        let before = Self::take_name(connection, meeting_id, key).await?;
        let mut others = Self::people_of(connection, meeting_id).await?;
        let name = match who {
            Who::Name { name } | Who::New { name } => name.trim(),
            Who::Person { .. } | Who::Nobody => "",
        };
        // The field has the name in it already. Saving it, also with other capitals, does not say that it is somebody else
        let is_unchanged = matches!(who, Who::Name { .. }) && name.to_lowercase() == before.name.trim().to_lowercase();
        let person = match &before.person_id {
            Some(person) if is_unchanged => Some(person.clone()),
            _ => Self::person_meant(connection, meeting_id, key, who, &others).await?,
        };
        let has_name = person.is_some() || !name.is_empty();
        let former = before.person_id.as_ref().filter(|former| person.as_ref() != Some(former));

        // What is said about the voice comes before the joining, which gives it to the other speaker
        if let (Some(former), Some(_)) = (former, before.mark) {
            AnswersRepository::refuse(connection, meeting_id, key, former).await?;
        }
        if has_name {
            AnswersRepository::settle(connection, meeting_id, key, person.as_deref()).await?;
        }

        // Only those who are this person too. If the speaker was it before, this says nothing about them
        others.retain(|other| person != before.person_id && Some(&other.person_id) == person.as_ref());
        let mut gone = Gone::default();
        // Joining cannot be undone. Two speakers who were one person before stay two until the user puts them together
        if let Some(same) = others.iter().find(|other| other.mark.is_none() && !is_unchanged) {
            gone.extend(Self::join(connection, meeting_id, key, &same.key).await?);
        } else if has_name {
            Self::add_name(connection, meeting_id, key, name, person.as_deref()).await?;
        } else if before.mark == Some(true) {
            Self::name_user(connection, meeting_id, key).await?;
        }
        for other in others.iter().filter(|other| other.mark.is_some()) {
            Self::take_back(connection, meeting_id, other).await?;
        }
        if let Some(former) = former {
            gone.extend(Self::not_any_more(connection, meeting_id, former, before.mark.is_some()).await?);
        }
        Ok(gone)
    }

    /// The person whom the user means, who can be somebody new. `None` for nobody and for names like "You". `others` are
    /// those of `people_of`.
    async fn person_meant(connection: &mut SqliteConnection, meeting_id: &str, key: &str, who: &Who, others: &[Somebody]) -> Result<Option<String>, sqlx::Error> {
        match who {
            // `RowNotFound` if the person was deleted meanwhile, or put together with somebody
            Who::Person { id } => sqlx::query_scalar("SELECT id FROM people WHERE id = ?").bind(id).fetch_one(connection).await.map(Some),
            Who::Name { name } => {
                let said = AnswersRepository::about(connection, meeting_id, key).await?;
                let here: Vec<&str> = others.iter().map(|other| other.person_id.as_str()).collect();
                PeopleRepository::find_or_add_near(connection, name, &here, &said).await
            }
            Who::New { name } if is_person(name) => PeopleRepository::add(connection, name).await.map(Some),
            Who::New { .. } | Who::Nobody => Ok(None),
        }
    }

    /// Like `forget_name`. Gives who the speaker was.
    async fn take_name(connection: &mut SqliteConnection, meeting_id: &str, key: &str) -> Result<Before, sqlx::Error> {
        let before: Option<(String, Option<String>)> = sqlx::query_as(
            "DELETE FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ? RETURNING display_name, person_id",
        )
        .bind(meeting_id)
        .bind(key)
        .fetch_optional(&mut *connection)
        .await?;
        let (name, person_id) = before.unwrap_or_default();
        let marks = AnswersRepository::take_mark(connection, meeting_id, key).await?;
        let mark = marks.into_iter().find(|(person, _)| Some(person) == person_id.as_ref()).map(|(_, is_user)| is_user);
        Ok(Before { name, person_id, mark })
    }

    /// The user has given this person to another speaker. So this one is somebody else, or both are one: Tandem asks now. It
    /// never asks about the user, who is "You" again.
    async fn take_back(connection: &mut SqliteConnection, meeting_id: &str, one: &Somebody) -> Result<(), sqlx::Error> {
        Self::forget_name(connection, meeting_id, &one.key).await?;
        if one.mark == Some(true) {
            Self::name_user(connection, meeting_id, &one.key).await
        } else {
            AnswersRepository::ask(connection, meeting_id, &one.key, &one.person_id).await
        }
    }

    /// The user has said that a speaker who was this person until now is somebody else, or nobody. `was_guess`: only Tandem
    /// has said that it was this person. Samples are not made of such speakers, so one that is of others stays.
    async fn not_any_more(connection: &mut SqliteConnection, meeting_id: &str, person_id: &str, was_guess: bool) -> Result<Gone, sqlx::Error> {
        if was_guess && !Self::given(connection, meeting_id, person_id).await?.is_empty() {
            return Ok(Gone::default());
        }
        VoicesRepository::lost(connection, meeting_id, person_id).await
    }

    /// The speakers to whom the user has given this person, without those whom only Tandem has named so
    pub async fn given(connection: &mut SqliteConnection, meeting_id: &str, person_id: &str) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar(&format!("SELECT s.speaker_key FROM meeting_speakers s WHERE s.meeting_id = ? AND s.person_id = ? AND NOT {IS_GUESS} ORDER BY s.speaker_key"))
            .bind(meeting_id)
            .bind(person_id)
            .fetch_all(connection)
            .await
    }

    /// What the speakers of `given` say: the ID and the speaker of each line, in the order of the IDs
    pub async fn given_lines(executor: impl SqliteExecutor<'_>, meeting_id: &str, person_id: &str) -> Result<Vec<(String, String)>, sqlx::Error> {
        sqlx::query_as(&format!(
            "SELECT t.id, t.speaker FROM meeting_speakers s
             JOIN transcripts t ON t.meeting_id = s.meeting_id AND t.speaker = s.speaker_key
             WHERE s.meeting_id = ? AND s.person_id = ? AND NOT {IS_GUESS}
             ORDER BY t.id"
        ))
        .bind(meeting_id)
        .bind(person_id)
        .fetch_all(executor)
        .await
    }

    /// Where `given` has somebody who says something, but there is no sample of this person: the ID, the title, the beginning
    /// and the folder of each meeting
    pub async fn without_sample(pool: &SqlitePool, person_id: &str) -> Result<Vec<(String, String, String, String)>, sqlx::Error> {
        sqlx::query_as(&format!(
            "SELECT m.id, m.title, m.created_at, m.folder_path FROM meetings m
             WHERE m.folder_path <> ''
             AND EXISTS (SELECT 1 FROM meeting_speakers s JOIN transcripts t ON t.meeting_id = s.meeting_id AND t.speaker = s.speaker_key
                 WHERE s.meeting_id = m.id AND s.person_id = ?1 AND NOT {IS_GUESS})
             AND NOT EXISTS (SELECT 1 FROM voices v WHERE v.meeting_id = m.id AND v.person_id = ?1)"
        ))
        .bind(person_id)
        .fetch_all(pool)
        .await
    }

    async fn name_of(connection: &mut SqliteConnection, meeting_id: &str, key: &str) -> Result<Option<Name>, sqlx::Error> {
        sqlx::query_as(&format!("SELECT s.person_id, {IS_GUESS} AS is_guess FROM meeting_speakers s WHERE s.meeting_id = ? AND s.speaker_key = ?"))
            .bind(meeting_id)
            .bind(key)
            .fetch_optional(connection)
            .await
    }

    /// Speakers who are a person: first those whom the user has named, then those of Tandem, each in the order they first speak
    async fn people_of(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Vec<Somebody>, sqlx::Error> {
        sqlx::query_as(&format!(
            "SELECT s.speaker_key AS key, s.person_id, a.is_user AS mark FROM transcripts t
             JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             LEFT JOIN voice_answers a ON {IS_MARK}
             WHERE t.meeting_id = ? AND s.person_id IS NOT NULL
             GROUP BY t.speaker
             ORDER BY a.state IS NOT NULL, MIN(t.audio_start_time), MIN(t.rowid)",
        ))
        .bind(meeting_id)
        .fetch_all(connection)
        .await
    }

    /// For a speaker without a name. That of a person is written as this person has it.
    pub async fn add_name(connection: &mut SqliteConnection, meeting_id: &str, key: &str, name: &str, person_id: Option<&str>) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id)
             VALUES (?1, ?2, COALESCE((SELECT name FROM people WHERE id = ?4), ?3), ?4)",
        )
        .bind(meeting_id)
        .bind(key)
        .bind(name)
        .bind(person_id)
        .execute(connection)
        .await?;
        Ok(())
    }

    /// Give everything `from` said to `into`, when one person was taken for two. Gives the sample of the voice of whoever
    /// `from` was, if `into` is somebody else, or `None` if there is another text by now: then nothing has changed.
    pub async fn merge(pool: &SqlitePool, seen: Seen<'_>, from: &str, into: &str) -> Result<Option<Gone>, sqlx::Error> {
        if from == into {
            return Ok(Some(Gone::default()));
        }
        let Some(mut transaction) = Self::begin(pool, seen).await? else { return Ok(None) };
        let gone = Self::join(&mut transaction, seen.meeting_id, from, into).await?;
        transaction.commit().await?;
        Ok(Some(gone))
    }

    async fn join(connection: &mut SqliteConnection, meeting_id: &str, from: &str, into: &str) -> Result<Gone, sqlx::Error> {
        sqlx::query("UPDATE transcripts SET speaker = ? WHERE meeting_id = ? AND speaker = ?")
            .bind(into)
            .bind(meeting_id)
            .bind(from)
            .execute(&mut *connection)
            .await?;
        let (of_from, of_into) = (Self::name_of(connection, meeting_id, from).await?, Self::name_of(connection, meeting_id, into).await?);
        // Keep a name that only the merged speaker had.
        sqlx::query(
            "INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id)
             SELECT meeting_id, ?, display_name, person_id FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?
             ON CONFLICT(meeting_id, speaker_key) DO NOTHING",
        )
        .bind(into)
        .bind(meeting_id)
        .bind(from)
        .execute(&mut *connection)
        .await?;
        sqlx::query("DELETE FROM meeting_speakers WHERE meeting_id = ? AND speaker_key = ?")
            .bind(meeting_id)
            .bind(from)
            .execute(&mut *connection)
            .await?;
        AnswersRepository::join_speakers(connection, meeting_id, from, into).await?;
        TasksRepository::move_key(connection, meeting_id, from, into).await?;
        let person = of_into.as_ref().or(of_from.as_ref()).and_then(|name| name.person_id.clone());
        // One of the two is enough: whoever puts a speaker whom they have named together with one of Tandem wants that name
        if [&of_from, &of_into].into_iter().flatten().any(|name| !name.is_guess) {
            AnswersRepository::settle(connection, meeting_id, into, person.as_deref()).await?;
        } else if person.is_some() {
            AnswersRepository::drop_questions(connection, meeting_id, into).await?;
        }
        match of_from {
            Some(Name { person_id: Some(before), is_guess }) if person.as_ref() != Some(&before) => Self::not_any_more(connection, meeting_id, &before, is_guess).await,
            _ => Ok(Gone::default()),
        }
    }

    /// Who spoke when. For `carry_names`, in the same transaction and before the lines are replaced: a person can be deleted
    /// or get another name at any time.
    pub async fn spoken(connection: &mut SqliteConnection, meeting_id: &str) -> Result<Vec<Spoken>, sqlx::Error> {
        sqlx::query_as(&format!(
            "SELECT t.speaker AS key, s.display_name AS name, s.person_id, a.is_user AS mark, t.audio_start_time AS start, t.audio_end_time AS end
             FROM transcripts t
             LEFT JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             LEFT JOIN voice_answers a ON {IS_MARK}
             WHERE t.meeting_id = ? AND t.speaker IS NOT NULL AND t.audio_start_time IS NOT NULL AND t.audio_end_time IS NOT NULL",
        ))
        .bind(meeting_id)
        .fetch_all(connection)
        .await
    }

    /// After a new search for speakers the keys mean other people. Whoever spoke at the same times as before keeps the
    /// name and the person, and what was said about the voice. Samples stay: nobody has corrected anything. Tasks keep their
    /// people, but not the keys.
    pub async fn carry_names(
        connection: &mut SqliteConnection,
        meeting_id: &str,
        before: &[Spoken],
    ) -> Result<(), sqlx::Error> {
        TasksRepository::detach(connection, meeting_id).await?;
        sqlx::query("DELETE FROM meeting_speakers WHERE meeting_id = ?")
            .bind(meeting_id)
            .execute(&mut *connection)
            .await?;
        let now = Self::spoken(connection, meeting_id).await?;
        let shared = shared_time(before, &now);
        let names = names_for(&shared, before);
        for (key, old) in &names {
            Self::add_name(connection, meeting_id, key, old.name.as_deref().unwrap_or_default(), old.person_id.as_deref()).await?;
        }
        let answers = AnswersRepository::take_all(connection, meeting_id).await?;
        for answer in &answers {
            if let Some(key) = new_key(answer, &answers, &names, &shared) {
                AnswersRepository::add(connection, meeting_id, &Answer { speaker_key: key.to_string(), ..answer.clone() }).await?;
            }
        }
        Ok(())
    }

    /// Forget the names of those who have no line any more, and what was said about their voices. Their tasks keep the names.
    pub async fn drop_unused(connection: &mut SqliteConnection, meeting_id: &str) -> Result<(), sqlx::Error> {
        TasksRepository::detach_unused(connection, meeting_id).await?;
        sqlx::query(
            "DELETE FROM meeting_speakers WHERE meeting_id = ?1
             AND speaker_key NOT IN (SELECT speaker FROM transcripts WHERE meeting_id = ?1 AND speaker IS NOT NULL)",
        )
        .bind(meeting_id)
        .execute(&mut *connection)
        .await?;
        AnswersRepository::drop_unused(connection, meeting_id).await
    }

    /// As in the live transcript, if this speaker has no name yet.
    pub async fn name_user(connection: &mut SqliteConnection, meeting_id: &str, key: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES (?, ?, ?)
             ON CONFLICT(meeting_id, speaker_key) DO NOTHING",
        )
        .bind(meeting_id)
        .bind(key)
        .bind(USER_NAME)
        .execute(connection)
        .await?;
        Ok(())
    }

    /// Before `carry_names`, if several people were at the microphone: that name meant all of them. So did the one that
    /// Tandem has given in its place.
    pub fn forget_user(before: &mut [Spoken]) {
        before.iter_mut().filter(|spoken| spoken.is_user()).for_each(|spoken| spoken.name = None);
    }

    /// The names that `carry_names` would give to the speakers of these new lines, each as an old remark
    pub fn names_in(before: &[Spoken], lines: &[Turn]) -> BTreeMap<String, Spoken> {
        let known = lines.iter().filter(|line| line.key != assign::UNKNOWN);
        let now: Vec<Spoken> = known.map(|line| Spoken { key: line.key.clone(), name: None, person_id: None, mark: None, start: line.start_s, end: line.end_s }).collect();
        names_for(&shared_time(before, &now), before).into_iter().map(|(key, old)| (key.to_string(), old.clone())).collect()
    }

    /// The speaker has no name after this, and nobody says that Tandem has given one.
    pub async fn forget_name(connection: &mut SqliteConnection, meeting_id: &str, key: &str) -> Result<(), sqlx::Error> {
        Self::take_name(connection, meeting_id, key).await.map(|_| ())
    }
}

/// Whose name a speaker has
#[derive(sqlx::FromRow)]
struct Name {
    person_id: Option<String>,
    is_guess: bool,
}

/// Who a speaker was before the user has said something else. Empty without a name
struct Before {
    name: String,
    person_id: Option<String>,
    /// As in `Spoken`
    mark: Option<bool>,
}

/// A speaker who is a person
#[derive(sqlx::FromRow)]
struct Somebody {
    key: String,
    person_id: String,
    /// As in `Spoken`
    mark: Option<bool>,
}

/// Of the user, until there is a real one
pub(crate) const USER_NAME: &str = "You";

/// A remark, and the name of whoever says it
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Spoken {
    pub key: String,
    name: Option<String>,
    pub person_id: Option<String>,
    /// There if Tandem has given the name, and true if it stands in place of "You"
    mark: Option<bool>,
    start: f64,
    end: f64,
}

impl Spoken {
    /// Whether the voice can say who it is, because the user has not. A name of Tandem is only looked at again if this
    /// person is one of those whose voice is `known`.
    pub fn is_open(&self, known: &BTreeSet<String>) -> bool {
        let is_compared = |person: &String| self.mark.is_some() && known.contains(person);
        self.name.is_none() || self.is_you() || self.person_id.as_ref().is_some_and(is_compared)
    }

    /// Whether the name is "You", or one of Tandem in its place
    pub fn is_user(&self) -> bool {
        self.is_you() || self.mark == Some(true)
    }

    /// Nobody can tell whether the user has typed it, so it counts as the one of `name_user`.
    fn is_you(&self) -> bool {
        self.name.as_deref() == Some(USER_NAME) && self.person_id.is_none()
    }
}

/// Part of what somebody said before that has to be found again
const ENOUGH: f64 = 0.3;

/// A name goes on to the one speaker who took over most of its time, and only if nobody else took more of that speaker.
/// One wrong name is worse than a missing one: someone new can have a second of an old remark. Gives an old remark of
/// everybody who has a name now, by the new key.
fn names_for<'a>(shared: &SharedTime<'a>, before: &'a [Spoken]) -> BTreeMap<&'a str, &'a Spoken> {
    let longest = |matches: &dyn Fn(&(&str, &str)) -> bool| {
        shared.iter().filter(|(pair, _)| matches(pair)).max_by(|a, b| a.1.total_cmp(b.1)).map(|(pair, _)| *pair)
    };
    let mut names = BTreeMap::new();
    for (pair @ (old, new), seconds) in shared {
        let said: f64 = before.iter().filter(|spoken| spoken.key == *old).map(|spoken| spoken.end - spoken.start).sum();
        let is_match = longest(&|(known, _)| known == old) == Some(*pair) && longest(&|(_, known)| known == new) == Some(*pair);
        let known = before.iter().find(|spoken| spoken.key == *old && spoken.name.is_some());
        if let (true, Some(known)) = (is_match && *seconds >= said * ENOUGH, known) {
            names.insert(*new, known);
        }
    }
    names
}

/// The seconds in which an old and a new speaker have both spoken, by their keys
type SharedTime<'a> = BTreeMap<(&'a str, &'a str), f64>;

fn shared_time<'a>(before: &'a [Spoken], now: &'a [Spoken]) -> SharedTime<'a> {
    let mut shared = SharedTime::new();
    for new in now {
        for old in before {
            let seconds = new.end.min(old.end) - new.start.max(old.start);
            if seconds > 0.0 {
                *shared.entry((&old.key, &new.key)).or_default() += seconds;
            }
        }
    }
    shared
}

/// Whom an old answer is about after a new search, if anybody. The mark of a name goes on with the name, and a question is
/// asked anew. A refusal goes to whoever has most of the time, even if that is little: a name that was refused must not come
/// back. Only a name that the user has given is stronger.
fn new_key<'a>(answer: &Answer, all: &[Answer], names: &BTreeMap<&'a str, &'a Spoken>, shared: &SharedTime<'a>) -> Option<&'a str> {
    let is_of = |answer: &Answer, old: &Spoken| old.key == answer.speaker_key && old.person_id.as_ref() == Some(&answer.person_id);
    match answer.state {
        State::Named => names.iter().find(|(_, old)| is_of(answer, old)).map(|(key, _)| *key),
        State::Ask => None,
        State::Refused => {
            let (_, key) = shared.iter().filter(|((old, _), _)| *old == answer.speaker_key).max_by(|a, b| a.1.total_cmp(b.1)).map(|(pair, _)| *pair)?;
            let is_guess = |old: &Spoken| all.iter().any(|mark| mark.state == State::Named && is_of(mark, old));
            let is_given = names.get(key).is_some_and(|old| old.person_id.as_ref() == Some(&answer.person_id) && !is_guess(old));
            (!is_given).then_some(key)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::task::made_up::{owners, put_task};
    use crate::database::repositories::voice::made_up::{add_answers, add_names, add_sample, answer, answers, put_together, samples, say_who};

    async fn meeting() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('m', 'Test', '', '')")
            .execute(&pool)
            .await
            .unwrap();
        for (i, (speaker, seconds)) in
            [(Some("spk_0"), 5.0), (Some("spk_1"), 3.0), (Some("spk_0"), 2.0), (None, 1.0), (Some("spk_2"), 4.0)]
                .into_iter()
                .enumerate()
        {
            sqlx::query(
                "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, duration, speaker)
                 VALUES (?, 'm', 'text', '', ?, ?, ?)",
            )
            .bind(i.to_string())
            .bind(i as f64 * 10.0)
            .bind(seconds)
            .bind(speaker)
            .execute(&pool)
            .await
            .unwrap();
        }
        pool
    }

    /// As the user types it
    async fn name(pool: &SqlitePool, meeting: &str, key: &str, name: &str) {
        let _ = say_who(pool, meeting, key, &Who::Name { name: name.into() }).await.unwrap();
    }

    async fn name_new(pool: &SqlitePool, meeting: &str, key: &str, name: &str) {
        let _ = say_who(pool, meeting, key, &Who::New { name: name.into() }).await.unwrap();
    }

    /// With one line each of spk_0, spk_1 and spk_2
    async fn add_meeting(pool: &SqlitePool, id: &str, begun: &str) {
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, 'Test', ?, '')").bind(id).bind(begun).execute(pool).await.unwrap();
        for index in 0..3 {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, duration, speaker) VALUES (?, ?, 'text', '', ?, 1, ?)")
                .bind(format!("{id}-{index}")).bind(id).bind(index).bind(format!("spk_{index}")).execute(pool).await.unwrap();
        }
    }

    async fn person_of(pool: &SqlitePool, meeting: &str, key: &str) -> Option<String> {
        SpeakersRepository::list(pool, meeting).await.unwrap().into_iter().find(|speaker| speaker.key == key).unwrap().person_id
    }

    async fn name_of(pool: &SqlitePool, meeting: &str, key: &str) -> Option<String> {
        SpeakersRepository::list(pool, meeting).await.unwrap().into_iter().find(|speaker| speaker.key == key).unwrap().name
    }

    /// Of the lines of a meeting, in their order
    async fn keys_of(pool: &SqlitePool, meeting: &str) -> Vec<Option<String>> {
        sqlx::query_scalar("SELECT speaker FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time").bind(meeting).fetch_all(pool).await.unwrap()
    }

    async fn people(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_scalar("SELECT name FROM people ORDER BY name").fetch_all(pool).await.unwrap()
    }

    async fn labels(pool: &SqlitePool) -> Vec<(String, f64)> {
        let speakers = SpeakersRepository::list(pool, "m").await.unwrap();
        speakers.iter().map(|speaker| (speaker.label(), speaker.seconds)).collect()
    }

    fn named(values: &[(&str, f64)]) -> Vec<(String, f64)> {
        values.iter().map(|(label, seconds)| (label.to_string(), *seconds)).collect()
    }

    #[tokio::test]
    async fn speakers_are_listed_in_order_with_default_names() {
        let pool = meeting().await;
        assert_eq!(labels(&pool).await, named(&[("Speaker 1", 7.0), ("Speaker 2", 3.0), ("Speaker 3", 4.0)]));
        assert!(SpeakersRepository::list(&pool, "other").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_speaker_can_be_named_renamed_and_reset() {
        let pool = meeting().await;
        name(&pool, "m", "spk_1", " Anna ").await;
        assert_eq!(labels(&pool).await[1].0, "Anna");
        name(&pool, "m", "spk_1", "Maria").await;
        assert_eq!(labels(&pool).await[1].0, "Maria");
        name(&pool, "m", "spk_1", " ").await;
        assert_eq!(labels(&pool).await[1].0, "Speaker 2");
    }

    #[tokio::test]
    async fn a_name_links_to_the_person_who_has_it() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        name(&pool, "m", "spk_0", "Anna").await;
        name(&pool, "m", "spk_1", "Анна").await;
        name(&pool, "n", "spk_0", " anna ").await;
        name(&pool, "n", "spk_1", "анна").await;
        assert!(person_of(&pool, "m", "spk_0").await.is_some());
        assert_eq!(person_of(&pool, "n", "spk_0").await, person_of(&pool, "m", "spk_0").await);
        assert_eq!(person_of(&pool, "n", "spk_1").await, person_of(&pool, "m", "spk_1").await);
        // The name is written as that person has it
        assert_eq!(name_of(&pool, "n", "spk_0").await.as_deref(), Some("Anna"));
        assert_eq!(name_of(&pool, "n", "spk_1").await.as_deref(), Some("Анна"));
        assert_eq!(people(&pool).await, ["Anna", "Анна"]);

        // Whoever has exactly this name comes first, also if the other one was seen later
        add_meeting(&pool, "later", "2026-12-21T09:00:00Z").await;
        name_new(&pool, "later", "spk_0", "ANNA").await;
        name(&pool, "m", "spk_2", "ANNA").await;
        assert_eq!(person_of(&pool, "m", "spk_2").await, person_of(&pool, "later", "spk_0").await);
        name(&pool, "later", "spk_1", "Anna").await;
        assert_eq!(person_of(&pool, "later", "spk_1").await, person_of(&pool, "m", "spk_0").await);
    }

    #[tokio::test]
    async fn of_two_people_with_one_name_the_last_seen_is_taken() {
        let pool = meeting().await;
        // Older versions wrote the time in another way: as text the first one would be the later one
        add_meeting(&pool, "morning", "2026-12-20T09:00:00Z").await;
        add_meeting(&pool, "noon", "2026-12-20 12:00:00").await;
        add_meeting(&pool, "now", "2026-12-28T09:00:00Z").await;
        name(&pool, "morning", "spk_0", "Anna").await;
        name_new(&pool, "noon", "spk_0", "Anna").await;
        // Nobody has ever met her, and her ID is the first and her entry the newest one
        sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES ('', 'Anna', '9999', '9999')").execute(&pool).await.unwrap();
        name(&pool, "now", "spk_0", "Anna").await;
        assert_eq!(person_of(&pool, "now", "spk_0").await, person_of(&pool, "noon", "spk_0").await);

        // The other one, as soon as she was seen later
        add_meeting(&pool, "evening", "2026-12-29 18:00:00").await;
        add_meeting(&pool, "last", "2026-12-30T09:00:00Z").await;
        let first = person_of(&pool, "morning", "spk_0").await;
        let _ = say_who(&pool, "evening", "spk_0", &Who::Person { id: first.clone().unwrap() }).await.unwrap();
        name(&pool, "last", "spk_0", "anna").await;
        assert_eq!(person_of(&pool, "last", "spk_0").await, first);
    }

    #[tokio::test]
    async fn somebody_new_can_have_a_known_name() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        name(&pool, "m", "spk_0", "Anna").await;
        let first = person_of(&pool, "m", "spk_0").await;
        name_new(&pool, "n", "spk_0", " Anna ").await;
        assert_eq!(people(&pool).await, ["Anna", "Anna"]);
        assert_eq!(person_of(&pool, "m", "spk_0").await, first);
        let second = person_of(&pool, "n", "spk_0").await;
        assert!(second.is_some() && second != first);

        // Both in one meeting stay two speakers, also if a name is saved again as it was
        name_new(&pool, "n", "spk_1", "Anna").await;
        let third = person_of(&pool, "n", "spk_1").await;
        for key in ["spk_0", "spk_1", "spk_0"] {
            name(&pool, "n", key, "Anna").await;
        }
        assert_eq!((person_of(&pool, "n", "spk_0").await, person_of(&pool, "n", "spk_1").await), (second, third));
    }

    #[tokio::test]
    async fn the_second_speaker_with_a_person_of_the_meeting_joins_the_first() {
        let pool = meeting().await;
        name(&pool, "m", "spk_0", "Anna").await;
        name(&pool, "m", "spk_2", "Boris").await;
        name(&pool, "m", "spk_2", "anna").await;
        let key = |key: &str| Some(key.to_string());
        assert_eq!(keys_of(&pool, "m").await, [key("spk_0"), key("spk_1"), key("spk_0"), None, key("spk_0")]);
        assert_eq!(labels(&pool).await, named(&[("Anna", 11.0), ("Speaker 2", 3.0)]));
        let anna = person_of(&pool, "m", "spk_0").await;
        // Chosen from the people it is the same
        let _ = say_who(&pool, "m", "spk_1", &Who::Person { id: anna.clone().unwrap() }).await.unwrap();
        assert_eq!(labels(&pool).await, named(&[("Anna", 14.0)]));
        assert_eq!(person_of(&pool, "m", "spk_0").await, anna);
        let rows: Vec<String> = sqlx::query_scalar("SELECT speaker_key FROM meeting_speakers").fetch_all(&pool).await.unwrap();
        assert_eq!(rows, ["spk_0"]);
    }

    #[tokio::test]
    async fn two_speakers_who_are_one_person_already_stay_two() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        name(&pool, "m", "spk_0", "Anna").await;
        let anna = person_of(&pool, "m", "spk_0").await.unwrap();
        // As in a meeting that was continued
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id) VALUES ('n', 'spk_1', 'Anna', ?1), ('n', 'spk_2', 'Anna', ?1)")
            .bind(&anna).execute(&pool).await.unwrap();
        name(&pool, "n", "spk_2", "Anna").await;
        let _ = say_who(&pool, "n", "spk_1", &Who::Person { id: anna.clone() }).await.unwrap();
        assert_eq!(SpeakersRepository::list(&pool, "n").await.unwrap().len(), 3);
        // A third one joins whoever spoke first
        name(&pool, "n", "spk_0", "Anna").await;
        let key = |key: &str| Some(key.to_string());
        assert_eq!(keys_of(&pool, "n").await, [key("spk_1"), key("spk_1"), key("spk_2")]);
    }

    /// Speakers and their people as they are in the database, without a name that was given here
    async fn add_people(pool: &SqlitePool, meeting: &str, people: &[(&str, &str)]) {
        for (key, person) in people {
            sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES (?, 'Anna', '', '')").bind(person).execute(pool).await.unwrap();
            sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name, person_id) VALUES (?, ?, 'Anna', ?)")
                .bind(meeting).bind(key).bind(person).execute(pool).await.unwrap();
        }
    }

    #[tokio::test]
    async fn a_name_that_was_not_changed_joins_nobody() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        let before = keys_of(&pool, "n").await;
        add_people(&pool, "n", &[("spk_0", "a")]).await;
        // As after a person was deleted
        sqlx::query("INSERT INTO meeting_speakers (meeting_id, speaker_key, display_name) VALUES ('n', 'spk_1', 'Anna'), ('n', 'spk_2', ' Anna')").execute(&pool).await.unwrap();
        name(&pool, "n", "spk_1", "Anna").await;
        name(&pool, "n", "spk_2", "ANNA ").await;
        assert_eq!(keys_of(&pool, "n").await, before);
        for key in ["spk_0", "spk_1", "spk_2"] {
            assert_eq!((name_of(&pool, "n", key).await.as_deref(), person_of(&pool, "n", key).await.as_deref()), (Some("Anna"), Some("a")));
        }
    }

    #[tokio::test]
    async fn other_capitals_do_not_make_somebody_else_of_a_speaker() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        let before = keys_of(&pool, "n").await;
        // Two people, and neither was in another meeting
        add_people(&pool, "n", &[("spk_0", "a"), ("spk_1", "b")]).await;
        name(&pool, "n", "spk_0", "anna").await;
        name(&pool, "n", "spk_1", "ANNA").await;
        assert_eq!(keys_of(&pool, "n").await, before);
        assert_eq!(person_of(&pool, "n", "spk_0").await.as_deref(), Some("a"));
        assert_eq!(person_of(&pool, "n", "spk_1").await.as_deref(), Some("b"));
    }

    #[tokio::test]
    async fn whoever_is_in_the_meeting_comes_before_the_last_seen() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        add_meeting(&pool, "newer", "2026-12-28T09:00:00Z").await;
        // The IDs are in another order than the first words. Nobody speaks as spk_9
        add_people(&pool, "n", &[("spk_0", "c"), ("spk_1", "b"), ("spk_9", "a")]).await;
        add_people(&pool, "newer", &[("spk_0", "d")]).await;
        name(&pool, "n", "spk_2", "anna").await;
        let key = |key: &str| Some(key.to_string());
        assert_eq!(keys_of(&pool, "n").await, [key("spk_0"), key("spk_1"), key("spk_0")]);
        assert_eq!(person_of(&pool, "n", "spk_0").await.as_deref(), Some("c"));
        // In a meeting without an Anna it is still the last seen
        name(&pool, "m", "spk_0", "anna").await;
        assert_eq!(person_of(&pool, "m", "spk_0").await.as_deref(), Some("d"));
    }

    #[tokio::test]
    async fn nobody_and_service_names_have_no_person() {
        let pool = meeting().await;
        name(&pool, "m", "spk_0", "Anna").await;
        name(&pool, "m", "spk_2", "Boris").await;
        let _ = say_who(&pool, "m", "spk_2", &Who::Nobody).await.unwrap();
        let rows: Vec<String> = sqlx::query_scalar("SELECT speaker_key FROM meeting_speakers").fetch_all(&pool).await.unwrap();
        assert_eq!(rows, ["spk_0"]);

        name(&pool, "m", "spk_0", "You").await;
        name_new(&pool, "m", "spk_2", " Speaker 7 ").await;
        let speakers = SpeakersRepository::list(&pool, "m").await.unwrap();
        let known: Vec<_> = speakers.iter().map(|speaker| (speaker.name.as_deref(), speaker.person_id.as_deref())).collect();
        assert_eq!(known, [(Some("You"), None), (None, None), (Some("Speaker 7"), None)]);
        // Whoever had a name is still known
        assert_eq!(people(&pool).await, ["Anna", "Boris"]);
    }

    #[tokio::test]
    async fn a_name_stays_if_the_chosen_person_is_gone() {
        let pool = meeting().await;
        name(&pool, "m", "spk_0", "Anna").await;
        let before = SpeakersRepository::list(&pool, "m").await.unwrap();
        assert!(matches!(say_who(&pool, "m", "spk_0", &Who::Person { id: "gone".into() }).await, Err(sqlx::Error::RowNotFound)));
        assert_eq!(SpeakersRepository::list(&pool, "m").await.unwrap(), before);
    }

    #[test]
    fn the_interface_can_say_who_it_is() {
        let who = |json: &str| serde_json::from_str::<Who>(json).unwrap();
        assert_eq!(who(r#"{"kind":"name","name":"Anna"}"#), Who::Name { name: "Anna".into() });
        assert_eq!(who(r#"{"kind":"person","id":"a"}"#), Who::Person { id: "a".into() });
        assert_eq!(who(r#"{"kind":"new","name":"Anna"}"#), Who::New { name: "Anna".into() });
        assert_eq!(who(r#"{"kind":"nobody"}"#), Who::Nobody);
        assert_eq!(serde_json::from_str::<Vec<Reply>>(r#"["yes","both","no"]"#).unwrap(), [Reply::Yes, Reply::Both, Reply::No]);
    }

    #[tokio::test]
    async fn merging_moves_the_text_and_keeps_a_name() {
        let pool = meeting().await;
        name(&pool, "m", "spk_2", "Anna").await;
        let anna = person_of(&pool, "m", "spk_2").await;
        let _ = put_together(&pool, "m", "spk_2", "spk_0").await.unwrap();
        assert_eq!(labels(&pool).await, named(&[("Anna", 11.0), ("Speaker 2", 3.0)]));
        assert!(anna.is_some() && person_of(&pool, "m", "spk_0").await == anna);

        name(&pool, "m", "spk_1", "Boris").await;
        let _ = put_together(&pool, "m", "spk_1", "spk_0").await.unwrap();
        assert_eq!(labels(&pool).await, named(&[("Anna", 14.0)]));
        assert_eq!(person_of(&pool, "m", "spk_0").await, anna);
        let _ = put_together(&pool, "m", "spk_0", "spk_0").await.unwrap();
        assert_eq!(labels(&pool).await.len(), 1);
    }

    #[tokio::test]
    async fn a_new_transcription_keeps_the_names_of_those_who_speak_at_the_same_times() {
        let pool = meeting().await;
        sqlx::query("UPDATE transcripts SET audio_end_time = audio_start_time + duration").execute(&pool).await.unwrap();
        // At 0-5 and 20-22, and at 40-44. The one at 10-13 has no name.
        name(&pool, "m", "spk_0", "Anna").await;
        name(&pool, "m", "spk_2", "Boris").await;
        let people = [person_of(&pool, "m", "spk_0").await, None, person_of(&pool, "m", "spk_2").await, None];
        let mut connection = pool.acquire().await.unwrap();
        let before = SpeakersRepository::spoken(&mut connection, "m").await.unwrap();
        sqlx::query("DELETE FROM transcripts").execute(&mut *connection).await.unwrap();
        // The keys are in another order, the borders are a little different, and there is someone new at the end
        for (i, (speaker, start, end)) in
            [("spk_1", 0.2, 5.3), ("spk_0", 9.8, 13.0), ("spk_1", 20.0, 21.5), ("spk_2", 21.5, 22.0), ("spk_2", 40.0, 44.0), ("spk_3", 50.0, 90.0)]
                .into_iter()
                .enumerate()
        {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, 'm', 'text', '', ?, ?, 1, ?)")
                .bind(i.to_string()).bind(start).bind(end).bind(speaker).execute(&mut *connection).await.unwrap();
        }
        SpeakersRepository::carry_names(&mut connection, "m", &before).await.unwrap();
        drop(connection);
        let names: Vec<String> = labels(&pool).await.into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["Anna", "Speaker 1", "Boris", "Speaker 4"]);
        let people_now: Vec<_> = SpeakersRepository::list(&pool, "m").await.unwrap().into_iter().map(|speaker| speaker.person_id).collect();
        assert!(people[0].is_some() && people[2].is_some());
        assert_eq!(people_now, people);
    }

    #[tokio::test]
    async fn the_user_is_called_you_until_there_is_a_name() {
        let pool = meeting().await;
        name(&pool, "m", "spk_1", "Anna").await;
        let mut connection = pool.acquire().await.unwrap();
        for key in ["spk_0", "spk_1"] {
            SpeakersRepository::name_user(&mut connection, "m", key).await.unwrap();
        }
        drop(connection);
        assert_eq!(labels(&pool).await, named(&[("You", 7.0), ("Anna", 3.0), ("Speaker 3", 4.0)]));
        assert_eq!(person_of(&pool, "m", "spk_0").await, None);
    }

    #[tokio::test]
    async fn several_people_at_one_microphone_are_not_the_user() {
        let pool = meeting().await;
        sqlx::query("UPDATE transcripts SET audio_end_time = audio_start_time + duration").execute(&pool).await.unwrap();
        name(&pool, "m", "spk_1", "Anna").await;
        let mut connection = pool.acquire().await.unwrap();
        SpeakersRepository::name_user(&mut connection, "m", "spk_0").await.unwrap();
        let mut before = SpeakersRepository::spoken(&mut connection, "m").await.unwrap();
        // The next time all voices are compared
        SpeakersRepository::carry_names(&mut connection, "m", &before).await.unwrap();
        let names = |connection: sqlx::pool::PoolConnection<sqlx::Sqlite>| { drop(connection); labels(&pool) };
        assert_eq!(names(connection).await, named(&[("You", 7.0), ("Anna", 3.0), ("Speaker 3", 4.0)]));
        SpeakersRepository::forget_user(&mut before);
        let mut connection = pool.acquire().await.unwrap();
        SpeakersRepository::carry_names(&mut connection, "m", &before).await.unwrap();
        assert_eq!(names(connection).await, named(&[("Speaker 1", 7.0), ("Anna", 3.0), ("Speaker 3", 4.0)]));
    }

    /// Who speaks in the made-up meeting. Those who are "you" have this name, and no person.
    async fn meeting_of(names: &[(&str, &str)]) -> SqlitePool {
        let pool = meeting().await;
        sqlx::query("UPDATE transcripts SET audio_end_time = audio_start_time + duration").execute(&pool).await.unwrap();
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        for id in ["anna", "boris"] {
            sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES (?1, upper(substr(?1, 1, 1)) || substr(?1, 2), '', '')").bind(id).execute(&pool).await.unwrap();
        }
        for (key, person) in names {
            if *person == "you" {
                SpeakersRepository::name_user(&mut *pool.acquire().await.unwrap(), "m", key).await.unwrap();
            } else {
                add_names(&pool, "m", &[(key, person)]).await;
            }
        }
        // One of Anna from this meeting, and two that no correction here is about
        for (id, person, meeting) in [("here", "anna", "m"), ("there", "anna", "n"), ("other", "boris", "m")] {
            add_sample(&pool, id, person, meeting, 1).await;
        }
        pool
    }

    /// Whether the sample of Anna from this meeting is gone, and only that one
    async fn is_lost(pool: &SqlitePool, gone: Gone) -> bool {
        let left = samples(pool).await;
        if gone == Gone::default() {
            assert_eq!(left, ["anna: here", "anna: there", "boris: other"]);
            return false;
        }
        assert_eq!((gone, left), (Gone(vec!["here".to_string()]), vec!["anna: there".to_string(), "boris: other".to_string()]));
        true
    }

    fn person(id: &str) -> Who {
        Who::Person { id: id.into() }
    }

    fn typed(name: &str) -> Who {
        Who::Name { name: name.into() }
    }

    #[tokio::test]
    async fn a_sample_goes_with_a_correction() {
        let others = [person("boris"), typed("Boris"), typed("Carol"), Who::New { name: "Anna".into() }, typed("You"), Who::Nobody, typed(" ")];
        // Also if somebody else there is Anna too: the sample was made of both
        for names in [&[("spk_0", "anna")][..], &[("spk_0", "anna"), ("spk_1", "boris")], &[("spk_0", "anna"), ("spk_2", "anna")]] {
            for who in &others {
                let pool = meeting_of(names).await;
                let gone = say_who(&pool, "m", "spk_0", who).await.unwrap();
                assert!(is_lost(&pool, gone).await, "{names:?} {who:?}");
            }
            // She is still the same
            for who in [person("anna"), typed("Anna"), typed("anna ")] {
                let pool = meeting_of(names).await;
                let gone = say_who(&pool, "m", "spk_0", &who).await.unwrap();
                assert!(!is_lost(&pool, gone).await, "{names:?} {who:?}");
            }
        }
        // Somebody who was nobody until now is Anna too
        let pool = meeting_of(&[("spk_0", "anna")]).await;
        let gone = say_who(&pool, "m", "spk_1", &person("anna")).await.unwrap();
        assert!(!is_lost(&pool, gone).await);
        // A choice that fails changes nothing
        let pool = meeting_of(&[("spk_0", "anna")]).await;
        assert!(say_who(&pool, "m", "spk_0", &person("gone")).await.is_err());
        assert!(!is_lost(&pool, Gone::default()).await);
    }

    #[tokio::test]
    async fn a_sample_goes_if_two_speakers_were_not_one_person() {
        // The names, who becomes whom, and whether the sample of Anna goes
        let cases: [(&[(&str, &str)], [&str; 2], bool); 9] = [
            (&[("spk_0", "anna"), ("spk_1", "boris")], ["spk_0", "spk_1"], true),
            (&[("spk_0", "anna"), ("spk_1", "you")], ["spk_0", "spk_1"], true),
            (&[("spk_0", "anna"), ("spk_1", "boris"), ("spk_2", "anna")], ["spk_0", "spk_1"], true),
            // Her name goes on to a speaker without one
            (&[("spk_0", "anna")], ["spk_0", "spk_1"], false),
            // Both are Anna
            (&[("spk_0", "anna"), ("spk_1", "anna")], ["spk_0", "spk_1"], false),
            // She stays, and gets more to say
            (&[("spk_0", "anna"), ("spk_1", "you")], ["spk_1", "spk_0"], false),
            (&[("spk_0", "anna")], ["spk_1", "spk_0"], false),
            (&[("spk_0", "anna"), ("spk_1", "you")], ["spk_1", "spk_2"], false),
            (&[("spk_0", "anna")], ["spk_0", "spk_0"], false),
        ];
        for (names, [from, into], expected) in cases {
            let pool = meeting_of(names).await;
            let gone = put_together(&pool, "m", from, into).await.unwrap();
            assert_eq!(is_lost(&pool, gone).await, expected, "{names:?} {from} {into}");
        }
    }

    #[tokio::test]
    async fn a_wrong_name_of_tandem_takes_the_sample_unless_the_user_has_named_somebody_so() {
        // The sample is made of those whom the user has named. Without them it is from before a search, and nobody knows of whom.
        let cases: [(&[(&str, &str)], &[&str], bool); 3] = [
            (&[("spk_0", "anna"), ("spk_1", "boris")], &[], true),
            (&[("spk_0", "anna"), ("spk_1", "boris"), ("spk_2", "anna")], &["m spk_2 named anna"], true),
            (&[("spk_0", "anna"), ("spk_1", "boris"), ("spk_2", "anna")], &[], false),
        ];
        for (names, others, expected) in cases {
            for is_merged in [false, true] {
                let pool = meeting_of(names).await;
                add_answers(&pool, &["m spk_0 named anna"]).await;
                add_answers(&pool, others).await;
                let gone = if is_merged {
                    put_together(&pool, "m", "spk_0", "spk_1").await.unwrap()
                } else {
                    say_who(&pool, "m", "spk_0", &Who::Nobody).await.unwrap()
                };
                assert_eq!(is_lost(&pool, gone).await, expected, "{names:?} {others:?} {is_merged}");
                let refused: &[&str] = if is_merged { &[] } else { &["m spk_0 refused anna"] };
                assert_eq!(answers(&pool).await, [refused, others].concat());
            }
        }
    }

    /// Everybody in the made-up meeting: the number, who it is and the seconds. A person is there with the ID, or as "new
    /// Anna", and a dash is a speaker without a name.
    async fn who_speaks(pool: &SqlitePool) -> String {
        let speakers = SpeakersRepository::list(pool, "m").await.unwrap();
        let who = |speaker: &MeetingSpeaker| match (&speaker.person_id, &speaker.name) {
            (Some(id), Some(name)) if id.starts_with("person-") => format!("new {name}"),
            (Some(id), _) => id.clone(),
            (None, name) => name.clone().unwrap_or("-".into()),
        };
        speakers.iter().map(|speaker| format!("{} {} {}", &speaker.key[4..], who(speaker), speaker.seconds)).collect::<Vec<_>>().join(", ")
    }

    /// The IDs of the samples that are gone. All others are still there.
    async fn lost(pool: &SqlitePool, gone: Gone) -> String {
        let is_left = |sample: &&str| !gone.0.iter().any(|id| sample.ends_with(&format!(": {id}")));
        assert_eq!(samples(pool).await, ["anna: here", "anna: there", "boris: other"].into_iter().filter(is_left).collect::<Vec<_>>());
        gone.0.join(" ")
    }

    /// Of another speaker and of another meeting. Nothing that is said about spk_1 changes them.
    const ELSEWHERE: [&str; 2] = ["m spk_2 refused boris", "n spk_1 ask anna"];

    fn and_elsewhere(about: &[&str]) -> Vec<String> {
        let mut all: Vec<String> = [about, &ELSEWHERE].concat().into_iter().map(str::to_string).collect();
        all.sort();
        all
    }

    #[tokio::test]
    async fn the_user_says_whether_tandem_is_right() {
        // Names and answers before, what the user says about spk_1 and Anna, then who speaks, the answers and the lost sample
        type Case<'a> = (&'a [(&'a str, &'a str)], &'a [&'a str], Reply, &'a str, &'a [&'a str], &'a str);
        let one = &[("spk_1", "anna")][..];
        let other = &[("spk_0", "anna")][..];
        let two = &[("spk_0", "anna"), ("spk_1", "anna")][..];
        let cases: [Case<'_>; 16] = [
            (&[], &["m spk_1 ask anna"], Reply::Yes, "0 - 7, 1 anna 3, 2 - 4", &[], ""),
            (one, &["m spk_1 named anna"], Reply::Yes, "0 - 7, 1 anna 3, 2 - 4", &[], ""),
            (one, &["m spk_1 named anna user"], Reply::Yes, "0 - 7, 1 anna 3, 2 - 4", &[], ""),
            (&[], &["m spk_1 ask anna"], Reply::No, "0 - 7, 1 - 3, 2 - 4", &["m spk_1 refused anna"], ""),
            (one, &["m spk_1 named anna"], Reply::No, "0 - 7, 1 - 3, 2 - 4", &["m spk_1 refused anna"], "here"),
            (one, &["m spk_1 named anna user"], Reply::No, "0 - 7, 1 You 3, 2 - 4", &["m spk_1 refused anna"], "here"),
            // The user has named somebody else so, and the sample is of that one
            (two, &["m spk_1 named anna"], Reply::No, "0 anna 7, 1 - 3, 2 - 4", &["m spk_1 refused anna"], ""),
            (two, &["m spk_0 named anna", "m spk_1 named anna"], Reply::No, "0 anna 7, 1 - 3, 2 - 4", &["m spk_0 named anna", "m spk_1 refused anna"], "here"),
            // As in a meeting that was continued: a yes to one says nothing about the other
            (two, &["m spk_0 named anna", "m spk_1 named anna"], Reply::Yes, "0 anna 7, 1 anna 3, 2 - 4", &["m spk_0 named anna"], ""),
            // A refusal of somebody else stays
            (&[], &["m spk_1 ask anna", "m spk_1 refused boris"], Reply::Yes, "0 - 7, 1 anna 3, 2 - 4", &["m spk_1 refused boris"], ""),
            // Anna is another speaker already
            (other, &["m spk_1 ask anna"], Reply::Both, "0 anna 10, 2 - 4", &[], ""),
            (other, &["m spk_0 named anna", "m spk_1 ask anna"], Reply::Both, "0 anna 10, 2 - 4", &[], ""),
            (other, &["m spk_0 named anna user", "m spk_1 ask anna", "m spk_1 refused boris"], Reply::Both, "0 anna 10, 2 - 4", &["m spk_0 refused boris"], ""),
            (other, &["m spk_1 ask anna"], Reply::No, "0 anna 7, 1 - 3, 2 - 4", &["m spk_1 refused anna"], ""),
            (other, &["m spk_0 named anna", "m spk_1 ask anna"], Reply::No, "0 anna 7, 1 - 3, 2 - 4", &["m spk_0 named anna", "m spk_1 refused anna"], ""),
            // Two are. The one whom the user has named so comes first, although the other one speaks before.
            (&[("spk_0", "anna"), ("spk_2", "anna")], &["m spk_0 named anna", "m spk_1 ask anna"], Reply::Both, "0 anna 7, 2 anna 7", &["m spk_0 named anna"], ""),
        ];
        for (names, before, reply, speakers, after, sample) in cases {
            let pool = meeting_of(names).await;
            add_answers(&pool, before).await;
            add_answers(&pool, &ELSEWHERE).await;
            let gone = answer(&pool, "m", "spk_1", "anna", reply).await.unwrap();
            assert!(gone.is_some(), "{names:?} {before:?} {reply:?}");
            assert_eq!((who_speaks(&pool).await.as_str(), answers(&pool).await), (speakers, and_elsewhere(after)), "{names:?} {before:?} {reply:?}");
            assert_eq!(lost(&pool, gone.unwrap()).await, sample, "{names:?} {before:?} {reply:?}");
        }
    }

    #[tokio::test]
    async fn an_answer_that_does_not_fit_any_more_changes_nothing() {
        let all = &[Reply::Yes, Reply::Both, Reply::No][..];
        // Names and answers before, and what the user says about spk_1 and Anna
        let cases: [(&[(&str, &str)], &[&str], &[Reply]); 14] = [
            (&[], &[], all),
            (&[], &["m spk_1 refused anna"], all),
            (&[("spk_1", "anna")], &[], all),
            // The key means somebody else by now
            (&[], &["m spk_0 ask anna", "m spk_1 ask boris"], all),
            (&[("spk_0", "anna"), ("spk_1", "boris")], &["m spk_0 named anna", "m spk_1 named boris"], all),
            // The speaker has another name
            (&[("spk_1", "boris")], &["m spk_1 ask anna"], all),
            (&[("spk_1", "you")], &["m spk_1 ask anna"], all),
            (&[("spk_1", "boris")], &["m spk_1 named anna"], all),
            // Anna is another speaker by now
            (&[("spk_0", "anna")], &["m spk_1 ask anna"], &[Reply::Yes]),
            (&[("spk_0", "anna")], &["m spk_0 named anna", "m spk_1 ask anna"], &[Reply::Yes]),
            // She is not, or says nothing
            (&[], &["m spk_1 ask anna"], &[Reply::Both]),
            (&[("spk_9", "anna")], &["m spk_1 ask anna"], &[Reply::Both]),
            // Nobody has asked whether both are Anna
            (&[("spk_1", "anna")], &["m spk_1 named anna"], &[Reply::Both]),
            (&[("spk_0", "anna"), ("spk_1", "anna")], &["m spk_1 named anna"], &[Reply::Both]),
        ];
        for (names, before, replies) in cases {
            let pool = meeting_of(names).await;
            add_answers(&pool, before).await;
            add_answers(&pool, &ELSEWHERE).await;
            let speakers = who_speaks(&pool).await;
            for reply in replies {
                assert_eq!(answer(&pool, "m", "spk_1", "anna", *reply).await.unwrap(), None, "{names:?} {before:?} {reply:?}");
                assert_eq!((who_speaks(&pool).await, answers(&pool).await), (speakers.clone(), and_elsewhere(before)), "{names:?} {before:?} {reply:?}");
                assert_eq!(lost(&pool, Gone::default()).await, "");
            }
        }
    }

    /// Names and answers before, ways to say who spk_1 is, then who speaks, the answers and the lost samples
    type Naming<'a> = (&'a [(&'a str, &'a str)], &'a [&'a str], Vec<Who>, &'a str, &'a [&'a str], &'a str);

    /// `later` is the name of somebody with this ID who was in a newer meeting than all others
    async fn check_namings(later: Option<&str>, cases: Vec<Naming<'_>>) {
        for (names, before, ways, speakers, after, sample) in cases {
            for who in ways {
                let pool = meeting_of(&[]).await;
                if let Some(name) = later {
                    sqlx::query("INSERT INTO people (id, name, created_at, updated_at) VALUES ('later', ?, '', '')").bind(name).execute(&pool).await.unwrap();
                    add_meeting(&pool, "newest", "2026-12-28T09:00:00Z").await;
                    add_names(&pool, "newest", &[("spk_0", "later")]).await;
                }
                add_names(&pool, "m", names).await;
                add_answers(&pool, before).await;
                add_answers(&pool, &ELSEWHERE).await;
                let gone = say_who(&pool, "m", "spk_1", &who).await.unwrap();
                assert_eq!((who_speaks(&pool).await.as_str(), answers(&pool).await), (speakers, and_elsewhere(after)), "{names:?} {before:?} {who:?}");
                assert_eq!(lost(&pool, gone).await, sample, "{names:?} {before:?} {who:?}");
            }
        }
    }

    #[tokio::test]
    async fn a_name_of_the_user_answers_what_tandem_says() {
        let anna = || vec![person("anna"), typed("Anna"), typed("ANNA ")];
        let boris = || vec![person("boris"), typed("boris")];
        let nobody = || vec![Who::Nobody, typed(" ")];
        let new_anna = || vec![Who::New { name: "Anna".into() }];
        let one = &[("spk_1", "anna")][..];
        let two = &[("spk_0", "anna"), ("spk_1", "anna")][..];
        check_namings(None, vec![
            (&[], &["m spk_1 ask anna"], anna(), "0 - 7, 1 anna 3, 2 - 4", &[], ""),
            (&[], &["m spk_1 ask anna"], boris(), "0 - 7, 1 boris 3, 2 - 4", &["m spk_1 refused anna"], ""),
            (&[], &["m spk_1 ask anna"], vec![typed("Carol")], "0 - 7, 1 new Carol 3, 2 - 4", &["m spk_1 refused anna"], ""),
            (&[], &["m spk_1 ask anna"], new_anna(), "0 - 7, 1 new Anna 3, 2 - 4", &["m spk_1 refused anna"], ""),
            (&[], &["m spk_1 ask anna"], vec![typed("Speaker 7")], "0 - 7, 1 Speaker 7 3, 2 - 4", &["m spk_1 refused anna"], ""),
            // No name is no answer
            (&[], &["m spk_1 ask anna"], nobody(), "0 - 7, 1 - 3, 2 - 4", &["m spk_1 ask anna"], ""),
            // Whoever becomes one with Boris is not Anna either
            (&[("spk_0", "boris")], &["m spk_1 ask anna"], boris(), "0 boris 10, 2 - 4", &["m spk_0 refused anna"], ""),
            // The user has changed their mind
            (&[], &["m spk_1 refused anna", "m spk_1 ask boris"], anna(), "0 - 7, 1 anna 3, 2 - 4", &["m spk_1 refused boris"], ""),
            // The name that Tandem has given, unchanged. It joins nobody.
            (one, &["m spk_1 named anna user"], anna(), "0 - 7, 1 anna 3, 2 - 4", &[], ""),
            (two, &["m spk_1 named anna"], anna(), "0 anna 7, 1 anna 3, 2 - 4", &[], ""),
            (two, &["m spk_0 named anna", "m spk_1 named anna"], anna(), "0 anna 7, 1 anna 3, 2 - 4", &["m spk_0 named anna"], ""),
            // Another one, or none
            (one, &["m spk_1 named anna"], boris(), "0 - 7, 1 boris 3, 2 - 4", &["m spk_1 refused anna"], "here"),
            (one, &["m spk_1 named anna user"], boris(), "0 - 7, 1 boris 3, 2 - 4", &["m spk_1 refused anna"], "here"),
            (one, &["m spk_1 named anna"], new_anna(), "0 - 7, 1 new Anna 3, 2 - 4", &["m spk_1 refused anna"], "here"),
            (one, &["m spk_1 named anna"], nobody(), "0 - 7, 1 - 3, 2 - 4", &["m spk_1 refused anna"], "here"),
            (one, &["m spk_1 named anna user"], [nobody(), vec![typed("You")]].concat(), "0 - 7, 1 You 3, 2 - 4", &["m spk_1 refused anna"], "here"),
            (two, &["m spk_1 named anna"], boris(), "0 anna 7, 1 boris 3, 2 - 4", &["m spk_1 refused anna"], ""),
            (&[("spk_0", "boris"), ("spk_1", "anna")], &["m spk_1 named anna"], boris(), "0 boris 10, 2 - 4", &["m spk_0 refused anna"], "here"),
            // The name was one of the user
            (one, &[], nobody(), "0 - 7, 1 - 3, 2 - 4", &[], "here"),
        ])
        .await;
    }

    #[tokio::test]
    async fn nobody_becomes_one_with_a_speaker_whom_only_tandem_has_named() {
        let anna = || vec![person("anna"), typed("Anna"), typed("ANNA ")];
        let other = &[("spk_0", "anna")][..];
        check_namings(None, vec![
            (other, &["m spk_0 named anna"], anna(), "0 - 7, 1 anna 3, 2 - 4", &["m spk_0 ask anna"], ""),
            (other, &["m spk_0 named anna", "m spk_1 ask anna"], anna(), "0 - 7, 1 anna 3, 2 - 4", &["m spk_0 ask anna"], ""),
            (other, &["m spk_0 named anna user"], anna(), "0 You 7, 1 anna 3, 2 - 4", &[], ""),
            // Tandem was wrong about both
            (&[("spk_0", "anna"), ("spk_1", "boris")], &["m spk_0 named anna", "m spk_1 named boris"], anna(), "0 - 7, 1 anna 3, 2 - 4", &["m spk_0 ask anna", "m spk_1 refused boris"], "other"),
            // As before: the user has named both so. The one of Tandem speaks first.
            (&[("spk_0", "anna"), ("spk_2", "anna")], &["m spk_0 named anna"], anna(), "0 - 7, 2 anna 7", &["m spk_0 ask anna"], ""),
            // Somebody else says nothing about the one of Tandem
            (other, &["m spk_0 named anna"], vec![Who::New { name: "Anna".into() }], "0 anna 7, 1 new Anna 3, 2 - 4", &["m spk_0 named anna"], ""),
        ])
        .await;
    }

    #[tokio::test]
    async fn of_two_people_with_one_name_the_voice_says_who_is_meant() {
        let anna = || vec![typed("Anna"), typed("anna ")];
        check_namings(Some("Anna"), vec![
            // Nothing is said about the voice: whoever was seen last
            (&[], &[], anna(), "0 - 7, 1 later 3, 2 - 4", &[], ""),
            (&[("spk_1", "boris")], &["m spk_1 named boris"], anna(), "0 - 7, 1 later 3, 2 - 4", &["m spk_1 refused boris"], "other"),
            // Whoever is asked about
            (&[], &["m spk_1 ask anna"], anna(), "0 - 7, 1 anna 3, 2 - 4", &[], ""),
            (&[], &["m spk_1 ask later"], anna(), "0 - 7, 1 later 3, 2 - 4", &[], ""),
            // The one of Tandem, unchanged
            (&[("spk_1", "anna")], &["m spk_1 named anna"], anna(), "0 - 7, 1 anna 3, 2 - 4", &[], ""),
            // Not whoever was refused, unless nobody else is left
            (&[], &["m spk_1 refused anna"], anna(), "0 - 7, 1 later 3, 2 - 4", &["m spk_1 refused anna"], ""),
            (&[], &["m spk_1 refused later"], anna(), "0 - 7, 1 anna 3, 2 - 4", &["m spk_1 refused later"], ""),
            (&[], &["m spk_1 refused anna", "m spk_1 refused later"], anna(), "0 - 7, 1 later 3, 2 - 4", &["m spk_1 refused anna"], ""),
            (&[], &["m spk_1 refused anna"], vec![person("anna")], "0 - 7, 1 anna 3, 2 - 4", &[], ""),
            // Tandem has named another speaker so
            (&[("spk_0", "anna")], &["m spk_0 named anna"], anna(), "0 - 7, 1 anna 3, 2 - 4", &["m spk_0 ask anna"], ""),
            (&[("spk_0", "anna")], &["m spk_0 named anna", "m spk_1 refused anna"], anna(), "0 anna 7, 1 later 3, 2 - 4", &["m spk_0 named anna", "m spk_1 refused anna"], ""),
            // The user has
            (&[("spk_0", "later")], &[], anna(), "0 later 10, 2 - 4", &[], ""),
            (&[("spk_0", "later")], &["m spk_1 ask anna"], anna(), "0 later 7, 1 anna 3, 2 - 4", &[], ""),
            (&[("spk_0", "later")], &["m spk_1 refused anna"], anna(), "0 later 10, 2 - 4", &["m spk_0 refused anna"], ""),
            (&[("spk_0", "later")], &["m spk_1 refused later"], anna(), "0 later 7, 1 anna 3, 2 - 4", &["m spk_1 refused later"], ""),
            (&[("spk_0", "anna")], &["m spk_1 refused anna"], anna(), "0 anna 7, 1 later 3, 2 - 4", &["m spk_1 refused anna"], ""),
            (&[("spk_0", "anna")], &["m spk_1 refused anna", "m spk_1 refused later"], anna(), "0 anna 10, 2 - 4", &["m spk_0 refused later"], ""),
            // One of the user and one of Tandem, who speaks first
            (&[("spk_0", "anna"), ("spk_2", "later")], &["m spk_0 named anna"], anna(), "0 anna 7, 2 later 7", &["m spk_0 named anna"], ""),
        ])
        .await;
    }

    #[tokio::test]
    async fn the_voice_counts_more_than_capitals() {
        check_namings(Some("ANNA"), vec![
            (&[], &[], vec![typed("Anna")], "0 - 7, 1 anna 3, 2 - 4", &[], ""),
            (&[], &[], vec![typed("ANNA"), typed("anna")], "0 - 7, 1 later 3, 2 - 4", &[], ""),
            // More than another speaker of the meeting
            (&[("spk_0", "later")], &[], vec![typed("Anna")], "0 later 7, 1 anna 3, 2 - 4", &[], ""),
            (&[("spk_0", "later")], &[], vec![typed("anna")], "0 later 10, 2 - 4", &[], ""),
            (&[], &["m spk_1 ask anna"], vec![typed("ANNA"), typed("anna")], "0 - 7, 1 anna 3, 2 - 4", &[], ""),
            (&[], &["m spk_1 refused anna"], vec![typed("Anna")], "0 - 7, 1 later 3, 2 - 4", &["m spk_1 refused anna"], ""),
            // As for every name that is saved again
            (&[("spk_1", "anna")], &["m spk_1 named anna"], vec![typed("ANNA")], "0 - 7, 1 anna 3, 2 - 4", &[], ""),
        ])
        .await;
    }

    #[tokio::test]
    async fn nobody_is_asked_about_a_person_without_a_sample() {
        let pool = meeting_of(&[("spk_0", "anna")]).await;
        add_answers(&pool, &["m spk_0 named anna"]).await;
        let _ = VoicesRepository::delete_all(&pool).await.unwrap();
        let _ = say_who(&pool, "m", "spk_1", &person("anna")).await.unwrap();
        assert_eq!((who_speaks(&pool).await.as_str(), answers(&pool).await), ("0 - 7, 1 anna 3, 2 - 4", vec![]));
    }

    #[tokio::test]
    async fn of_two_people_with_one_name_the_one_of_the_user_is_meant() {
        // Tandem has named the first speaker, and the user another one who has the same name
        let pool = meeting_of(&[("spk_0", "anna")]).await;
        add_answers(&pool, &["m spk_0 named anna"]).await;
        name_new(&pool, "m", "spk_2", "Anna").await;
        name(&pool, "m", "spk_1", "Anna").await;
        assert_eq!((who_speaks(&pool).await.as_str(), answers(&pool).await), ("0 anna 7, 2 new Anna 7", vec!["m spk_0 named anna".to_string()]));
    }

    #[tokio::test]
    async fn two_speakers_keep_what_was_said_about_both() {
        // Names, answers before, and what is left when spk_0 becomes spk_1
        let cases: [(&[(&str, &str)], &[&str], &[&str]); 20] = [
            (&[], &["m spk_0 refused anna", "m spk_0 ask boris"], &["m spk_1 refused anna"]),
            (&[], &["m spk_0 ask anna", "m spk_1 ask boris"], &["m spk_1 ask boris"]),
            // A mark goes on only with the name
            (&[("spk_0", "anna")], &["m spk_0 named anna user"], &["m spk_1 named anna user"]),
            (&[("spk_0", "anna"), ("spk_1", "boris")], &["m spk_0 named anna user"], &[]),
            (&[("spk_0", "anna"), ("spk_1", "you")], &["m spk_0 named anna"], &[]),
            // Two for one person
            (&[], &["m spk_0 refused anna", "m spk_1 refused anna"], &["m spk_1 refused anna"]),
            (&[], &["m spk_0 refused anna", "m spk_1 ask anna"], &["m spk_1 refused anna"]),
            (&[("spk_0", "anna")], &["m spk_0 named anna user", "m spk_1 refused anna"], &["m spk_1 named anna user"]),
            (&[("spk_1", "anna")], &["m spk_0 refused anna", "m spk_1 named anna"], &["m spk_1 named anna"]),
            (&[("spk_0", "anna"), ("spk_1", "anna")], &["m spk_0 named anna user", "m spk_1 named anna"], &["m spk_1 named anna user"]),
            // The user has given this name to one of them
            (&[("spk_0", "anna"), ("spk_1", "anna")], &["m spk_1 named anna"], &[]),
            (&[("spk_0", "anna"), ("spk_1", "anna")], &["m spk_0 named anna", "m spk_0 refused boris"], &["m spk_1 refused boris"]),
            (&[("spk_0", "anna")], &["m spk_1 refused anna"], &[]),
            // The user knows both names, and wants this one
            (&[("spk_0", "boris"), ("spk_1", "anna")], &["m spk_1 named anna"], &[]),
            (&[("spk_0", "you"), ("spk_1", "anna")], &["m spk_1 named anna"], &[]),
            // Nobody has said that it is Anna
            (&[("spk_1", "anna")], &["m spk_0 ask anna", "m spk_1 named anna user"], &["m spk_1 named anna user"]),
            // A name of the user answers the question. With one of Tandem nobody can see it any more
            (&[("spk_0", "boris")], &["m spk_1 ask anna"], &["m spk_1 refused anna"]),
            (&[("spk_0", "you")], &["m spk_1 ask anna"], &["m spk_1 refused anna"]),
            (&[("spk_0", "anna")], &["m spk_1 ask anna"], &[]),
            (&[("spk_0", "anna")], &["m spk_0 named anna", "m spk_1 ask boris"], &["m spk_1 named anna"]),
        ];
        for (names, before, after) in cases {
            let pool = meeting_of(names).await;
            add_answers(&pool, before).await;
            add_answers(&pool, &["m spk_2 ask anna", "n spk_0 refused anna"]).await;
            let _ = put_together(&pool, "m", "spk_0", "spk_1").await.unwrap();
            let mut expected = [after, &["m spk_2 ask anna", "n spk_0 refused anna"]].concat();
            expected.sort();
            assert_eq!(answers(&pool).await, expected, "{names:?} {before:?}");
        }
    }

    /// A new search has found these speakers in the made-up meeting: who speaks, and from when to when
    async fn search_again(pool: &SqlitePool, lines: &[(&str, f64, f64)]) {
        let mut connection = pool.acquire().await.unwrap();
        let before = SpeakersRepository::spoken(&mut connection, "m").await.unwrap();
        sqlx::query("DELETE FROM transcripts WHERE meeting_id = 'm'").execute(&mut *connection).await.unwrap();
        for (index, (speaker, start, end)) in lines.iter().enumerate() {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, 'm', 'text', '', ?, ?, 1, ?)")
                .bind(format!("new-{index}")).bind(start).bind(end).bind(speaker).execute(&mut *connection).await.unwrap();
        }
        SpeakersRepository::carry_names(&mut connection, "m", &before).await.unwrap();
    }

    // spk_0 speaks at 0-5 and 20-22, spk_1 at 10-13 and spk_2 at 40-44
    #[tokio::test]
    async fn after_a_new_search_answers_follow_the_voices() {
        let names = [("spk_0", "anna"), ("spk_2", "boris")];
        let pool = meeting_of(&names).await;
        add_answers(&pool, &["m spk_0 named anna user", "m spk_0 ask boris", "m spk_1 refused anna", "m spk_1 refused boris", "n spk_1 ask anna"]).await;
        // The keys are in another order, and spk_0 has half a second of the three of spk_1. The rest is nobody's.
        search_again(&pool, &[("spk_2", 0.0, 5.0), ("spk_0", 9.0, 10.5), ("spk_2", 20.0, 22.0), ("spk_1", 40.0, 44.0)]).await;
        assert_eq!(person_of(&pool, "m", "spk_2").await.as_deref(), Some("anna"));
        assert_eq!(answers(&pool).await, ["m spk_0 refused anna", "m spk_0 refused boris", "m spk_2 named anna user", "n spk_1 ask anna"]);

        // Nobody speaks at the times of those who were refused, and there is not enough of Anna left for her name
        search_again(&pool, &[("spk_0", 0.0, 1.0), ("spk_1", 40.0, 44.0)]).await;
        assert_eq!(answers(&pool).await, ["n spk_1 ask anna"]);
        // Nobody has corrected anything
        assert!(!is_lost(&pool, Gone::default()).await);
    }

    #[tokio::test]
    async fn a_refusal_does_not_stay_at_a_name_of_the_user() {
        // One new speaker has the times of both old ones. The name is that of the longer one.
        for (mark, expected) in [(&[][..], &[][..]), (&["m spk_0 named anna"], &["m spk_0 named anna"])] {
            let pool = meeting_of(&[("spk_0", "anna")]).await;
            add_answers(&pool, mark).await;
            add_answers(&pool, &["m spk_1 refused anna"]).await;
            search_again(&pool, &[("spk_0", 0.0, 5.0), ("spk_0", 10.0, 13.0), ("spk_0", 20.0, 22.0)]).await;
            assert_eq!(person_of(&pool, "m", "spk_0").await.as_deref(), Some("anna"));
            assert_eq!(answers(&pool).await, expected);
        }
    }

    #[tokio::test]
    async fn answers_of_speakers_without_a_line_are_dropped() {
        let pool = meeting_of(&[("spk_0", "anna"), ("spk_1", "boris")]).await;
        add_answers(&pool, &["m spk_0 named anna", "m spk_1 named boris", "m spk_2 ask anna", "m spk_7 refused anna", "n spk_1 ask anna"]).await;
        sqlx::query("DELETE FROM transcripts WHERE meeting_id = 'm' AND speaker = 'spk_1'").execute(&pool).await.unwrap();
        SpeakersRepository::drop_unused(&mut *pool.acquire().await.unwrap(), "m").await.unwrap();
        assert_eq!(answers(&pool).await, ["m spk_0 named anna", "m spk_2 ask anna", "n spk_1 ask anna"]);
        assert!(!is_lost(&pool, Gone::default()).await);
    }

    #[test]
    fn someone_new_does_not_get_a_name() {
        let spoken = |key: &str, name: Option<&str>, start: f64, end: f64| Spoken { key: key.into(), name: name.map(str::to_string), person_id: None, mark: None, start, end };
        let before = [spoken("spk_0", Some("Anna"), 0.0, 60.0), spoken("spk_1", Some("Boris"), 60.0, 90.0), spoken("spk_2", None, 90.0, 95.0)];
        let names = |now: &[Spoken]| -> Vec<(String, String)> {
            names_for(&shared_time(&before, now), &before).into_iter().map(|(key, old)| (key.to_string(), old.name.clone().unwrap())).collect()
        };
        // The new one speaks after the end of the old part, but also got a moment of Anna
        let now = [
            spoken("spk_0", None, 0.0, 30.0), spoken("spk_1", None, 30.0, 30.6), spoken("spk_0", None, 30.6, 60.0),
            spoken("spk_2", None, 60.0, 90.0), spoken("spk_1", None, 100.0, 1300.0),
        ];
        assert_eq!(names(&now), [("spk_0", "Anna"), ("spk_2", "Boris")].map(|(key, name)| (key.to_string(), name.to_string())));
        // Of Anna only a little is left, and the rest is somebody without a name
        let now = [spoken("spk_0", None, 0.0, 10.0)];
        assert!(names(&now).is_empty());
        // Both are one now: the one who said more
        let now = [spoken("spk_0", None, 0.0, 90.0)];
        assert_eq!(names(&now), [("spk_0".to_string(), "Anna".to_string())]);
    }

    #[tokio::test]
    async fn the_tasks_of_a_speaker_go_on_with_whoever_it_is() {
        let pool = meeting().await;
        add_meeting(&pool, "n", "2026-12-20T09:00:00Z").await;
        for (id, meeting, key) in [("a", "m", "spk_0"), ("b", "m", "spk_1"), ("c", "m", "spk_2"), ("d", "n", "spk_2")] {
            put_task(&pool, id, meeting, key).await;
        }
        name(&pool, "m", "spk_0", "Anna").await;
        let anna = format!("spk_0 Anna ({})", person_of(&pool, "m", "spk_0").await.unwrap());
        // The same person, so both are one
        name(&pool, "m", "spk_2", "anna").await;
        assert_eq!(owners(&pool).await, [format!("a {anna}"), "b spk_1 Speaker 2".into(), format!("c {anna}"), "d spk_2 Speaker 3".into()]);
        let _ = put_together(&pool, "m", "spk_1", "spk_0").await.unwrap();
        assert_eq!(owners(&pool).await, [format!("a {anna}"), format!("b {anna}"), format!("c {anna}"), "d spk_2 Speaker 3".into()]);
    }

    #[tokio::test]
    async fn names_disappear_with_the_meeting() {
        let pool = meeting().await;
        name(&pool, "m", "spk_0", "Anna").await;
        crate::database::repositories::meeting::MeetingsRepository::delete_meeting(&pool, "m").await.unwrap();
        let left: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM meeting_speakers").fetch_one(&pool).await.unwrap();
        assert_eq!(left.0, 0);
    }
}
