//! The requests of agents that wait for the user, and the card that shows the first of them.

use super::card::{self, CardEvent, View};
use super::request::{output, visible_name, Decision, Matter, Request};
use crate::dictation::{self, Message};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// A card that has just appeared does not get what was meant for the one before it
const TOO_NEW: Duration = Duration::from_millis(800);
/// The session stands still while its card is open. Nobody has to answer that an agent has finished.
const FINISHED_WAITS: Duration = Duration::from_secs(5 * 60);
const WRITE_LIMIT: Duration = Duration::from_secs(5);
/// A request is a line of JSON, and a tool can write a whole file
const LONGEST_REQUEST: u64 = 32 * 1024 * 1024;

struct Waiting {
    id: u64,
    /// When its card appeared
    shown: Option<Instant>,
    request: Request,
    hook: UnixStream,
    /// To the questions before the one that is shown
    answers: Vec<String>,
}

struct Desk {
    waiting: Vec<Waiting>,
    /// The process of the program in front
    front: i32,
    /// The user speaks an answer to this one, or it is being written
    answering: Option<u64>,
    /// What the answers by voice are about: their ticket, the request, and which of its questions
    spoken: Vec<(u64, u64, usize)>,
    /// Answers on their way. They are sent without the lock, because a hook that was stopped takes nothing.
    outbox: Vec<(UnixStream, String)>,
    /// Starts an answer by voice
    shortcut: Option<String>,
}

static DESK: Mutex<Desk> =
    Mutex::new(Desk { waiting: Vec::new(), front: 0, answering: None, spoken: Vec::new(), outbox: Vec::new(), shortcut: None });
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Call it on the main thread, after the dictation.
pub fn start(app: &AppHandle) {
    let Ok(data_dir) = app.path().app_data_dir() else { return };
    let path = super::socket_path(&data_dir);
    // Left by the last run. Two apps with the same data cannot run at once.
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(e) => return log::error!("Agents cannot ask for answers: {}", e),
    };
    card::start(on_card);
    std::thread::spawn(move || {
        for hook in listener.incoming().flatten() {
            std::thread::spawn(move || {
                if let Err(e) = attend(hook) {
                    log::warn!("A hook of an agent was not understood: {}", e);
                }
            });
        }
    });
}

/// Stays until the hook ends: Claude Code stops it when the user goes on in the terminal.
fn attend(hook: UnixStream) -> anyhow::Result<()> {
    let mut reader = BufReader::new(hook.try_clone()?.take(LONGEST_REQUEST));
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let request: Request = serde_json::from_str(&line)?;
    // In tmux, for example, nobody can tell when the user looks at the session, and it would stand still
    if card::program_of(&request.ancestors).is_none() {
        return Ok(());
    }
    if matches!(request.matter, Matter::Finished { .. }) {
        hook.set_read_timeout(Some(FINISHED_WAITS))?;
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    change(|desk| desk.open(id, request, hook));
    loop {
        let is_over = match reader.read(&mut [0; 1]) {
            Ok(_) => true,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => false,
            // The time is up, unless the user is just speaking
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                change(|desk| desk.answering != Some(id))
            }
            Err(_) => true,
        };
        if is_over {
            change(|desk| desk.leave(id));
            return Ok(());
        }
    }
}

/// The card always shows how the desk is after a change.
fn change<T>(change: impl FnOnce(&mut Desk) -> T) -> T {
    let mut desk = DESK.lock().unwrap_or_else(|e| e.into_inner());
    let was_open = !desk.waiting.is_empty();
    let result = change(&mut desk);
    if let Some(first) = desk.waiting.first_mut() {
        first.shown.get_or_insert_with(Instant::now);
    }
    card::show(desk.view().as_ref());
    let is_open = !desk.waiting.is_empty();
    let outbox = std::mem::take(&mut desk.outbox);
    drop(desk);
    if is_open != was_open {
        dictation::send(Message::Card(is_open));
    }
    for (hook, answer) in outbox {
        std::thread::spawn(move || deliver(hook, &answer));
    }
    result
}

