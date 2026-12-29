//! The requests of agents that wait for the user, and the card that shows the first of them.

use super::card::{self, CardEvent, View};
use super::request::{about_lasting_rules, lasting_rules, output, visible, visible_name, Decision, Matter, Request};
use super::silence;
use crate::dictation::{self, Message};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// A card that has just appeared does not get what was meant for the one before it
const TOO_NEW: Duration = Duration::from_millis(800);
/// The session stands still while its card is open. Nobody has to answer that an agent has finished or failed.
const FINISHED_WAITS: Duration = Duration::from_secs(5 * 60);
const WRITE_LIMIT: Duration = Duration::from_secs(5);
/// A request is a line of JSON, and a tool can write a whole file
const LONGEST_REQUEST: u64 = 32 * 1024 * 1024;
/// Sessions of Cursor that work at the same time
const MOST_MESSAGES: usize = 20;

struct Waiting {
    id: u64,
    /// When its card appeared
    shown: Option<Instant>,
    request: Request,
    /// The bundle identifier of the program with its window
    program: String,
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
    /// Sessions that show no card until Meetily ends
    silent: Vec<String>,
    /// The last message of each session of Cursor, which its hook for the end does not have: session, turn and text
    messages: Vec<(String, String, String)>,
}

impl Desk {
    const fn new() -> Self {
        Self { waiting: Vec::new(), front: 0, answering: None, spoken: Vec::new(), outbox: Vec::new(), shortcut: None, silent: Vec::new(), messages: Vec::new() }
    }
}

static DESK: Mutex<Desk> = Mutex::new(Desk::new());
/// With the list of silent projects
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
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
    let _ = DATA_DIR.set(data_dir);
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
    let mut request: Request = serde_json::from_str(&line)?;
    if DATA_DIR.get().is_some_and(|data_dir| silence::is_silent(data_dir, &request.project)) {
        return Ok(());
    }
    if let Matter::Message { text } = request.matter {
        change(|desk| desk.keep_message(request.session, request.turn, text));
        return Ok(());
    }
    // In tmux, for example, nobody can tell when the user looks at the session, and it would stand still
    let Some(program) = program_of(&mut request) else { return Ok(()) };
    if matches!(request.matter, Matter::Finished { .. }) {
        hook.set_read_timeout(Some(FINISHED_WAITS))?;
    }
    let (takes_answer, stays) = (request.takes_answer(), request.stays());
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    change(|desk| desk.open(id, request, program, hook));
    if !takes_answer {
        while let Some(rest) = change(|desk| desk.rest(id)) {
            if !stays {
                // Its hook does not wait, so nothing else would end the card
                std::thread::sleep(rest);
            } else if ends_within(reader.get_ref().get_ref(), rest) {
                break;
            }
        }
        change(|desk| desk.leave(id));
        return Ok(());
    }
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

/// The program with the window of the session. While its process is in front, the user looks at it.
fn program_of(request: &mut Request) -> Option<String> {
    if !request.page {
        return card::program_of(&request.ancestors);
    }
    // Nobody knows which page is open there, as with the tabs of a terminal
    let (program, pid) = card::browser()?;
    request.ancestors = pid.into_iter().collect();
    Some(program)
}

/// Whether the agent stops its hook in this time, because the session goes on
fn ends_within(mut hook: &UnixStream, time: Duration) -> bool {
    use std::io::ErrorKind::{Interrupted, TimedOut, WouldBlock};
    // macOS takes no limit for a socket whose other end is closed already
    if hook.set_read_timeout(Some(time)).is_err() {
        return true;
    }
    !matches!(hook.read(&mut [0; 1]), Err(e) if matches!(e.kind(), Interrupted | TimedOut | WouldBlock))
}

