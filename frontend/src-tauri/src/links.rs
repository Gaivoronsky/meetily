//! Links that other programs can open, for example from a launcher or a shell: `open -g meetily://record`.
//!
//! A web page can open them too. So links that use the microphone or change something work only after the
//! user has allowed them in the settings.

use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Url};

#[derive(Debug, PartialEq, Eq)]
enum Link {
    /// Start a dictation, or stop the running one
    Record,
    Start,
    Stop,
    Mode(String),
    Settings,
    History,
    /// A sound or a video, opened with Meetily
    File(std::path::PathBuf),
}

impl Link {
    fn needs_permission(&self) -> bool {
        // Pages cannot open files, only the user and programs of this computer
        !matches!(self, Self::Settings | Self::History | Self::File(_))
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
    if url.scheme() != "meetily" {
        return None;
    }
    match (url.host_str()?, url.path().trim_matches('/')) {
        ("record", "") => Some(Link::Record),
        ("record", "start") => Some(Link::Start),
        ("record", "stop") => Some(Link::Stop),
        ("mode", "") => url.query_pairs().find(|(name, _)| name == "key").map(|(_, id)| Link::Mode(id.into_owned())),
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
    use crate::dictation::{send, Message};
    for url in urls {
        let link = parse(url);
        if link.as_ref().is_some_and(Link::needs_permission) && !crate::dictation::allows_links(app) {
            log::warn!("A link was not followed: links may not control dictation");
            show(app, "open-settings", Some("dictation"));
            continue;
        }
        match link {
            Some(Link::Record) => send(Message::Toggle),
            Some(Link::Start) => send(Message::Start),
            Some(Link::Stop) => send(Message::Stop),
            Some(Link::Mode(id)) => send(Message::ChooseMode(id)),
            Some(Link::Settings) => show(app, "open-settings", None),
            Some(Link::History) => show(app, "open-dictations", None),
            Some(Link::File(path)) => send(Message::File(path)),
            // Without the address: it may hold anything
            None => log::warn!("An unknown link was opened"),
        }
    }
}

fn show(app: &AppHandle, event: &str, section: Option<&str>) {
    crate::tray::focus_main_window(app);
    if let Err(e) = app.emit(event, section) {
        log::error!("Failed to emit {}: {}", event, e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_cannot_use_the_microphone() {
        for link in [Link::Record, Link::Start, Link::Stop, Link::Mode("a".into())] {
            assert!(link.needs_permission());
        }
        assert!(!Link::Settings.needs_permission() && !Link::History.needs_permission());
    }

    #[test]
    fn only_known_links_do_something() {
        let read = |url: &str| parse(&Url::parse(url).unwrap());
        assert_eq!(read("meetily://record"), Some(Link::Record));
        assert_eq!(read("meetily://record/"), Some(Link::Record));
        assert_eq!(read("meetily://record/start"), Some(Link::Start));
        assert_eq!(read("meetily://record/stop"), Some(Link::Stop));
        assert_eq!(read("meetily://mode?key=a%20b"), Some(Link::Mode("a b".into())));
        assert_eq!(read("meetily://settings"), Some(Link::Settings));
        assert_eq!(read("meetily://history"), Some(Link::History));
        #[cfg(unix)]
        assert_eq!(read("file:///tmp/a%20b.MP3"), Some(Link::File("/tmp/a b.MP3".into())));
        assert_eq!(read("file:///etc/passwd"), None);
        for url in ["meetily://mode", "meetily://record/delete", "meetily://quit", "https://record", "meetily:record"] {
            assert_eq!(read(url), None, "{url}");
        }
    }
}