fn deliver(mut hook: UnixStream, answer: &str) {
    let _ = hook.set_write_timeout(Some(WRITE_LIMIT));
    if let Err(e) = writeln!(hook, "{answer}") {
        log::warn!("The agent did not get the answer: {}", e);
    }
    let _ = hook.shutdown(std::net::Shutdown::Both);
}

fn on_card(event: CardEvent) {
    match event {
        CardEvent::Front { pid } => change(|desk| desk.come_to_front(pid)),
        CardEvent::Close { id } => change(|desk| desk.leave(id)),
        CardEvent::Allow { id } => change(|desk| desk.decide(id, Decision::Allow)),
        CardEvent::AllowForSession { id } => change(|desk| desk.decide(id, Decision::AllowForSession)),
        CardEvent::Deny { id } => change(|desk| desk.decide(id, Decision::Deny)),
        CardEvent::Text { id, text } => {
            change(|desk| desk.reply(id, &text));
        }
        CardEvent::Speak { id } => dictation::send(Message::Answer(id)),
    }
}

/// Shown on the card
pub fn set_shortcut(shortcut: Option<String>) {
    change(|desk| desk.shortcut = shortcut);
}

/// The user wants to answer by voice: this request, or the one on the card. Returns a ticket for the answer, the program of the
/// session, for the choice of the mode, and the name of the agent.
pub fn begin_answer(id: Option<u64>) -> Option<(u64, Option<String>, &'static str)> {
    change(|desk| {
        let id = desk.begin(id)?;
        let request = &desk.waiting.first()?.request;
        let (program, agent, step) = (card::program_of(&request.ancestors), request.agent.name(), desk.waiting.first()?.answers.len());
        let ticket = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        desk.spoken.push((ticket, id, step));
        Some((ticket, program, agent))
    })
}

/// The dictation has ended: with a text or without. Returns whether the request was still there.
pub fn answer(ticket: u64, text: &str) -> bool {
    change(|desk| desk.hear(ticket, text))
}

impl Desk {
    fn open(&mut self, id: u64, request: Request, hook: UnixStream) {
        // The user looks at the session, where Claude Code asks itself
        if request.ancestors.contains(&self.front) {
            let _ = hook.shutdown(std::net::Shutdown::Both);
            return;
        }
        self.waiting.push(Waiting { id, shown: None, request, hook, answers: Vec::new() });
    }

    fn begin(&mut self, id: Option<u64>) -> Option<u64> {
        let waiting = self.waiting.first()?;
        let is_seen = waiting.shown.is_some_and(|shown| shown.elapsed() >= TOO_NEW);
        if !is_seen || self.answering.is_some() || id.is_some_and(|id| id != waiting.id) {
            return None;
        }
        self.answering = Some(waiting.id);
        self.answering
    }

    /// An answer by voice. Not to the next question, if the user has clicked an answer to this one meanwhile.
    fn hear(&mut self, ticket: u64, text: &str) -> bool {
        let Some(index) = self.spoken.iter().position(|(known, ..)| *known == ticket) else { return false };
        let (_, id, step) = self.spoken.remove(index);
        let is_same = self.waiting.iter().any(|waiting| waiting.id == id && waiting.answers.len() == step);
        // The other one may be spoken already
        if !is_same && self.spoken.iter().any(|(_, other, _)| *other == id) {
            return false;
        }
        self.reply(id, if is_same { text } else { "" })
    }

    fn reply(&mut self, id: u64, text: &str) -> bool {
        if self.answering == Some(id) {
            self.answering = None;
        }
        if !text.trim().is_empty() {
            return self.write(id, text.trim());
        }
        // The user may have come back to the session meanwhile
        self.come_to_front(self.front);
        false
    }

