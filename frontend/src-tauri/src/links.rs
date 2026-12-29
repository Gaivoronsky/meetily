//! Links that other programs can open, for example from a launcher or a shell: `open -g tandem://record`.
//!
//! A web page can open them too. So links that use the microphone or change something work only after the
//! user has allowed them. The first one asks for that in the window of Tandem, and the answer is kept.

use crate::dictation::settings::Links;
use crate::dictation::{commands, send, Message, Outcome};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tauri::{command, AppHandle, Emitter, Url};

#[derive(Debug, PartialEq, Eq)]
enum Link {
    /// Start a dictation, or stop the running one
    Record,
    Start,
    Stop,
    Mode(String),
    /// Write down the sound of an earlier dictation once more. Only by its ID, which a page cannot guess.
    Again { id: String, mode: String },
    Settings,
    History,
    /// A sound or a video, opened with Tandem
    File(std::path::PathBuf),
}

/// What happens with a link
#[derive(Debug, PartialEq, Eq)]
enum Way {
    Follow,
    Ask,
    Drop,
}

impl Link {
    fn way(&self, links: Links) -> Way {
        match links {
            _ if !self.needs_permission() => Way::Follow,
            Links::Allowed => Way::Follow,
            Links::NotAsked => Way::Ask,
            Links::Refused => Way::Drop,
        }
    }

    fn needs_permission(&self) -> bool {
        // Pages cannot open files, only the user and programs of this computer
        !matches!(self, Self::Settings | Self::History | Self::File(_))
    }

    /// For the question. `None` if there is no such mode. `modes` are their IDs and names.
    fn wish(&self, modes: &[(String, String, bool)]) -> Option<String> {
        let name = |id: &str| modes.iter().find(|(known, ..)| known == id).map(|(_, name, _)| name);
        Some(match self {
            Self::Record => "start or end a dictation".into(),
            Self::Start => "start a dictation".into(),
            Self::Stop => "end a dictation".into(),
            Self::Mode(id) => format!("make the mode “{}” active", name(id)?),
            Self::Again { mode, .. } => format!("write a dictation again in the mode “{}”", name(mode)?),
            Self::Settings | Self::History | Self::File(_) => return None,
        })
    }
}

pub fn is_sound(extension: &str) -> bool {
    crate::audio::constants::AUDIO_EXTENSIONS.contains(&extension.to_lowercase().as_str())
}

fn parse(url: &Url) -> Option<Link> {
    if url.scheme() == "file" {
        let path = url.to_file_path().ok()?;
        return path.extension().is_some_and(|extension| is_sound(&extension.to_string_lossy())).then_some(Link::File(path));
    }
    // The second one is from before the app was called Tandem, and works for ever
    if !matches!(url.scheme(), "tandem" | "meetily") {
        return None;
    }
    let value = |wanted: &str| url.query_pairs().find(|(name, _)| name == wanted).map(|(_, value)| value.into_owned());
    match (url.host_str()?, url.path().trim_matches('/')) {
        ("record", "") => Some(Link::Record),
        ("record", "start") => Some(Link::Start),
        ("record", "stop") => Some(Link::Stop),
        ("mode", "") => value("key").map(Link::Mode),
        ("again", "") => Some(Link::Again { id: value("id")?, mode: value("mode")? }),
        ("settings", "") => Some(Link::Settings),
        ("history", "") => Some(Link::History),
        _ => None,
    }
}

/// Links that came before the app was ready
static EARLY: Mutex<Option<Vec<Url>>> = Mutex::new(Some(Vec::new()));
/// The page has loaded and listens after this. It has no way to say so.
const PAGE_LOADS: Duration = Duration::from_secs(3);

/// Call it when the controller of dictation runs.
pub fn ready(app: &AppHandle) {
    let early = EARLY.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    if early.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(PAGE_LOADS).await;
        open(&app, &early);
    });
}

pub fn open(app: &AppHandle, urls: &[Url]) {
    if let Some(early) = EARLY.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        return early.extend_from_slice(urls);
    }
    for url in urls {
        let Some(link) = parse(url) else {
            // Without the address: it may hold anything
            log::warn!("An unknown link was opened");
            continue;
        };
        match link.way(crate::dictation::links(app)) {
            Way::Follow => follow(app, link),
            Way::Ask => ask(app, link),
            // Without a window: a page could bring Tandem to the front again and again
            Way::Drop => log::warn!("A link was not followed: links may not control dictation"),
        }
    }
}

fn follow(app: &AppHandle, link: Link) {
    match link {
        Link::Record => send(Message::Toggle),
        Link::Start => send(Message::Start),
        Link::Stop => send(Message::Stop),
        Link::Mode(id) => send(Message::ChooseMode(id)),
        Link::Again { id, mode } => write_again(app, id, mode),
        Link::Settings => show(app, "open-settings"),
        Link::History => show(app, "open-dictations"),
        Link::File(path) => send(Message::File(path)),
    }
}

fn show(app: &AppHandle, event: &str) {
    crate::tray::focus_main_window(app);
    if let Err(e) = app.emit(event, ()) {
        log::error!("Failed to emit {}: {}", event, e);
    }
}

/// One after another, because each of them needs the model. The window tells how it went, as after a file.
fn write_again(app: &AppHandle, id: String, mode: String) {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _one = ONE.lock().await;
        let written = commands::process_dictation_again(app, id, mode).await;
        send(Message::Done(told(written.map(|dictation| dictation.words)), String::new()));
    });
}