/// The card always shows how the desk is after a change.
fn change<T>(change: impl FnOnce(&mut Desk) -> T) -> T {
    let mut desk = DESK.lock().unwrap_or_else(|e| e.into_inner());
    let took_answers = desk.takes_answers();
    let result = change(&mut desk);
    if let Some(first) = desk.waiting.first_mut() {
        first.shown.get_or_insert_with(Instant::now);
    }
    card::show(desk.view().as_ref());
    let takes_answers = desk.takes_answers();
    let outbox = std::mem::take(&mut desk.outbox);
    drop(desk);
    if takes_answers != took_answers {
        dictation::send(Message::Card(takes_answers));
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
        CardEvent::AllowInProject { id } => change(|desk| desk.decide(id, Decision::AllowInProject)),
        CardEvent::Deny { id } => change(|desk| desk.decide(id, Decision::Deny)),
        CardEvent::Text { id, text } => {
            change(|desk| desk.reply(id, &text));
        }
        CardEvent::Speak { id } => dictation::send(Message::Answer(id)),
        CardEvent::SilenceSession { id } => change(|desk| desk.silence_session(id)),
        CardEvent::SilenceProject { id } => {
            let project = change(|desk| desk.silence_project(id));
            if let (Some(project), Some(data_dir)) = (project, DATA_DIR.get()) {
                if let Err(e) = silence::set(data_dir, &project, true) {
                    log::error!("The project of an agent is not silent: {:#}", e);
                }
            }
        }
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
        let waiting = desk.waiting.first()?;
        let (program, agent, step) = (waiting.program.clone(), waiting.request.agent.name(), waiting.answers.len());
        let ticket = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        desk.spoken.push((ticket, id, step));
        Some((ticket, Some(program), agent))
    })
}

/// The dictation has ended: with a text or without. Returns whether the request was still there.
pub fn answer(ticket: u64, text: &str) -> bool {
    change(|desk| desk.hear(ticket, text))
}

impl Desk {
    fn open(&mut self, id: u64, mut request: Request, program: String, hook: UnixStream) {
        // The session goes on, so its error is over
        self.leave_all(|other| !other.takes_answer() && !other.session.is_empty() && other.session == request.session);
        if let Matter::Finished { text } = &mut request.matter {
            let known = self.messages.iter().position(|(session, ..)| *session == request.session).map(|index| self.messages.remove(index));
            // One from an earlier turn, whose end got no card, is not what it has said now
            if let Some((_, _, known)) = known.filter(|(_, turn, _)| text.is_empty() && *turn == request.turn) {
                *text = known;
            }
        }
        // The user looks at the session, where Claude Code asks itself, or wants to hear nothing of it
        if request.ancestors.contains(&self.front) || self.silent.contains(&request.session) {
            let _ = hook.shutdown(std::net::Shutdown::Both);
            return;
        }
        // Errors come last: nobody waits for an answer to them
        let first_error = self.waiting.iter().position(|waiting| !waiting.request.takes_answer());
        let place = first_error.filter(|_| request.takes_answer()).unwrap_or(self.waiting.len());
        self.waiting.insert(place, Waiting { id, shown: None, request, program, hook, answers: Vec::new() });
        // The error that was on the card appears again later
        if let (0, Some(error)) = (place, self.waiting.get_mut(1)) {
            error.shown = None;
        }
    }

    fn keep_message(&mut self, session: String, turn: String, text: String) {
        if session.is_empty() {
            return;
        }
        // The hook for the end can be faster
        let is_its_end = |request: &Request| {
            request.session == session && request.turn == turn && matches!(&request.matter, Matter::Finished { text } if text.is_empty())
        };
        if let Some(waiting) = self.waiting.iter_mut().find(|waiting| is_its_end(&waiting.request)) {
            waiting.request.matter = Matter::Finished { text };
            return;
        }
        self.messages.retain(|(other, ..)| *other != session);
        if self.messages.len() >= MOST_MESSAGES {
            self.messages.remove(0);
        }
        self.messages.push((session, turn, text));
    }

    /// How long an error is still told. Behind other cards nobody sees it, so its time begins when it appears.
    fn rest(&self, id: u64) -> Option<Duration> {
        let waiting = self.waiting.iter().find(|waiting| waiting.id == id)?;
        let seen = waiting.shown.map_or(Duration::ZERO, |shown| shown.elapsed());
        FINISHED_WAITS.checked_sub(seen).filter(|rest| !rest.is_zero())
    }

    /// Not a card that only tells something
    fn takes_answers(&self) -> bool {
        self.waiting.first().is_some_and(|waiting| waiting.request.takes_answer())
    }