    fn come_to_front(&mut self, pid: i32) {
        self.front = pid;
        // Not the one that is just being answered: the user may only want to look
        let is_seen = |waiting: &&Waiting| waiting.request.ancestors.contains(&pid) && self.answering != Some(waiting.id);
        let seen: Vec<u64> = self.waiting.iter().filter(is_seen).map(|waiting| waiting.id).collect();
        seen.into_iter().for_each(|id| self.leave(id));
    }

    /// Without a decision: Claude Code goes on as if there was no hook.
    fn leave(&mut self, id: u64) {
        if let Some(waiting) = self.take(id) {
            let _ = waiting.hook.shutdown(std::net::Shutdown::Both);
        }
    }

    fn take(&mut self, id: u64) -> Option<Waiting> {
        let index = self.waiting.iter().position(|waiting| waiting.id == id)?;
        Some(self.waiting.remove(index))
    }

    fn decide(&mut self, id: u64, decision: Decision) {
        let Some(waiting) = self.take(id) else { return };
        match output(waiting.request.agent, &waiting.request.matter, decision) {
            Some(output) => self.outbox.push((waiting.hook, output.to_string())),
            None => {
                let _ = waiting.hook.shutdown(std::net::Shutdown::Both);
            }
        }
    }

    /// Returns whether the request was still there.
    fn write(&mut self, id: u64, text: &str) -> bool {
        let Some(waiting) = self.waiting.iter_mut().find(|waiting| waiting.id == id) else { return false };
        let decision = match &waiting.request.matter {
            Matter::Questions { questions, .. } => {
                waiting.answers.push(text.to_string());
                if waiting.answers.len() < questions.len() {
                    // The next question is a new card
                    waiting.shown = None;
                    return true;
                }
                Decision::Answers(std::mem::take(&mut waiting.answers))
            }
            _ => Decision::Text(text.to_string()),
        };
        self.decide(id, decision);
        true
    }

    fn view(&self) -> Option<View> {
        let waiting = self.waiting.first()?;
        let agent = waiting.request.agent.name();
        let mut view = View {
            agent,
            id: waiting.id,
            step: waiting.answers.len(),
            folder: visible_name(&super::short_path(&waiting.request.cwd)),
            more: self.waiting.len() - 1,
            is_answering: self.answering == Some(waiting.id),
            shortcut: self.shortcut.clone(),
            ..Default::default()
        };
        match &waiting.request.matter {
            Matter::Finished { text } => {
                view.kind = "finished";
                view.title = format!("{agent} has finished");
                view.text = text.clone();
            }
            Matter::Permission { tool, details, grants, .. } => {
                view.kind = "permission";
                view.title = format!("{agent} wants to use {}", visible_name(tool));
                view.text = details.clone();
                view.grants = grants.clone();
            }
            Matter::Questions { questions, .. } => {
                let index = waiting.answers.len().min(questions.len().saturating_sub(1));
                let question = questions.get(index)?;
                view.kind = "question";
                view.title = match questions.len() {
                    1 => format!("{agent} asks"),
                    count => format!("{agent} asks, {} of {count}", index + 1),
                };
                view.text = question.question.clone();
                view.options = question.options.clone();
                view.many = question.multi_select;
            }
        }
        Some(view)
    }
}

#[cfg(test)]
mod tests {
    use super::super::request::Question;
    use super::super::Agent;
    use super::*;
    use serde_json::json;

    fn desk() -> Desk {
        Desk { waiting: Vec::new(), front: 0, answering: None, spoken: Vec::new(), outbox: Vec::new(), shortcut: None }
    }

    /// Returns the end of the hook
    fn open(desk: &mut Desk, id: u64, matter: Matter) -> UnixStream {
        let (hook, app) = UnixStream::pair().unwrap();
        desk.open(id, Request { agent: Agent::ClaudeCode, cwd: "/work/site".into(), ancestors: vec![700, 500], matter }, app);
        hook
    }