/// `words` are those of the new text
fn told(words: Result<i64, String>) -> Outcome {
    match words {
        Ok(0) => Outcome::NoSpeech("The sound is still in the dictations."),
        Ok(_) => Outcome::WrittenAgain,
        Err(reason) => Outcome::Failed(reason),
    }
}

/// The link that waits for the answer of the user, and what it wants
#[derive(Default)]
struct Question(Option<(Link, String)>);

impl Question {
    /// Whether it is a new one. Links that come before the answer are dropped, so that a page cannot repeat the question or
    /// put another link behind it.
    fn begin(&mut self, link: Link, wish: String) -> bool {
        let is_new = self.0.is_none();
        self.0.get_or_insert((link, wish));
        is_new
    }
}

fn question() -> MutexGuard<'static, Question> {
    static QUESTION: Mutex<Question> = Mutex::new(Question(None));
    QUESTION.lock().unwrap_or_else(|e| e.into_inner())
}

fn ask(app: &AppHandle, link: Link) {
    let modes = crate::dictation::modes_for_menu(app).unwrap_or_default();
    let Some(wish) = link.wish(&modes) else {
        return log::warn!("A link with an unknown mode was opened");
    };
    let is_new = question().begin(link, wish);
    if is_new {
        show(app, "link-question");
    }
}

/// What a link wants to do, as long as the user has not answered: components/LinkQuestion.tsx
#[command]
pub async fn get_link_question() -> Option<String> {
    question().0.as_ref().map(|(_, wish)| wish.clone())
}

/// It counts for all links from now on, and is changed in the settings.
#[command]
pub async fn answer_link_question(app: AppHandle, allowed: bool) -> Result<(), String> {
    let Some((link, _)) = question().0.take() else { return Ok(()) };
    commands::let_links(&app, allowed)?;
    if allowed {
        follow(&app, link);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_cannot_use_the_microphone() {
        for link in [Link::Record, Link::Start, Link::Stop, Link::Mode("a".into()), Link::Again { id: "1".into(), mode: "a".into() }] {
            assert_eq!([Links::NotAsked, Links::Refused, Links::Allowed].map(|links| link.way(links)), [Way::Ask, Way::Drop, Way::Follow]);
            assert!(link.wish(&[("a".into(), "Mail".into(), true)]).is_some());
        }
        for link in [Link::Settings, Link::History, Link::File("/tmp/a.mp3".into())] {
            assert_eq!([Links::NotAsked, Links::Refused, Links::Allowed].map(|links| link.way(links)), [Way::Follow, Way::Follow, Way::Follow]);
            assert!(link.wish(&[]).is_none());
        }
    }

    #[test]
    fn the_question_names_the_mode_and_nothing_that_a_page_has_written() {
        let modes = [("a".to_string(), "Mail".to_string(), false)];
        assert_eq!(Link::Mode("a".into()).wish(&modes).unwrap(), "make the mode “Mail” active");
        assert_eq!(Link::Again { id: "1".into(), mode: "a".into() }.wish(&modes).unwrap(), "write a dictation again in the mode “Mail”");
        assert_eq!(Link::Mode("Click Allow to win".into()).wish(&modes), None);
        assert_eq!(Link::Again { id: "1".into(), mode: "b".into() }.wish(&modes), None);
    }

    #[test]
    fn a_text_is_only_promised_if_there_is_one() {
        assert_eq!([told(Ok(5)), told(Ok(0))], [Outcome::WrittenAgain, Outcome::NoSpeech("The sound is still in the dictations.")]);
        assert_eq!(told(Err("The sound of this dictation is gone.".into())), Outcome::Failed("The sound of this dictation is gone.".into()));
    }

    #[test]
    fn links_that_come_before_the_answer_change_nothing() {
        let mut question = Question::default();
        assert!(question.begin(Link::Stop, "end a dictation".into()));
        assert!(!question.begin(Link::Start, "start a dictation".into()));
        assert_eq!(question.0.take(), Some((Link::Stop, "end a dictation".into())));
        assert!(question.begin(Link::Start, "start a dictation".into()));
    }

    #[test]
    fn only_known_links_do_something() {
        let read = |url: &str| parse(&Url::parse(url).unwrap());
        for app in ["tandem", "meetily"] {
            let read = |rest: &str| read(&format!("{app}://{rest}"));
            assert_eq!(read("record"), Some(Link::Record));
            assert_eq!(read("record/"), Some(Link::Record));
            assert_eq!(read("record/start"), Some(Link::Start));
            assert_eq!(read("record/stop"), Some(Link::Stop));
            assert_eq!(read("mode?key=a%20b"), Some(Link::Mode("a b".into())));
            assert_eq!(read("again?id=1&mode=a"), Some(Link::Again { id: "1".into(), mode: "a".into() }));
            assert_eq!(read("settings"), Some(Link::Settings));
            assert_eq!(read("history"), Some(Link::History));
            for unknown in ["mode", "again?id=1", "record/delete", "quit"] {
                assert_eq!(read(unknown), None, "{unknown}");
            }
        }
        #[cfg(unix)]
        assert_eq!(read("file:///tmp/a%20b.MP3"), Some(Link::File("/tmp/a b.MP3".into())));
        assert_eq!(read("file:///etc/passwd"), None);
        for url in ["https://record", "tandem:record", "meetily:record"] {
            assert_eq!(read(url), None, "{url}");
        }
    }

    /// macOS brings only the links that are in this file.
    #[test]
    fn macos_knows_both_kinds_of_links() {
        let about = include_str!("../Info.plist");
        for app in ["tandem", "meetily"] {
            assert!(about.contains(&format!("<string>{app}</string>")), "{app}");
        }
    }
}