    fn begin(&mut self, id: Option<u64>) -> Option<u64> {
        let waiting = self.waiting.first().filter(|_| self.takes_answers())?;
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

    fn leave_all(&mut self, is_over: impl Fn(&Request) -> bool) {
        let over: Vec<u64> = self.waiting.iter().filter(|waiting| is_over(&waiting.request)).map(|waiting| waiting.id).collect();
        over.into_iter().for_each(|id| self.leave(id));
    }

    /// Also what else waits from it
    fn silence_session(&mut self, id: u64) {
        let Some(session) = self.find(id).map(|request| request.session.clone()).filter(|session| !session.is_empty()) else { return };
        self.leave_all(|request| request.session == session);
        self.silent.push(session);
    }

    /// Returns its folder, which is remembered elsewhere.
    fn silence_project(&mut self, id: u64) -> Option<String> {
        let project = self.find(id).map(|request| request.project.clone()).filter(|project| !project.is_empty())?;
        self.leave_all(|request| request.project == project);
        Some(project)
    }

    fn find(&self, id: u64) -> Option<&Request> {
        self.waiting.iter().find(|waiting| waiting.id == id).map(|waiting| &waiting.request)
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
            program: waiting.program.clone(),
            takes_answer: waiting.request.takes_answer(),
            has_session: !waiting.request.session.is_empty(),
            project: visible_name(&super::short_path(&waiting.request.project)),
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
            Matter::Failed { text } => {
                view.kind = "failed";
                view.title = format!("{agent} has stopped with an error");
                view.text = visible(text);
            }
            Matter::Waits { text } => {
                view.kind = "waits";
                view.title = format!("{agent} waits for you");
                view.text = visible(text);
            }
            Matter::Message { .. } => return None,
            Matter::Permission { tool, details, grants, updates } => {
                view.kind = "permission";
                view.title = format!("{agent} wants to use {}", visible_name(tool));
                view.text = details.clone();
                view.grants = grants.clone();
                view.rules = lasting_rules(waiting.request.agent, updates);
                view.about_rules = about_lasting_rules(waiting.request.agent);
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

    /// Returns the end of the hook
    fn open(desk: &mut Desk, id: u64, matter: Matter) -> UnixStream {
        open_in(desk, id, matter, "s1", "/work")
    }

    fn open_in(desk: &mut Desk, id: u64, matter: Matter, session: &str, project: &str) -> UnixStream {
        open_turn(desk, id, matter, session, project, "")
    }

    fn open_turn(desk: &mut Desk, id: u64, matter: Matter, session: &str, project: &str, turn: &str) -> UnixStream {
        let (hook, app) = UnixStream::pair().unwrap();
        let (session, project, turn) = (session.into(), project.into(), turn.into());
        let request = Request { agent: Agent::ClaudeCode, cwd: "/work/site".into(), ancestors: vec![700, 500], matter, session, project, turn, page: false };
        desk.open(id, request, "com.example.terminal".into(), app);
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
        let mut desk = Desk::new();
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
        let mut desk = Desk::new();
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
        let mut desk = Desk::new();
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
    fn a_rule_for_the_project_is_on_the_card_as_a_whole() {
        let rule = |destination: &str| json!({ "type": "addRules", "behavior": "allow", "rules": [{ "toolName": "Bash", "ruleContent": "npm test:*" }], "destination": destination });
        let permission = |updates| Matter::Permission { tool: "Bash".into(), details: "npm test".into(), grants: vec!["Bash: npm test:*".into()], updates };
        let mut desk = Desk::new();
        let hook = open(&mut desk, 1, permission(vec![rule("localSettings")]));
        assert_eq!(desk.view().unwrap().rules, ["Bash(npm test:*)"]);
        desk.decide(1, Decision::AllowInProject);
        assert!(read(&mut desk, hook).contains(r#""destination":"localSettings""#));
        // Without such a suggestion there is no button, and an event for it decides nothing
        let hook = open(&mut desk, 2, permission(vec![rule("session")]));
        assert!(desk.view().unwrap().rules.is_empty());
        desk.decide(2, Decision::AllowInProject);
        assert_eq!(read(&mut desk, hook), "");
    }

    #[test]
    fn a_rule_of_opencode_says_where_it_is_kept() {
        let save = json!({ "type": "save", "action": "shell", "resources": ["git push *"] });
        let mut desk = Desk::new();
        let hook = open(&mut desk, 1, Matter::Permission { tool: "shell".into(), details: "git push".into(), grants: Vec::new(), updates: vec![save] });
        assert!(desk.view().unwrap().rules.is_empty(), "Claude Code has no such rule");
        desk.waiting[0].request.agent = Agent::OpenCode;
        let view = desk.view().unwrap();
        assert_eq!(view.rules, ["shell: git push *"]);
        assert!(view.about_rules.contains("saved by OpenCode") && !view.about_rules.contains(".claude"));
        desk.decide(1, Decision::AllowInProject);
        assert_eq!(read(&mut desk, hook), "{\"decision\":\"always\"}\n");
    }

    #[test]
    fn an_error_is_told_and_takes_no_answer() {
        let failed = || Matter::Failed { text: "API Error: Rate limit reached".into() };
        let mut desk = Desk::new();
        let _hook = open(&mut desk, 1, failed());
        let view = desk.view().unwrap();
        assert_eq!((view.kind, view.title.as_str(), view.program.as_str()), ("failed", "Claude Code has stopped with an error", "com.example.terminal"));
        // The shortcut for answers belongs to the other programs then
        desk.waiting[0].shown = Some(Instant::now() - TOO_NEW);
        assert!(!desk.takes_answers() && desk.begin(Some(1)).is_none());
        assert!(desk.rest(1).unwrap() <= FINISHED_WAITS - TOO_NEW);
        // Another session comes before it, and its own next request ends it
        let _other = open_in(&mut desk, 2, finished(), "s2", "/work");
        assert_eq!(desk.waiting.iter().map(|waiting| waiting.id).collect::<Vec<_>>(), [2, 1]);
        // It does not go before the user could read it, but then it does
        assert_eq!(desk.rest(1), Some(FINISHED_WAITS));
        if let Some(long_ago) = Instant::now().checked_sub(FINISHED_WAITS) {
            desk.waiting[1].shown = Some(long_ago);
            assert_eq!(desk.rest(1), None);
        }
        let _next = open(&mut desk, 3, finished());
        assert_eq!(desk.waiting.iter().map(|waiting| waiting.id).collect::<Vec<_>>(), [2, 3]);
        assert!(desk.takes_answers() && desk.rest(1).is_none());
        // Nobody knows whose these are
        let _unknown = (open_in(&mut desk, 4, failed(), "", ""), open_in(&mut desk, 5, failed(), "", ""));
        assert_eq!(desk.waiting.len(), 4);
    }

    #[test]
    fn an_end_without_an_answer_is_told_as_an_error_is() {
        let mut desk = Desk::new();
        let open_deepseek = |desk: &mut Desk, id: u64, matter: Matter| {
            let (hook, app) = UnixStream::pair().unwrap();
            let request = Request { agent: Agent::DeepSeek, cwd: "/work".into(), ancestors: vec![900], matter, session: "d1".into(), project: "/work".into(), turn: String::new(), page: true };
            desk.open(id, request, "com.example.browser".into(), app);
            hook
        };
        let hook = open_deepseek(&mut desk, 1, finished());
        let view = desk.view().unwrap();
        assert_eq!((view.kind, view.title.as_str(), view.text.as_str(), view.takes_answer), ("finished", "DeepSeek Harness has finished", "Done.", false));
        desk.waiting[0].shown = Some(Instant::now() - TOO_NEW);
        assert!(!desk.takes_answers() && desk.begin(Some(1)).is_none() && desk.rest(1).is_some());
        // What wants an answer comes before it
        let _other = open(&mut desk, 2, finished());
        assert_eq!((desk.view().unwrap().id, desk.view().unwrap().takes_answer), (2, true));
        // The browser is in front
        desk.come_to_front(900);
        assert_eq!(desk.waiting.iter().map(|waiting| waiting.id).collect::<Vec<_>>(), [2]);
        assert_eq!(read(&mut desk, hook), "");
        let hook = open_deepseek(&mut desk, 3, finished());
        assert_eq!((read(&mut desk, hook).as_str(), desk.waiting.len()), ("", 1));
    }

    #[test]
    fn a_hook_that_stays_ends_its_card() {
        let (hook, app) = UnixStream::pair().unwrap();
        assert!(!ends_within(&app, Duration::from_millis(1)));
        drop(hook);
        // Both at once and when it is asked again
        assert!(ends_within(&app, Duration::from_secs(600)) && ends_within(&app, Duration::from_secs(600)));
    }

    #[test]
    fn an_agent_that_asks_in_its_own_window_is_only_told() {
        let mut desk = Desk::new();
        let _hook = open(&mut desk, 1, Matter::Waits { text: "Which color?\n- Blue".into() });
        let view = desk.view().unwrap();
        assert_eq!((view.kind, view.title.as_str(), view.text.as_str()), ("waits", "Claude Code waits for you", "Which color?\n- Blue"));
        desk.waiting[0].shown = Some(Instant::now() - TOO_NEW);
        assert!(!desk.takes_answers() && desk.begin(Some(1)).is_none());
        // Answered there
        let _next = open(&mut desk, 2, finished());
        assert_eq!(desk.waiting.iter().map(|waiting| waiting.id).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn the_last_message_can_come_before_or_after_the_end() {
        let ended = || Matter::Finished { text: String::new() };
        let mut desk = Desk::new();
        let keep = |desk: &mut Desk, session: &str, text: &str| desk.keep_message(session.into(), String::new(), text.into());
        keep(&mut desk, "s1", "First");
        keep(&mut desk, "s1", "Done.");
        keep(&mut desk, "s2", "Other");
        let _first = open(&mut desk, 1, ended());
        assert_eq!(desk.view().unwrap().text, "Done.");
        desk.leave(1);
        // It was for that end only
        let _second = open(&mut desk, 2, ended());
        assert_eq!(desk.view().unwrap().text, "");
        keep(&mut desk, "s1", "Late");
        assert_eq!(desk.view().unwrap().text, "Late");
        assert_eq!(desk.messages, [("s2".to_string(), String::new(), "Other".to_string())]);
        // Those that never end are not kept for ever, and nobody knows whose this is
        (0..50).for_each(|index| keep(&mut desk, &format!("a{index}"), "x"));
        keep(&mut desk, "", "x");
        assert_eq!((desk.messages.len(), desk.messages[0].0.as_str()), (MOST_MESSAGES, "a30"));
    }

    #[test]
    fn a_message_of_an_earlier_turn_is_not_the_last_one() {
        let ended = || Matter::Finished { text: String::new() };
        let mut desk = Desk::new();
        // The user looked at the session or had stopped it, so this one was never shown
        desk.keep_message("s1".into(), "t1".into(), "Before".into());
        let _hook = open_turn(&mut desk, 1, ended(), "s1", "/work", "t2");
        assert_eq!(desk.view().unwrap().text, "");
        desk.keep_message("s1".into(), "t1".into(), "Before".into());
        assert_eq!(desk.view().unwrap().text, "");
        desk.keep_message("s1".into(), "t2".into(), "Now".into());
        assert_eq!(desk.view().unwrap().text, "Now");
    }

    #[test]
    fn a_session_or_a_project_can_be_silent() {
        let mut desk = Desk::new();
        let hooks = [open(&mut desk, 1, finished()), open(&mut desk, 2, finished())];
        let _other = open_in(&mut desk, 3, finished(), "s2", "/work");
        desk.silence_session(1);
        // Both go on without a decision
        for hook in hooks {
            assert_eq!(read(&mut desk, hook), "");
        }
        assert_eq!(desk.view().unwrap().id, 3);
        let later = open(&mut desk, 4, finished());
        assert_eq!(read(&mut desk, later), "");
        let _elsewhere = open_in(&mut desk, 5, finished(), "s3", "/home");
        assert_eq!(desk.silence_project(3).as_deref(), Some("/work"));
        assert_eq!(desk.waiting.iter().map(|waiting| waiting.id).collect::<Vec<_>>(), [5]);
        // Without a name there is nothing to remember
        let _nameless = open_in(&mut desk, 6, finished(), "", "");
        desk.silence_session(6);
        assert!(desk.silence_project(6).is_none() && desk.waiting.len() == 2 && desk.silent == ["s1"]);
    }

    #[test]
    fn several_questions_come_one_after_another() {
        let question = |text: &str| Question { question: text.into(), options: Vec::new(), multi_select: false };
        let questions = vec![question("Which?"), question("How many?")];
        let mut desk = Desk::new();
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