    fn read(desk: &mut Desk, mut hook: UnixStream) -> String {
        desk.outbox.drain(..).for_each(|(hook, answer)| deliver(hook, &answer));
        let mut text = String::new();
        hook.read_to_string(&mut text).unwrap();
        text
    }

    fn finished() -> Matter {
        Matter::Finished { text: "Done.".into() }
    }

    #[test]
    fn a_spoken_answer_belongs_to_its_question() {
        let mut desk = desk();
        let question = |text: &str| Question { question: text.into(), options: Vec::new(), multi_select: false };
        let hook = open(&mut desk, 1, Matter::Questions { questions: vec![question("Which color?"), question("Delete the old one?")], input: json!({}) });
        // While the first answer is spoken, the user clicks it, and the next question is there
        desk.answering = Some(1);
        desk.spoken.push((10, 1, 0));
        assert!(desk.reply(1, "Blue"));
        assert!(!desk.hear(10, "Yes, the blue one"));
        assert_eq!(desk.view().unwrap().step, 1);
        desk.spoken.push((11, 1, 1));
        assert!(desk.hear(11, "No") && !desk.hear(11, "No"));
        let answer = read(&mut desk, hook);
        assert!(answer.contains("Blue") && answer.contains("No") && !answer.contains("the blue one"), "{answer}");
    }

    #[test]
    fn a_session_in_front_is_left_alone() {
        let mut desk = desk();
        desk.come_to_front(500);
        let hook = open(&mut desk, 1, finished());
        assert_eq!(read(&mut desk, hook), "");
        assert!(desk.view().is_none());
        // Another program is in front, and then the user comes back
        desk.come_to_front(900);
        let (first, second) = (open(&mut desk, 2, finished()), open(&mut desk, 3, finished()));
        let view = desk.view().unwrap();
        assert_eq!((view.id, view.folder.as_str(), view.more), (2, "/work/site", 1));
        desk.answering = Some(3);
        desk.come_to_front(500);
        assert_eq!(read(&mut desk, first), "");
        // This one is being answered
        assert_eq!(desk.view().unwrap().id, 3);
        assert!(desk.write(3, "go on"));
        assert!(read(&mut desk, second).contains("go on"));
        assert!(!desk.write(3, "too late"));
    }

    #[test]
    fn a_voice_goes_only_to_the_card_that_the_user_has_seen() {
        let mut desk = desk();
        let _first = open(&mut desk, 1, finished());
        let _second = open(&mut desk, 2, finished());
        assert_eq!(desk.begin(None), None);
        let long_ago = Instant::now() - TOO_NEW;
        desk.waiting[0].shown = Some(long_ago);
        assert_eq!(desk.begin(Some(2)), None);
        assert_eq!(desk.begin(Some(1)), Some(1));
        // One answer at a time
        assert_eq!(desk.begin(None), None);
        desk.answering = None;
        // The first one ends, and the second one has waited long, but nobody could see it
        desk.leave(1);
        desk.waiting[0].shown = Some(Instant::now());
        assert_eq!(desk.begin(None), None);
    }

    #[test]
    fn several_questions_come_one_after_another() {
        let question = |text: &str| Question { question: text.into(), options: Vec::new(), multi_select: false };
        let questions = vec![question("Which?"), question("How many?")];
        let mut desk = desk();
        let hook = open(&mut desk, 1, Matter::Questions { questions, input: json!({ "questions": [] }) });
        assert!(desk.view().unwrap().title.ends_with("1 of 2"));
        assert!(desk.write(1, "Apple"));
        let view = desk.view().unwrap();
        assert_eq!((view.text.as_str(), view.step), ("How many?", 1));
        assert!(desk.write(1, "two"));
        assert!(desk.view().is_none());
        assert!(read(&mut desk, hook).contains(r#""answers":{"Which?":"Apple","How many?":"two"}"#));
    }
}
