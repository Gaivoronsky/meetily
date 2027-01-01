//! Starts and ends dictations and tells the window about them.

use super::ahead::{self, Writer};
use super::capture::{self, Capture, Copies, Listener, Recorded, SystemSound, LONGEST_SECONDS};
use super::key::{Key, ModeKey, Wish};
use super::live::{self, Shown};
use super::macos::{self, Effect, Shortcut, Target};
use super::microphones::{self, Choice};
use super::modes::{self, Mode, Modes, OtherSound};
use super::pictures::{Picture, Shot};
use super::process::{self, Job};
use super::prompt;
use super::settings::Settings;
use super::speech::Care;
use super::stream::Stream;
use super::vocabulary::Vocabulary;
use super::{send, speech, KeyEvent, Message, Outcome, CONTROLLER, IN_BACKGROUND, LISTENING, PROCESSING};
use crate::audio::awake::Awake;
use crate::audio::devices::{default_input_device, default_output_device, AudioDevice, DeviceType};
use crate::audio::permissions::{ask_for_microphone, microphone_access, MicrophoneAccess, MICROPHONE_REFUSED};
use crate::audio::transcription::engine::Missing;
use crate::config::DEFAULT_PARAKEET_MODEL;
use crate::recording_window::protocol::{Captured, Template};
use crate::recording_window::state::Phase;
use crate::recording_window::{is_hidden, show_dictation, show_offer, DictationOffer, DictationView};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::{CancellationToken, DropGuard};

/// Said while the text is being written
const MICROPHONE_LOST: &str = "The microphone was disconnected";
const NOTICE_SHOWN: Duration = Duration::from_secs(5);
/// With a button that takes some time to be found
const OFFER_SHOWN: Duration = Duration::from_secs(20);
/// Until the user closes it, but not for ever
const TEXT_SHOWN: Duration = Duration::from_secs(30 * 60);
const LIVE_INTERVAL: Duration = Duration::from_millis(500);
/// How often a missing model is looked for, which may be downloaded just now
const MODEL_INTERVAL: Duration = Duration::from_secs(5);
/// How often a copy is looked for that the language model will get
const COPY_INTERVAL: Duration = Duration::from_secs(1);
/// What was copied longer before the start is probably meant for something else, and must not go to a language model.
const COPY_AGE: Duration = Duration::from_secs(3);
/// More than the window shows, so that its first words do not change any more
const LIVE_SECONDS: usize = 20;
const TOGGLE: &str = "toggle";
const TALK: &str = "talk";
/// The extra key that only starts and stops. Then `TALK` only talks.
const SWITCH: &str = "switch";
const MOUSE: &str = "mouse";
const NEXT_MODE: &str = "next-mode";
/// The keys of the open list, with the key itself behind it
const LIST: &str = "list:";
const SEND: &str = "send";
const SEND_KEY: &str = "send-key";
const ANSWER: &str = "answer";
const MODE: &str = "mode:";
/// The start sound is heard before the volume goes down
const BEFORE_QUIET: f64 = 0.25;

/// Call it on the main thread, after the recording window.
pub fn start(app: &AppHandle) {
    let Ok(data_dir) = app.path().app_data_dir() else { return };
    let (sender, receiver) = unbounded_channel();
    if CONTROLLER.set(sender).is_err() {
        return;
    }
    let (jobs, waiting) = unbounded_channel();
    tauri::async_runtime::spawn(process_all(app.clone(), waiting));
    let (files, waiting) = unbounded_channel();
    tauri::async_runtime::spawn(process_files(app.clone(), waiting));
    tauri::async_runtime::spawn(unload_unused_model(app.clone()));
    let mut controller = Controller {
        app: app.clone(),
        data_dir,
        settings: Settings::default(),
        modes: Modes::default(),
        key: Key::default(),
        mode_key: ModeKey::default(),
        are_shortcuts_paused: false,
        has_card: false,
        choosing: None,
        is_list_open: false,
        progress: None,
        dictation: None,
        live_text: None,
        pictures: HashMap::new(),
        notice: None,
        next_notice: None,
        jobs,
        files,
    };
    macos::listen_to_drawing();
    controller.reload();
    // The large window offers the modes before the first dictation
    controller.show(None);
    // Tandem may have crashed during a dictation
    macos::restore_other_sound();
    macos::raise_microphone(false);
    let (app, dir, keep_days) = (app.clone(), controller.data_dir.clone(), controller.settings.keep_days);
    tauri::async_runtime::spawn(async move {
        if let Some(state) = app.try_state::<crate::state::AppState>() {
            if let Err(e) = super::history::bring_back(state.db_manager.pool(), &dir).await {
                log::error!("The sound in the second folder stays there: {}", e);
            }
            process::recover(&app, &dir).await;
            if let Err(e) = super::history::end_pending(state.db_manager.pool()).await {
                log::error!("Unfinished dictations are not marked: {}", e);
            }
            super::commands::remove_old(&app, state.db_manager.pool(), &dir, keep_days).await;
        }
    });
    tauri::async_runtime::spawn(controller.run(receiver));
}

/// One after another, so that the texts come in the order in which they were said.
async fn process_all(app: AppHandle, mut jobs: UnboundedReceiver<Job>) {
    while let Some(job) = jobs.recv().await {
        let (keep_days, reply_to) = (job.settings.keep_days, job.reply_to);
        // In a task of its own: a crash in one dictation must not end all the others
        let written = tauri::async_runtime::spawn({
            let app = app.clone();
            async move { process::run(&app, job).await }
        });
        let (outcome, text) = written.await.unwrap_or_else(|_| {
            end_answer(reply_to);
            (Outcome::Failed("Something went wrong. The sound is in the history.".into()), String::new())
        });
        PROCESSING.fetch_sub(1, Ordering::Relaxed);
        send(Message::Done(outcome, text));
        // Tandem can run for weeks
        if let (Some(state), Ok(dir)) = (app.try_state::<crate::state::AppState>(), app.path().app_data_dir()) {
            super::commands::remove_old(&app, state.db_manager.pool(), &dir, keep_days).await;
        }
    }
}

/// Files wait only for each other. A dictation goes on meanwhile.
async fn process_files(app: AppHandle, mut files: UnboundedReceiver<(PathBuf, Mode)>) {
    while let Some((path, mode)) = files.recv().await {
        let written = tauri::async_runtime::spawn({
            let app = app.clone();
            async move { process::file(&app, path, mode).await }
        });
        let outcome = written.await.unwrap_or_else(|_| Outcome::Failed("The file could not be written down.".into()));
        IN_BACKGROUND.fetch_sub(1, Ordering::Relaxed);
        send(Message::Done(outcome, String::new()));
    }
}

/// The setting, for the task below
static KEEP_MODEL_SECONDS: AtomicU64 = AtomicU64::new(60);
/// How long the task below waits if something still needs the model
const UNLOAD_AGAIN: Duration = Duration::from_secs(5);

/// Gives the memory of the model back some time after its last use.
async fn unload_unused_model(app: AppHandle) {
    let keep = || Duration::from_secs(KEEP_MODEL_SECONDS.load(Ordering::Relaxed));
    loop {
        // The next dictation is faster with a loaded model
        speech::LAST_USE.wait_until_over(keep).await;
        if !super::is_busy() && speech::LAST_USE.is_over(keep()) {
            if crate::audio::recording_commands::unload_model_after_dictation(&app).await {
                continue;
            }
            // Later
            speech::LAST_USE.note();
        }
        tokio::time::sleep(UNLOAD_AGAIN).await;
    }
}

/// Nothing was said for the card of Claude Code. It can be answered again.
fn end_answer(id: Option<u64>) {
    if let Some(id) = id {
        crate::agents::answer(id, "");
    }
}

/// Loads the model while the user speaks, and tells the window as long as there is none. Returns why it is not the one of
/// the mode, or nothing at all if the text cannot be written on this Mac.
async fn wait_for_model(app: &AppHandle, mode: &Mode) -> Option<Option<String>> {
    let tell = |missing, download_mb| send(Message::NoModel { voice_model: mode.voice_model.clone(), missing, download_mb });
    let mut is_missing = false;
    loop {
        if let Ok(note) = speech::prepare(app, mode).await {
            if is_missing {
                tell(None, None);
            }
            return Some(note);
        }
        // Other failures are reported when the text is needed, but nobody should speak in vain
        let missing = speech::missing(app, mode).await;
        if is_missing || missing.is_some() {
            tell(missing, offered_download(app, missing).await);
        }
        missing?;
        is_missing = true;
        tokio::time::sleep(MODEL_INTERVAL).await;
        if !super::is_listening() {
            return None;
        }
    }
}

async fn offered_download(app: &AppHandle, missing: Option<Missing>) -> Option<u32> {
    if missing == Some(Missing::NotDownloaded) { speech::offered_download(app).await } else { None }
}

/// The spellings that a voice model may be told, the same as at the end
fn words(data_dir: &Path, is_answer: bool) -> Vec<String> {
    Vocabulary::of_dictation(data_dir, is_answer).spellings().into_iter().map(str::to_string).collect()
}

/// Writes the finished parts of a long dictation, and shows the last words if the window wants them. Not as long as a
/// company writes them: `streamed` tells when that ends.
async fn write_live(app: AppHandle, mut listener: Listener, mut mode: Mode, words: Vec<String>, care: Care, mut writer: Option<Writer>, streamed: Option<CancellationToken>) {
    let Some(note) = wait_for_model(&app, &mode).await else { return };
    if note.is_some() {
        // Its own model is not there, and would be looked for again every time
        mode.voice_model = None;
    }
    loop {
        tokio::time::sleep(LIVE_INTERVAL).await;
        if let Some(following) = writer.take() {
            writer = following.step(&app, &mode, &words).await;
        }
        if !crate::recording_window::wants_live_text() || streamed.as_ref().is_some_and(|ended| !ended.is_cancelled()) {
            if super::is_listening() { continue } else { return }
        }
        let heard = tokio::task::spawn_blocking(move || {
            let recent = listener.recent(LIVE_SECONDS);
            (listener, recent)
        });
        let Ok((back, Some(recent))) = heard.await else { return };
        listener = back;
        match speech::preview(&app, recent, &mode, care).await {
            Ok(text) => crate::recording_window::show_dictation_text(text),
            Err(_) => return,
        }
    }
}

struct Running {
    /// What a company writes already. First, so that a discarded dictation goes nowhere from the first moment.
    stream: Option<Stream>,
    capture: Capture,
    /// `capture` is the microphone of the Mac itself
    is_built_in: bool,
    /// Another microphone is starting, and takes over when it is ready. Without this nobody wants it any more.
    next: Option<DropGuard>,
    /// Something is wrong, but the dictation goes on
    warning: Option<&'static str>,
    /// From the microphones before
    earlier: Recorded,
    /// What the computer plays, if the mode wants it
    system: Option<SystemSound>,
    /// The same on the disk
    copies: Copies,
    awake: Awake,
    started: Instant,
    target: Target,
    copied_text: Option<String>,
    /// See `macos::copy_count`, when the clipboard was read last. 0 if it was not read.
    read_copy: i32,
    mode: Mode,
    /// The request of Claude Code that this answers
    reply_to: Option<u64>,
    /// What was drawn on
    shots: Vec<Shot>,
    /// What is written already. `None` if the text will be cut in another way, so that everything is written after the stop.
    ahead: Option<ahead::Shared>,
    /// Nothing can write it
    missing: Option<Missing>,
    /// See `speech::offered_download`, together with `missing`
    download_mb: Option<u32>,
    shown: Shown,
}

impl Running {
    /// How much was said
    fn seconds(&self) -> f64 {
        self.earlier.seconds() + self.capture.seconds()
    }

    /// For how long a copy belongs to this dictation
    fn copy_age(&self) -> Duration {
        self.started.elapsed() + COPY_AGE
    }

    /// The copy on the disk has what the dictation has: what is not wanted any more must not come back after a crash.
    fn follow_system(&mut self, system: Option<SystemSound>) {
        self.copies.follow_system(system.as_ref());
        self.system = system;
    }
}

struct Notice {
    title: String,
    message: String,
    /// `message` is the text of a dictation
    is_text: bool,
    /// It says that a text is there
    is_done: bool,
    /// A model has to be chosen first
    offers_models: bool,
    /// Or this one comes after a click
    download_mb: Option<u32>,
    lasts: Duration,
    /// From when it is seen: until then the window may show a dictation
    until: Option<Instant>,
}

impl Notice {
    fn new(title: &str, message: String) -> Self {
        Self { title: title.to_string(), message, is_text: false, is_done: false, offers_models: false, download_mb: None, lasts: NOTICE_SHOWN, until: None }
    }
}

struct Controller {
    app: AppHandle,
    data_dir: PathBuf,
    settings: Settings,
    modes: Modes,
    key: Key,
    mode_key: ModeKey,
    are_shortcuts_paused: bool,
    /// Claude Code waits for an answer
    has_card: bool,
    /// The mode that is marked in the list, while the keys for the next one are held
    choosing: Option<String>,
    /// The same list, opened with a click on the pill. Nothing is held then.
    is_list_open: bool,
    /// Of the dictation that is being written, in percent, if it is a long one
    progress: Option<u8>,
    dictation: Option<Running>,
    /// What the mode of the last dictation wants, also while its text is written
    live_text: Option<bool>,
    /// Dictations that wait for these pictures of the screen
    pictures: HashMap<u32, oneshot::Sender<Picture>>,
    notice: Option<Notice>,
    /// It has nothing to do with the text, and comes after what is said about that
    next_notice: Option<Notice>,
    jobs: UnboundedSender<Job>,
    files: UnboundedSender<(PathBuf, Mode)>,
}

impl Controller {
    async fn run(mut self, mut messages: UnboundedReceiver<Message>) {
        let mut copies = tokio::time::interval(COPY_INTERVAL);
        copies.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            // What ends by itself: a notice, or a dictation that was forgotten or whose last press waits for a second one
            let deadline = match (&self.dictation, &self.notice) {
                (Some(running), _) => Some(self.key.stops_at().unwrap_or(running.started + Duration::from_secs(LONGEST_SECONDS as u64))),
                (None, notice) => notice.as_ref().and_then(|notice| notice.until),
            };
            let end = tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now).into());
            tokio::select! {
                // A second press that has already arrived is not too late
                biased;
                message = messages.recv() => match message {
                    Some(message) => self.receive(message).await,
                    None => return,
                },
                _ = end, if deadline.is_some() => {
                    if self.dictation.is_none() { self.notice = self.next_notice.take() } else if self.key.is_only_tapped() { self.cancel() } else { self.stop(false).await }
                }
                _ = copies.tick(), if self.waits_for_copy() => self.look_for_copy().await,
            }
            self.show(None);
        }
    }

    /// What is copied while the user speaks belongs to the dictation too, and the window tells what goes to the model.
    fn waits_for_copy(&self) -> bool {
        self.dictation.as_ref().is_some_and(|running| {
            !has_words(running.copied_text.as_deref()) && running.reply_to.is_none() && running.mode.context.copied_text && prompt::needs_model(&running.mode)
        })
    }

    async fn look_for_copy(&mut self) {
        let Some(running) = &mut self.dictation else { return };
        let (last, age) = (running.read_copy, running.copy_age());
        let look = move || {
            let count = macos::copy_count();
            // The content is read only once
            (count, if count == last { None } else { macos::copied_text(age) })
        };
        if let Ok((count, text)) = tokio::task::spawn_blocking(look).await {
            (running.read_copy, running.copied_text) = (count, text);
        }
    }

    fn reload(&mut self) {
        match Settings::load(&self.data_dir) {
            Ok(settings) => self.settings = settings,
            Err(e) => log::error!("The settings of dictation are not readable: {}", e),
        }
        match Modes::load(&self.data_dir) {
            Ok(modes) => self.modes = modes,
            Err(e) => log::error!("The modes of dictation are not readable: {}", e),
        }
        crate::agents::set_shortcut(self.settings.answer.clone());
        KEEP_MODEL_SECONDS.store(self.settings.keep_model_seconds, Ordering::Relaxed);
        speech::LAST_USE.keep_time_changed();
        crate::summary::summary_engine::set_idle_timeout(self.settings.keep_model_seconds);
        macos::watch_copies(self.modes.modes.iter().any(|mode| mode.context.copied_text && prompt::needs_model(mode)));
        crate::tray::let_click_dictate(&self.app, self.settings.menu_bar_dictates);
        crate::tray::show_in_dock(&self.app, self.settings.shows_in_dock);
        self.listen_to_keys();
    }

    fn listen_to_keys(&self) {
        let names: Vec<String> = self.modes.modes.iter().map(|mode| format!("{MODE}{}", mode.id)).collect();
        let list = self.settings.change_mode.as_ref().filter(|_| self.choosing.is_some());
        let list: Vec<(String, String)> = list.map(|keys| list_keys(keys, self.modes.modes.len())).unwrap_or_default();
        let mut shortcuts = Vec::new();
        if !self.are_shortcuts_paused {
            let general = [
                (TOGGLE, &self.settings.shortcut), (TALK, &self.settings.push_to_talk), (SWITCH, &self.settings.toggle_key), (MOUSE, &self.settings.mouse_button), (NEXT_MODE, &self.settings.change_mode),
            ];
            let own = names.iter().map(String::as_str).zip(self.modes.modes.iter().map(|mode| &mode.shortcut));
            // Only while it means something, so that it can be a key that other programs use
            let sending = [(SEND, &self.settings.send), (SEND_KEY, &self.settings.send_key)];
            // The extra key counts its presses itself
            let sending = sending.into_iter().filter(|(name, _)| self.dictation.is_some() && !(*name == SEND_KEY && self.settings.sends_with_extra_key()));
            // Only while there is something to answer, or an answer to end
            let is_answering = self.dictation.as_ref().is_some_and(|running| running.reply_to.is_some());
            let answering = (self.has_card || is_answering).then_some((ANSWER, &self.settings.answer));
            for (name, keys) in general.into_iter().chain(own).chain(sending).chain(answering) {
                if let Some(keys) = keys {
                    shortcuts.push(Shortcut { name, keys });
                }
            }
            // One of them can already be the shortcut of a mode, for example
            for (name, keys) in &list {
                if !shortcuts.iter().any(|shortcut| shortcut.keys == keys) {
                    shortcuts.push(Shortcut { name, keys });
                }
            }
        }
        macos::listen_to_keys(&shortcuts);
        macos::let_draw(self.settings.draws && !self.are_shortcuts_paused, self.dictation.is_some());
    }

    async fn receive(&mut self, message: Message) {
        match message {
            Message::Key { name, event, .. } if name == NEXT_MODE => {
                if event == KeyEvent::Down {
                    self.next_mode().await;
                }
            }
            Message::Key { name, event, .. } if name.starts_with(LIST) => {
                if event == KeyEvent::Down {
                    self.mark(&name[LIST.len()..]);
                }
            }
            Message::Key { name, event, at } if name == SEND || name == SEND_KEY => {
                if event == KeyEvent::Down {
                    self.key.end(at);
                    self.stop(true).await;
                }
            }
            Message::Key { name, event, at } if name == ANSWER => self.answer_key(event, at).await,
            Message::Key { name, event, .. } if self.only_changes_mode(&name, event) => {
                if event == KeyEvent::Down {
                    self.key.go_on();
                    self.choose(&name[MODE.len()..]).await;
                }
            }
            // The time of the key itself: it may have waited until the microphone was ready
            Message::Key { name, event, at: now } => {
                let is_dictating = self.dictation.is_some();
                let is_held = name == TALK && self.settings.toggle_key.is_some();
                let is_switch = name == SWITCH;
                let wish = match event {
                    KeyEvent::Down if is_held => self.key.hold(now, is_dictating),
                    KeyEvent::Up if is_held => self.key.let_go(now, self.settings.toggles_with_held_key()),
                    KeyEvent::Down if (name == TALK || is_switch) && self.settings.sends_with_extra_key() => self.key.press_or_send(now, is_dictating),
                    KeyEvent::Down if is_switch => self.key.switch(now, is_dictating),
                    KeyEvent::Up if is_switch => {
                        self.key.rest();
                        None
                    }
                    KeyEvent::Down => self.key.press(now, is_dictating),
                    KeyEvent::Up => self.key.release(now),
                    KeyEvent::Mixed => {
                        self.key.forget_first();
                        // Later it is an accident, and what was said must not be lost
                        if self.is_fresh(now) {
                            self.key.release(now);
                            self.cancel();
                        }
                        None
                    }
                };
                let mode = name.strip_prefix(MODE).map(str::to_string);
                let is_lone = name == TALK && Settings::is_lone_key(&self.settings.push_to_talk) || is_switch && Settings::is_lone_key(&self.settings.toggle_key);
                self.follow(wish, mode, !is_lone).await;
            }
            Message::Toggle => {
                let wish = if self.dictation.is_some() { Wish::Stop } else { Wish::Start };
                self.follow(Some(wish), None, true).await;
            }
            Message::Start => self.follow(Some(Wish::Start), None, true).await,
            Message::Stop => self.stop(false).await,
            Message::File(path) => self.write_file(path),
            Message::DrawStart => self.follow(Some(Wish::Start), None, true).await,
            Message::Drawn { number, age } => {
                if let Some(running) = &mut self.dictation {
                    let (sender, picture) = oneshot::channel();
                    running.shots.push(Shot { at: (running.seconds() - age).max(0.0), picture });
                    (running.ahead, running.stream) = (None, None);
                    self.pictures.insert(number, sender);
                }
            }
            // It goes to its dictation, even if that has ended meanwhile. Otherwise the file is deleted here.
            Message::Shot { number, path } => {
                if let (Some(sender), Some(picture)) = (self.pictures.remove(&number), path.map(Picture)) {
                    let _ = sender.send(picture);
                }
            }
            Message::Card(is_open) => {
                self.has_card = is_open;
                self.listen_to_keys();
            }
            Message::Answer(id) => {
                if self.dictation.is_none() {
                    self.begin_answer(Some(id)).await;
                }
            }
            Message::MicrophoneLost(id) => {
                if self.dictation.as_ref().is_some_and(|running| running.capture.id == id) && !self.change_microphone(true).await {
                    self.stop(false).await;
                    self.notify(MICROPHONE_LOST, "Only what you said before is written.".into());
                }
            }
            Message::MicrophoneChosen => {
                self.change_microphone(false).await;
            }
            // The dictation is over, the user has chosen another one, or it has gone in the last moment
            Message::MicrophoneReady { capture, unwanted, .. } if unwanted.is_cancelled() || capture.is_lost() => capture.let_go(),
            Message::MicrophoneReady { capture, is_default, .. } => {
                self.go_on_with(capture, false).await;
                if self.settings.raises_microphone && is_default {
                    macos::raise_microphone(true);
                }
            }
            Message::Cancel => self.cancel(),
            Message::Dismiss => {
                self.notice = self.next_notice.take();
                self.is_list_open = false;
            }
            Message::ChooseMode(id) => self.choose(&id).await,
            Message::ModeKeysUp => self.finish_choosing().await,
            Message::ShowModes => {
                // The window belongs to what runs
                if self.dictation.is_none() && PROCESSING.load(Ordering::Relaxed) == 0 {
                    self.notice = None;
                    self.is_list_open = true;
                }
            }
            Message::StopChoosing => self.close_list(),
            // The window is drawn after every message
            Message::Slow => {
                let _ = self.app.emit(live::CHANGED, live::now());
            }
            Message::Progress(percent) => self.progress = percent,
            Message::NoModel { voice_model, missing, download_mb } => {
                // The user can have gone to another mode meanwhile
                if let Some(running) = self.dictation.as_mut().filter(|running| running.mode.voice_model == voice_model) {
                    (running.missing, running.download_mb) = (missing, download_mb);
                }
            }
            Message::LiveText(is_wanted) => self.live_text = Some(is_wanted),
            Message::Download => self.download(),
            Message::Reload => {
                self.reload();
                crate::tray::update_microphones(&self.app);
            }
            Message::PauseShortcuts(paused) => {
                self.are_shortcuts_paused = paused;
                self.listen_to_keys();
            }
            Message::SoundElsewhere(folder) => {
                let (title, message) = about_sound(folder);
                self.next_notice = Some(Notice { lasts: OFFER_SHOWN, ..Notice::new(title, message) });
            }
            Message::Done(outcome, text) => {
                self.tell(outcome, text).await;
                if self.notice.is_none() {
                    self.notice = self.next_notice.take();
                }
            }
            Message::CopyText => {
                if let Some(notice) = self.notice.take().filter(|notice| notice.is_text) {
                    macos::copy(&notice.message, !self.settings.clipboard_history);
                    self.notice = self.next_notice.take();
                }
            }
        }
    }

    /// The key of a mode, while a dictation runs in another one
    fn only_changes_mode(&mut self, name: &str, event: KeyEvent) -> bool {
        let running = self.dictation.as_ref().map(|running| running.mode.id.as_str());
        name.strip_prefix(MODE).is_some_and(|mode| self.mode_key.changes(mode, event, running))
    }

    /// `is_sure`: not a modifier that can still turn out to be a shortcut of another program
    async fn follow(&mut self, wish: Option<Wish>, mode: Option<String>, is_sure: bool) {
        match wish {
            Some(Wish::Start) if self.dictation.is_none() => {
                // The key of a mode also makes it the active one
                if let Some(mode) = &mode {
                    self.choose(mode).await;
                }
                self.begin(mode, None, is_sure).await
            }
            Some(Wish::Stop) => self.stop(false).await,
            Some(Wish::Send) => self.stop(true).await,
            // Without one, the window says why it did not start
            Some(Wish::Discard) if self.dictation.is_some() => self.cancel(),
            _ => {}
        }
    }

    /// The same as the other keys, but only for the card of Claude Code
    async fn answer_key(&mut self, event: KeyEvent, at: Instant) {
        let is_answering = self.dictation.as_ref().map(|running| running.reply_to.is_some());
        if is_answering == Some(false) {
            // The user speaks to another program
            return;
        }
        let wish = match event {
            KeyEvent::Down => self.key.press(at, is_answering == Some(true)),
            KeyEvent::Up => self.key.release(at),
            KeyEvent::Mixed => None,
        };
        match wish {
            Some(Wish::Start) => self.begin_answer(None).await,
            Some(Wish::Stop | Wish::Send) => self.stop(false).await,
            Some(Wish::Discard) | None => {}
        }
    }

    async fn begin_answer(&mut self, id: Option<u64>) {
        if let Some(reply) = crate::agents::begin_answer(id) {
            self.begin(None, Some(reply), true).await;
        }
    }

    fn cancel(&mut self) {
        self.notice = None;
        self.key.forget_first();
        // A second press on the way back from the first one
        if self.dictation.is_none() {
            return;
        }
        LISTENING.store(false, Ordering::Relaxed);
        if let Some(running) = self.dictation.take() {
            end_answer(running.reply_to);
        }
        self.listen_to_keys();
        macos::raise_microphone(false);
        macos::restore_other_sound();
    }

    /// Started just before, so nothing was said yet. `at` is the time of the key, which may have waited.
    fn is_fresh(&self, at: Instant) -> bool {
        self.dictation.as_ref().is_some_and(|running| at.saturating_duration_since(running.started) < Duration::from_secs(1))
    }

    /// For this dictation, or for the next one. While the modifiers of the shortcut are held, each press goes one
    /// further in the list, and their release chooses.
    async fn next_mode(&mut self) {
        // The keys go on with the list that a click has opened
        self.is_list_open = false;
        let current = self.dictation.as_ref().map_or(&self.modes.active().id, |running| &running.mode.id);
        let current = self.choosing.as_ref().unwrap_or(current);
        let index = self.modes.modes.iter().position(|mode| &mode.id == current).map_or(0, |index| index + 1);
        let next = self.modes.modes[index % self.modes.modes.len()].id.clone();
        let is_first = self.choosing.replace(next).is_none();
        let has_modifiers = self.settings.change_mode.as_ref().is_some_and(|keys| keys.contains('+'));
        if !has_modifiers {
            self.finish_choosing().await;
            // Without the list nothing else tells what was chosen
            if self.dictation.is_none() {
                let title = self.modes.active().name.clone();
                let lasts = Duration::from_millis(1800);
                self.notice = Some(Notice { title, message: "Mode of the next dictation".into(), is_text: false, is_done: false, offers_models: false, download_mb: None, lasts, until: None });
            }
            return;
        }
        if is_first {
            self.notice = None;
            self.listen_to_keys();
            tauri::async_runtime::spawn(async {
                while macos::are_modifiers_down() {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                send(Message::ModeKeysUp);
            });
        }
    }

    /// The arrow keys and the numbers move the mark. The release chooses, as after the other key.
    fn mark(&mut self, key: &str) {
        let Some(current) = &self.choosing else { return };
        let line = self.modes.modes.iter().position(|mode| &mode.id == current).unwrap_or(0);
        if let Some(line) = line_for(key, line, self.modes.modes.len()) {
            self.choosing = Some(self.modes.modes[line].id.clone());
        }
    }

    async fn finish_choosing(&mut self) {
        let Some(id) = self.choosing.clone() else { return };
        self.choose(&id).await;
    }

    /// Its keys belong to the other programs again.
    fn close_list(&mut self) {
        self.is_list_open = false;
        if self.choosing.take().is_some() {
            self.listen_to_keys();
        }
    }

    /// By hand, so it also stays for the next dictations
    async fn choose(&mut self, id: &str) {
        // A click in the list ends the choice with the keys
        self.close_list();
        let Some(mode) = self.modes.modes.iter().find(|mode| mode.id == id) else { return };
        // The dictation stays where it began
        let mode = self.dictation.as_ref().map_or_else(|| mode.clone(), |running| at(mode, &running.target, running.reply_to.is_some()));
        self.modes.active = mode.id.clone();
        if let Err(e) = Modes::activate(&self.data_dir, id) {
            log::error!("The mode is not remembered: {}", e);
        }
        let wants_system = mode.system_sound && self.dictation.as_ref().is_none_or(|running| running.reply_to.is_none());
        if let Some(running) = &mut self.dictation {
            if !ahead::is_same_voice(&running.mode, &mode) {
                running.ahead = None;
            }
            running.stream.take_if(|stream| !stream.fits(&self.app, &mode));
            if running.mode.voice_model != mode.voice_model {
                running.missing = None;
                let (app, mode) = (self.app.clone(), mode.clone());
                tauri::async_runtime::spawn(async move { wait_for_model(&app, &mode).await });
            }
            self.live_text = mode.live_text;
            running.shown.rename(&mode.name);
            running.mode = mode;
            if !wants_system {
                // What the others have said does not belong to this mode, and must not go to its company
                running.follow_system(None);
            }
        }
        if wants_system && self.dictation.as_ref().is_some_and(|running| running.system.is_none()) {
            macos::restore_other_sound();
            let system = self.system_sound().await;
            if let Some(running) = &mut self.dictation {
                running.follow_system(system);
            }
        }
        let _ = self.app.emit("dictation-changed", ());
        crate::tray::update_tray_menu(&self.app);
    }

    /// `reply`: for an agent, with the program of its session and its name. `is_sure`: see `follow`
    async fn begin(&mut self, mode: Option<String>, reply: Option<(u64, Option<String>, &'static str)>, is_sure: bool) {
        self.finish_choosing().await;
        // A press that waits belongs to a dictation that did not start
        self.key.forget_first();
        self.is_list_open = false;
        self.notice = None;
        let reply_to = reply.as_ref().map(|(id, ..)| *id);
        if let Some((title, message)) = refusal(microphone_access()) {
            return self.refuse(reply_to, title, message);
        }
        // From the first word on, nothing of it belongs to a meeting that is being recorded
        LISTENING.store(true, Ordering::Relaxed);
        let _ = self.app.emit(live::STARTING, ());
        self.show(Some(Phase::Starting));
        let started = Instant::now();
        let opened = async {
            let choice = self.microphone().await?;
            let (capture, is_helper) = open(&choice).await?;
            anyhow::Ok((choice, capture, is_helper))
        };
        let wanted = async {
            let target = macos::target().await;
            let target = match reply {
                Some((_, app_id, agent)) => Target { app_id, app_name: Some(agent.into()), ..Default::default() },
                None => target,
            };
            let chosen = mode.and_then(|id| self.modes.modes.iter().find(|mode| mode.id == id));
            let mode = chosen.unwrap_or_else(|| self.modes.choose(target.app_id.as_deref(), target.url.as_deref()));
            // From here on there is only this one mode, also after the stop
            let mode = at(mode, &target, reply_to.is_some());
            // Not only after the microphone is open, so that less music is recorded
            let other_sound = self.other_sound(&mode);
            let can_be_early = is_sure && !(mode.system_sound && reply_to.is_none()) && leaves_start_sound(other_sound, &self.settings);
            let is_early = can_be_early && !crate::audio::recording_commands::is_recording().await;
            if is_early {
                macos::quiet_other_sound(other_sound, 0.0);
            }
            (target, mode, is_early)
        };
        let (opened, (target, mode, is_early)) = tokio::join!(opened, wanted);
        let (choice, capture, is_helper) = match opened {
            Ok(opened) => opened,
            Err(e) => {
                log::error!("The microphone does not start: {}", e);
                macos::restore_other_sound();
                return self.refuse(reply_to, "Dictation did not start", "The microphone is not available.");
            }
        };
        let (read_copy, copied_text) = if mode.context.copied_text { (macos::copy_count(), macos::copied_text(started.elapsed() + COPY_AGE)) } else { (0, None) };
        if self.settings.raises_microphone && choice.is_default && !is_helper {
            macos::raise_microphone(true);
        }
        macos::play_effect(&self.settings, Effect::Start);
        // In a call the others must still be heard
        // Only the user answers an agent, not what a video or a call says
        let system = if mode.system_sound && reply_to.is_none() { self.system_sound().await } else { None };
        if system.is_none() && !crate::audio::recording_commands::is_recording().await {
            let delay = if self.settings.has_effects() { BEFORE_QUIET } else { 0.0 };
            let other_sound = self.other_sound(&mode);
            // The pause is sent again: the music that goes on after the last dictation can have begun only now
            if !is_early || other_sound == OtherSound::Pause {
                macos::quiet_other_sound(other_sound, delay);
            }
            if other_sound == OtherSound::Pause {
                macos::mute_what_plays_on(delay);
            }
        }
        let care = Care::of(&self.settings);
        let (writer, ahead) = ahead::is_possible(&mode).then(|| Writer::new(capture.listener(Vec::new()), Vec::new(), care)).unzip();
        let words = words(&self.data_dir, reply_to.is_some());
        let stream = Stream::start(&self.app, capture.listener(Vec::new()), &mode, words.clone(), care);
        let streamed = stream.as_ref().map(Stream::ended);
        tauri::async_runtime::spawn(write_live(self.app.clone(), capture.listener(Vec::new()), mode.clone(), words, care, writer, streamed));
        let mut copies = Copies::new(super::history::writable_folder(&self.data_dir));
        copies.follow(&capture);
        copies.follow_system(system.as_ref());
        let is_built_in = is_helper || choice.is_built_in;
        let next = is_helper.then(|| bring(choice, capture.listener(Vec::new())));
        self.live_text = mode.live_text;
        let tell = { let app = self.app.clone(); move |live| { let _ = app.emit(live::CHANGED, live); } };
        let shown = Shown::new(mode.name.clone(), target.app_id.clone(), target.app_name.clone(), tell);
        self.dictation = Some(Running {
            stream, capture, is_built_in, next, warning: warning(is_built_in), earlier: Recorded::default(), system, copies,
            awake: Awake::new("Dictation", true), started, target, copied_text, read_copy, mode, reply_to, shots: Vec::new(), ahead,
            missing: None, download_mb: None, shown,
        });
        self.listen_to_keys();
    }

    /// Nothing is recorded, and the user is told why. An agent can still be answered.
    fn refuse(&mut self, reply_to: Option<u64>, title: &str, message: &str) {
        LISTENING.store(false, Ordering::Relaxed);
        let _ = self.app.emit(live::NOT_STARTED, ());
        end_answer(reply_to);
        macos::play_effect(&self.settings, Effect::Empty);
        self.notify(title, message.into());
    }

    fn other_sound(&self, mode: &Mode) -> OtherSound {
        mode.other_sound.unwrap_or(self.settings.other_sound)
    }

    /// Without it the dictation has only the voice.
    async fn system_sound(&mut self) -> Option<SystemSound> {
        match SystemSound::start().await {
            Ok(system) => Some(system),
            Err(e) => {
                log::error!("The sound of the computer is not recorded: {}", e);
                None
            }
        }
    }

    fn write_file(&mut self, path: PathBuf) {
        IN_BACKGROUND.fetch_add(1, Ordering::Relaxed);
        let _ = self.files.send((path, self.modes.active().clone()));
    }

    /// Goes on with the microphone that is the right one now. If the last one `is_lost`, another one has to listen at
    /// once. Returns false if there is none.
    async fn change_microphone(&mut self, is_lost: bool) -> bool {
        let Some(running) = &mut self.dictation else { return true };
        // Whatever is starting was wanted before this
        running.next = None;
        let opened = async {
            let choice = self.microphone().await?;
            if !is_lost && choice.is_slow {
                return Ok((choice, None));
            }
            let opened = open(&choice).await?;
            anyhow::Ok((choice, Some(opened)))
        };
        let (choice, is_helper) = match opened.await {
            Ok((choice, Some((capture, is_helper)))) => {
                self.go_on_with(capture, is_helper || choice.is_built_in).await;
                (choice, is_helper)
            }
            // The one that listens now helps out
            Ok((choice, None)) => (choice, true),
            Err(e) => {
                log::error!("The dictation does not go on with another microphone: {}", e);
                return false;
            }
        };
        if let Some(running) = self.dictation.as_mut().filter(|_| is_helper) {
            running.next = Some(bring(choice, running.capture.listener(Vec::new())));
        }
        true
    }

    /// From now on this microphone listens instead of the last one.
    async fn go_on_with(&mut self, mut capture: Capture, is_built_in: bool) {
        let Some(running) = &mut self.dictation else { return };
        capture.take_over(&running.capture);
        running.copies.follow(&capture);
        (running.is_built_in, running.warning) = (is_built_in, warning(is_built_in));
        let last = std::mem::replace(&mut running.capture, capture);
        let earlier = std::mem::take(&mut running.earlier);
        let joined = tokio::task::spawn_blocking(move || {
            let earlier = earlier.then(last.finish());
            let recent = earlier.recent(LIVE_SECONDS);
            // The first parts are not written before that
            let whole = (earlier.seconds() < ahead::LONG_SECONDS as f64).then(|| earlier.recent(ahead::LONG_SECONDS));
            (earlier, recent, whole)
        });
        // What was written until now ends in the middle of a sound that goes on in another one
        running.ahead = None;
        let (recent, whole) = match joined.await {
            Ok((earlier, recent, whole)) => {
                running.earlier = earlier;
                (recent, whole)
            }
            Err(e) => {
                log::error!("The sound of the last microphone is lost: {}", e);
                Default::default()
            }
        };
        match (&running.stream, &whole) {
            (Some(stream), Some(whole)) => stream.go_on(whole.clone(), running.capture.listener(Vec::new())),
            _ => running.stream = None,
        }
        let whole = whole.filter(|_| ahead::is_possible(&running.mode));
        let care = Care::of(&self.settings);
        let (writer, ahead) = whole.map(|whole| Writer::new(running.capture.listener(Vec::new()), whole, care)).unzip();
        running.ahead = ahead;
        let words = words(&self.data_dir, running.reply_to.is_some());
        let streamed = running.stream.as_ref().map(Stream::ended);
        tauri::async_runtime::spawn(write_live(self.app.clone(), running.capture.listener(recent), running.mode.clone(), words, care, writer, streamed));
    }

    /// The one that the user wants now
    async fn microphone(&self) -> anyhow::Result<Choice> {
        let preferences = crate::audio::recording_preferences::load_recording_preferences(&self.app).await?;
        let mut there = crate::audio::devices::microphones();
        if capture::is_one_waiting() {
            // The headset of a moment ago may still be starting. It is not ready, even if macOS calls it running
            there.iter_mut().for_each(|microphone| microphone.is_running = false);
        }
        let of_system = default_input_device();
        let name = of_system.as_ref().ok().map(|device| device.name.as_str());
        let choice = microphones::choose(&there, preferences.preferred_mic_device.as_deref(), name, &self.settings, macos::is_lid_closed());
        match choice {
            Some(choice) => Ok(choice),
            None => Err(of_system.err().unwrap_or_else(|| anyhow::anyhow!("There is no microphone"))),
        }
    }

    async fn stop(&mut self, sends: bool) {
        self.key.forget_first();
        // The keys can still be down, for example those that are held to talk
        self.finish_choosing().await;
        // Return belongs to the program where the user has asked for it, not to the one that is in front later
        let sends = sends.then(macos::program);
        let Some(running) = self.dictation.take() else { return };
        let (said, copy_age) = (running.seconds(), running.copy_age());
        let if_silent = why_silent(running.is_built_in && macos::is_lid_closed(), said, running.started.elapsed());
        let Running { stream, capture, next, earlier, system, copies, target, copied_text, mode, reply_to, mut shots, awake, ahead, shown, .. } = running;
        // A headset that is still starting would only spoil the sound of the music
        drop((awake, next));
        // What was copied while the user spoke
        let copied_text = if mode.context.copied_text { macos::copied_text(copy_age).or(copied_text) } else { None };
        if let Some(number) = macos::finish_drawing().await {
            let (sender, picture) = oneshot::channel();
            shots.push(Shot { at: said, picture });
            self.pictures.insert(number, sender);
        }
        // The pictures cut the text, and the sound of the Mac is not in the parts
        let is_whole = shots.is_empty() && system.is_none();
        let (ahead, stream) = (ahead.filter(|_| is_whole), stream.filter(|_| is_whole));
        self.show(Some(Phase::Processing));
        self.listen_to_keys();
        let system = self.sound_the_end(&capture, system).await.filter(|_| mode.system_sound && reply_to.is_none());
        // Closing waits for the device
        let recorded = tokio::task::spawn_blocking(move || earlier.then(capture.finish())).await;
        LISTENING.store(false, Ordering::Relaxed);
        macos::raise_microphone(false);
        match recorded {
            Ok(recorded) => {
                PROCESSING.fetch_add(1, Ordering::Relaxed);
                // Saved at once, also while an earlier dictation is still being written
                let saved = tauri::async_runtime::spawn(process::keep(self.app.clone(), recorded, system, copies, mode.name.clone(), target.clone(), reply_to.is_some(), shown));
                let _ = self.jobs.send(Job { saved, mode, target, copied_text, settings: self.settings.clone(), sends, reply_to, shots, ahead, stream, if_silent });
            }
            Err(e) => {
                log::error!("The sound of a dictation is lost: {}", e);
                end_answer(reply_to);
                self.notify("Dictation failed", "The recorded sound could not be read.".into());
            }
        }
    }

    /// The answer to the key that ends a dictation. It is not in the dictation: neither the microphone nor the tap of the
    /// system hears it, except for a headset, which plays it into the ear and may listen a moment longer.
    async fn sound_the_end(&self, capture: &Capture, system: Option<SystemSound>) -> Option<Recorded> {
        let is_worn = capture.far.as_ref().is_some_and(|name| default_output_device().is_ok_and(|output| &output.name == name));
        if !is_worn {
            capture.hear_out().await;
        }
        let system = system.map(SystemSound::finish);
        // First, because a lower volume would take the sound away too
        macos::restore_other_sound();
        macos::play_effect(&self.settings, Effect::End);
        if is_worn {
            capture.hear_out().await;
        }
        system
    }

    async fn tell(&mut self, outcome: Outcome, text: String) {
        let has_text = matches!(outcome, Outcome::Inserted | Outcome::MaybeInserted { .. } | Outcome::Copied { needs_permission: false });
        // In a meeting the window belongs to the meeting
        let is_wanted = self.settings.window_stays && !is_hidden() && has_text && !text.is_empty();
        if is_wanted && !crate::audio::recording_commands::is_recording().await {
            self.notice = Some(Notice { title: String::new(), message: text, is_text: true, is_done: true, offers_models: false, download_mb: None, lasts: TEXT_SHOWN, until: None });
            return;
        }
        let is_done = leaves_text(&outcome);
        let missing = if let Outcome::NoModel(missing) = outcome { Some(missing) } else { None };
        if is_hidden() && is_missed(&outcome, self.settings.auto_paste) {
            // Macs can hold notifications back, and nothing else of the dictation is on the screen
            macos::play_effect(&self.settings, Effect::Empty);
        }
        match outcome {
            Outcome::Inserted => return,
            Outcome::MaybeInserted { is_copied } => self.notify(
                "Did the text appear?",
                if is_copied { "If not, press ⌘V where you want it." } else { "If not, it is in the dictations." }.into(),
            ),
            Outcome::Copied { needs_permission: false } => {
                self.notify("Copied to the clipboard", "Press ⌘V where you want the text.".into())
            }
            Outcome::Copied { needs_permission: true } => self.notify(
                "Copied to the clipboard",
                "To insert text, allow Tandem in System Settings, Privacy & Security, Accessibility.".into(),
            ),
            Outcome::Interrupted => self.notify("You went to another program", "Press ⌘V where you want the rest of the text.".into()),
            Outcome::Incomplete(reason) => self.notify("The text is there", reason.into()),
            Outcome::OnlyPictures => self.notify("Nothing was said", "The picture is in the dictations.".into()),
            Outcome::NoSpeech(reason) => {
                macos::play_effect(&self.settings, Effect::Empty);
                self.notify("No voice found", reason.into())
            }
            Outcome::FileWritten(name) => self.notify("The file is written down", format!("{name} is in the dictations.")),
            Outcome::WrittenAgain => self.notify("The dictation is written again", "The new text is in the dictations.".into()),
            Outcome::Failed(reason) => self.notify("Dictation failed", reason),
            Outcome::NoModel(missing) => self.notify("Nothing was written", format!("{}. The sound is in the dictations.", explain(missing))),
        }
        let download_mb = offered_download(&self.app, missing).await;
        if let Some(notice) = &mut self.notice {
            notice.is_done = is_done;
            if missing.is_some() {
                (notice.offers_models, notice.download_mb, notice.lasts) = (true, download_mb, OFFER_SHOWN);
            }
        }
    }

    /// The usual voice model, after a click on the button with its size. The interface shows how it goes.
    fn download(&mut self) {
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = crate::parakeet_engine::commands::parakeet_download_model(app, DEFAULT_PARAKEET_MODEL.to_string()).await {
                log::error!("The voice model was not downloaded: {}", e);
            }
        });
        match &mut self.dictation {
            // `wait_for_model` looks again in a moment
            Some(running) => running.missing = running.missing.map(|_| Missing::Downloading),
            None => self.notify("The voice model is downloading", "When it is there, process the dictation again. It is in the dictations.".into()),
        }
    }

    fn notify(&mut self, title: &str, message: String) {
        self.notice = Some(Notice::new(title, message));
    }

    /// `phase` is what happens while the controller itself waits
    fn show(&mut self, phase: Option<Phase>) {
        let modes: Vec<_> = self.modes.modes.iter().map(|mode| Template { id: mode.id.clone(), name: mode.name.clone() }).collect();
        let keys = |is_answer| end_keys(&self.settings, is_answer).filter(|_| !self.are_shortcuts_paused);
        show_offer(DictationOffer { modes: modes.clone(), mode: self.modes.active().id.clone(), shortcut: keys(false) });
        let is_free = phase.is_none() && self.dictation.is_none() && PROCESSING.load(Ordering::Relaxed) == 0 && !self.is_list_open;
        if let Some(notice) = self.notice.as_mut().filter(|notice| is_free && notice.until.is_none()) {
            notice.until = Some(Instant::now() + notice.lasts);
        }
        let running = self.dictation.as_ref();
        let phase = match (phase, running, PROCESSING.load(Ordering::Relaxed), &self.notice) {
            (Some(phase), ..) => phase,
            // The list needs a window
            (None, None, 0, None) if self.choosing.is_some() || self.is_list_open => Phase::Failed,
            (None, Some(_), ..) => Phase::Recording,
            (None, None, 1.., _) => Phase::Processing,
            (None, None, 0, Some(_)) => Phase::Failed,
            (None, None, 0, None) => return show_dictation(None),
        };
        let notice = self.notice.as_ref().filter(|_| phase == Phase::Failed);
        let is_answer = running.is_some_and(|running| running.reply_to.is_some());
        show_dictation(Some(DictationView {
            phase,
            title: notice.map(|notice| notice.title.clone()),
            message: match phase {
                Phase::Processing => super::SLOW.lock().unwrap_or_else(|e| e.into_inner()).map(|company| format!("Slow connection to {company}")),
                // Without a sound a model is of no use either
                Phase::Recording => running.and_then(|running| running.warning.or(running.missing.map(explain))).map(str::to_string),
                _ => notice.map(|notice| notice.message.clone()),
            },
            is_text: notice.is_some_and(|notice| notice.is_text),
            is_done: notice.is_some_and(|notice| notice.is_done),
            offers_models: match running {
                Some(running) => running.warning.is_none() && running.missing == Some(Missing::NotDownloaded),
                None => notice.is_some_and(|notice| notice.offers_models),
            },
            download_mb: running.map_or_else(|| notice.and_then(|notice| notice.download_mb), |running| running.download_mb),
            started: running.map_or_else(Instant::now, |running| running.started),
            shortcut: keys(is_answer),
            cancel: self.settings.cancel.clone(),
            modes,
            choosing: self.choosing.clone(),
            is_list_open: self.is_list_open,
            mode: running.map_or(&self.modes.active().id, |running| &running.mode.id).clone(),
            place: running.and_then(|running| place(&running.mode, &running.target, is_answer)),
            captured: running.map(|running| captured(&running.mode, &running.target, running.copied_text.as_deref(), is_answer)).unwrap_or_default(),
            progress: self.progress.filter(|_| phase == Phase::Processing),
            live_text: self.live_text,
        }));
    }
}

/// Starts the chosen microphone, or the one of the Mac if that needs its time: the first words must not be lost. Then the
/// answer is true, and the chosen one is still missing.
async fn open(choice: &Choice) -> anyhow::Result<(Capture, bool)> {
    let device = |name: &str| AudioDevice::new(name.to_string(), DeviceType::Input);
    if let Some(helper) = &choice.helper {
        match Capture::start(&device(helper)).await {
            Ok(capture) => return Ok((capture, true)),
            Err(e) => log::warn!("The microphone of the Mac does not help out: {}", e),
        }
    }
    let mut capture = Capture::start(&device(&choice.name)).await?;
    capture.far = choice.is_far.then(|| choice.name.clone());
    Ok((capture, false))
}

/// Starts it in the background, while `current` listens. It is not kept if the answer is dropped before it is ready.
fn bring(choice: Choice, current: Listener) -> DropGuard {
    let unwanted = CancellationToken::new();
    let guard = unwanted.clone().drop_guard();
    tauri::async_runtime::spawn(async move {
        let device = AudioDevice::new(choice.name.clone(), DeviceType::Input);
        match capture::start_behind(Capture::start_waiting(&device), current, &unwanted).await {
            Ok(Some(mut capture)) => {
                capture.far = choice.is_far.then_some(choice.name);
                send(Message::MicrophoneReady { capture, is_default: choice.is_default, unwanted })
            }
            Ok(None) => {}
            Err(e) => log::warn!("The dictation goes on without the other microphone: {}", e),
        }
    });
    guard
}

/// Without the permission a microphone starts too, but hears nothing. Returns what to tell the user.
fn refusal(access: MicrophoneAccess) -> Option<(&'static str, &'static str)> {
    match access {
        MicrophoneAccess::Allowed => None,
        MicrophoneAccess::Refused => Some(("Tandem may not use the microphone", MICROPHONE_REFUSED)),
        MicrophoneAccess::NotAsked => {
            // The dictation cannot wait for the answer
            tauri::async_runtime::spawn(ask_for_microphone());
            Some(("Tandem needs the microphone", "Allow it, and then start again."))
        }
    }
}

/// Whether the start sound can still be heard after this, or there is none: then other sound becomes quiet while the
/// microphone is still opening. The filter waits, because it changes the devices.
fn leaves_start_sound(wanted: OtherSound, settings: &Settings) -> bool {
    match wanted {
        OtherSound::Pause => true,
        OtherSound::Lower | OtherSound::Mute => !settings.has_effects(),
        OtherSound::Muffle | OtherSound::Keep => false,
    }
}

/// The folder of the app cannot be written. What is said about the sound then
fn about_sound(folder: Option<PathBuf>) -> (&'static str, String) {
    match folder {
        Some(folder) => {
            let folder = crate::agents::short_path(&folder.to_string_lossy());
            ("The sound is in another folder", format!("Tandem cannot write into its own. Until the next start it is in {folder}."))
        }
        None => ("The sound was not saved", "Tandem cannot write it to the disk. Only the text is in the history.".into()),
    }
}

/// While the dictation runs
fn warning(is_built_in: bool) -> Option<&'static str> {
    (is_built_in && macos::is_lid_closed()).then_some("The Mac is closed: no microphone")
}

/// The most likely reason, if nothing is heard in a dictation. `said` and `lasted` are seconds of sound and of time.
fn why_silent(is_off: bool, said: f64, lasted: Duration) -> &'static str {
    if is_off {
        "The Mac is closed, and its own microphone is off then."
    } else if said < 0.3 && lasted > Duration::from_secs(1) {
        "The microphone was not ready yet. Wait until the wave moves."
    } else {
        "Nothing was said, or the microphone is too quiet."
    }
}

/// Short, because during a dictation it stands next to the buttons
fn explain(missing: Missing) -> &'static str {
    match missing {
        Missing::NotDownloaded => "There is no voice model",
        Missing::Downloading => "The voice model is downloading",
    }
}

/// The keys at the button that ends a dictation
fn end_keys(settings: &Settings, is_answer: bool) -> Option<String> {
    let own = settings.answer.as_ref().filter(|_| is_answer);
    own.or(settings.shortcut.as_ref()).or(settings.toggle_key.as_ref()).or(settings.push_to_talk.as_ref()).or(settings.mouse_button.as_ref()).cloned()
}

/// The keys for the list while those of `change_mode` are held, with their names: up, down and the numbers of the modes
fn list_keys(change_mode: &str, modes: usize) -> Vec<(String, String)> {
    // Without a modifier there is nothing to hold, and no list
    let Some((held, _)) = change_mode.rsplit_once('+') else { return Vec::new() };
    let arrows = ["ArrowUp", "ArrowDown"].map(str::to_string).into_iter();
    arrows.chain((1..=modes.min(9)).map(|number| format!("Digit{number}"))).map(|key| (format!("{LIST}{key}"), format!("{held}+{key}"))).collect()
}

/// The line that a key marks in a list with `count` of them
fn line_for(key: &str, current: usize, count: usize) -> Option<usize> {
    match key {
        "ArrowUp" => Some((current + count - 1) % count),
        "ArrowDown" => Some((current + 1) % count),
        _ => key.strip_prefix("Digit")?.parse::<usize>().ok()?.checked_sub(1).filter(|line| *line < count),
    }
}

/// A mode with what is tuned where the dictation began. An answer goes to an agent, not to the program of its session.
fn at(mode: &Mode, target: &Target, is_answer: bool) -> Mode {
    if is_answer { mode.clone() } else { mode.at(target.app_id.as_deref(), target.url.as_deref()) }
}

/// Where a dictation began, if its mode looks at it. An agent has its name there.
fn place(mode: &Mode, target: &Target, is_answer: bool) -> Option<String> {
    if !is_answer && !(prompt::needs_model(mode) && mode.context.application) {
        return None;
    }
    let site = target.url.as_deref().filter(|url| url.starts_with("http")).and_then(modes::host);
    site.or_else(|| target.app_name.clone())
}

/// Whether there is a text now, if only on the clipboard or in the history. The dot in the menu bar tells it.
fn leaves_text(outcome: &Outcome) -> bool {
    match outcome {
        Outcome::Inserted | Outcome::MaybeInserted { .. } | Outcome::Copied { .. } | Outcome::Incomplete(_) | Outcome::FileWritten(_) | Outcome::WrittenAgain => true,
        Outcome::Interrupted | Outcome::OnlyPictures | Outcome::NoSpeech(_) | Outcome::Failed(_) | Outcome::NoModel(_) => false,
    }
}

/// The user waits for a text that is not where the cursor is. For a silent dictation there is the same sound anyway.
fn is_missed(outcome: &Outcome, auto_paste: bool) -> bool {
    match outcome {
        // Nothing else was wanted
        Outcome::Copied { .. } => auto_paste,
        Outcome::Interrupted | Outcome::OnlyPictures | Outcome::Failed(_) | Outcome::NoModel(_) => true,
        Outcome::Inserted | Outcome::MaybeInserted { .. } | Outcome::Incomplete(_) | Outcome::NoSpeech(_) | Outcome::FileWritten(_) | Outcome::WrittenAgain => false,
    }
}

/// The language model does not get a text without any, see `prompt::build`
fn has_words(text: Option<&str>) -> bool {
    text.is_some_and(|text| !text.trim().is_empty())
}

/// What the language model gets besides the words, as `process` takes it
fn captured(mode: &Mode, target: &Target, copied_text: Option<&str>, is_answer: bool) -> Vec<Captured> {
    if !prompt::needs_model(mode) {
        return Vec::new();
    }
    let has_selected = mode.context.selected_text && has_words(target.selected_text.as_deref());
    let has_copied = mode.context.copied_text && !is_answer && has_words(copied_text);
    [(has_selected, Captured::Selected), (has_copied, Captured::Copied)].into_iter().filter(|(has, _)| *has).map(|(_, what)| what).collect()
}

#[cfg(test)]
mod tests {
    use super::super::modes::{ContextChoice, Preset, Tuning};
    use super::super::settings::Effects;
    use super::*;

    const ALL: ContextChoice = ContextChoice { application: true, window: false, copied_text: true, selected_text: true };

    fn mode(preset: Preset, context: ContextChoice) -> Mode {
        Mode { preset, context, ..Default::default() }
    }

    #[test]
    fn the_button_has_the_keys_that_work() {
        let settings = Settings { answer: Some("F5".into()), push_to_talk: Some("MetaRight".into()), ..Default::default() };
        assert_eq!(end_keys(&settings, false).as_deref(), Some("alt+Space"));
        assert_eq!(end_keys(&settings, true).as_deref(), Some("F5"));
        let settings = Settings { shortcut: None, ..settings };
        assert_eq!(end_keys(&settings, false).as_deref(), Some("MetaRight"));
        assert_eq!(end_keys(&Settings { toggle_key: Some("Fn".into()), ..settings.clone() }, false).as_deref(), Some("Fn"));
        let settings = Settings { push_to_talk: None, mouse_button: Some("Mouse4".into()), ..settings };
        assert_eq!(end_keys(&settings, false).as_deref(), Some("Mouse4"));
        assert_eq!(end_keys(&Settings { mouse_button: None, ..settings }, false), None);
    }

    #[test]
    fn the_list_takes_only_keys_that_have_a_line() {
        let keys = |change_mode, modes| list_keys(change_mode, modes).into_iter().map(|(_, keys)| keys).collect::<Vec<_>>();
        assert_eq!(keys("alt+shift+KeyK", 2), ["alt+shift+ArrowUp", "alt+shift+ArrowDown", "alt+shift+Digit1", "alt+shift+Digit2"]);
        assert_eq!(keys("cmd+KeyM", 12).last().unwrap(), "cmd+Digit9");
        assert!(keys("F5", 3).is_empty());
        assert_eq!(list_keys("alt+KeyK", 1)[2], ("list:Digit1".to_string(), "alt+Digit1".to_string()));
    }

    #[test]
    fn the_arrows_go_round_and_a_number_goes_to_its_line() {
        assert_eq!(line_for("ArrowDown", 2, 3), Some(0));
        assert_eq!(line_for("ArrowUp", 0, 3), Some(2));
        assert_eq!(line_for("ArrowUp", 2, 3), Some(1));
        assert_eq!(line_for("Digit3", 0, 3), Some(2));
        // The list has changed meanwhile
        assert_eq!(line_for("Digit4", 0, 3), None);
        assert_eq!(line_for("Digit0", 0, 3), None);
    }

    #[test]
    fn the_dot_is_green_whenever_the_window_says_that_the_text_is_there() {
        let done = [Outcome::Inserted, Outcome::Copied { needs_permission: true }, Outcome::Incomplete("It was not sent."), Outcome::FileWritten("a.wav".into())];
        assert!(done.iter().all(leaves_text));
        assert!(![Outcome::Interrupted, Outcome::NoSpeech(""), Outcome::OnlyPictures, Outcome::Failed("No model.".into()), Outcome::NoModel(Missing::Downloading)].iter().any(leaves_text));
    }

    #[test]
    fn without_a_window_a_text_that_did_not_arrive_is_heard() {
        let missed = [Outcome::Copied { needs_permission: false }, Outcome::Interrupted, Outcome::Failed("No model.".into()), Outcome::NoModel(Missing::Downloading)];
        assert!(missed.iter().all(|outcome| is_missed(outcome, true)));
        assert!(!is_missed(&missed[0], false) && is_missed(&missed[1], false));
        // The last one has its sound with every style
        let others = [Outcome::Inserted, Outcome::MaybeInserted { is_copied: true }, Outcome::FileWritten("a.wav".into()), Outcome::NoSpeech("")];
        assert!(!others.iter().any(|outcome| is_missed(outcome, true)));
    }

    #[test]
    fn a_lower_volume_does_not_take_the_start_sound_away() {
        let early = |settings: &Settings| [OtherSound::Pause, OtherSound::Mute, OtherSound::Lower, OtherSound::Muffle, OtherSound::Keep].map(|wanted| leaves_start_sound(wanted, settings));
        let heard = Settings::default();
        assert!(heard.has_effects());
        assert_eq!(early(&heard), [true, false, false, false, false]);
        for silent in [Settings { effects: Effects::Off, ..heard.clone() }, Settings { volume: 0.0, ..heard }] {
            assert_eq!(early(&silent), [true, true, true, false, false]);
        }
    }

    #[test]
    fn a_silent_dictation_tells_the_likely_reason() {
        let why = |is_off, said, lasted| why_silent(is_off, said, Duration::from_millis(lasted));
        assert!(why(true, 4.0, 4100).contains("closed") && why(true, 0.0, 4100).contains("closed"));
        // The keys were held and released while a headset was starting
        assert!(why(false, 0.0, 1800).contains("not ready yet"));
        // A tap by mistake, and a long silence
        assert!(why(false, 0.1, 300).contains("Nothing was said") && why(false, 9.0, 9200).contains("Nothing was said"));
    }

    #[test]
    fn a_sound_in_another_folder_is_told_with_its_place() {
        let (title, message) = about_sound(Some("/Volumes/Disk/recordings/dictations".into()));
        assert!(title.contains("another folder") && message.contains("/Volumes/Disk/recordings/dictations"));
        assert!(about_sound(None).0.contains("not saved"));
    }

    #[test]
    fn a_dictation_without_permission_says_so() {
        assert_eq!(refusal(MicrophoneAccess::Allowed), None);
        let (title, message) = refusal(MicrophoneAccess::Refused).unwrap();
        assert!(title.contains("may not use the microphone") && message.contains("Privacy & Security, Microphone"));
    }

    #[test]
    fn a_mode_is_tuned_where_the_dictation_began_but_not_for_an_answer() {
        let app = "com.apple.Terminal";
        let tuned = |id: &str, language: &str| Mode {
            id: id.into(), language: Some("de".into()), apps: vec![app.into()],
            tunings: [(app.to_string(), Tuning { language: Some(language.into()), ..Default::default() })].into(), ..Default::default()
        };
        let target = Target { app_id: Some(app.into()), ..Default::default() };
        let (one, other) = (tuned("one", "en"), tuned("other", "en"));
        assert_eq!(at(&one, &target, false).language.as_deref(), Some("en"));
        assert_eq!(at(&one, &target, true), one);
        assert_eq!(at(&one, &Target::default(), false), one);
        // What was written until a change of the mode stays only if the language is the same there
        assert!(ahead::is_same_voice(&at(&one, &target, false), &at(&other, &target, false)));
        assert!(!ahead::is_same_voice(&at(&one, &target, false), &at(&tuned("other", "ru"), &target, false)));
        assert!(!ahead::is_same_voice(&at(&one, &target, false), &other));
    }

    #[test]
    fn the_place_is_named_where_the_mode_looks_at_it() {
        let mail = Target { app_name: Some("Mail".into()), ..Default::default() };
        let site = Target { app_name: Some("Safari".into()), url: Some("https://www.example.com/inbox?token=1".into()), ..Default::default() };
        let blank = Target { url: Some("about:blank".into()), ..site.clone() };
        let of = |mode: &Mode, target: &Target| place(mode, target, false);
        let sees = mode(Preset::Super, ALL);
        assert_eq!(of(&sees, &mail).as_deref(), Some("Mail"));
        assert_eq!(of(&sees, &site).as_deref(), Some("example.com"));
        assert_eq!(of(&sees, &blank).as_deref(), Some("Safari"));
        assert_eq!(of(&mode(Preset::Message, ContextChoice::default()), &mail), None);
        assert_eq!(of(&mode(Preset::VoiceToText, ALL), &mail), None);
        let agent = Target { app_name: Some("Claude Code".into()), ..Default::default() };
        assert_eq!(place(&Mode::default(), &agent, true).as_deref(), Some("Claude Code"));
    }

    #[test]
    fn only_what_the_model_gets_has_a_sign() {
        let target = Target { selected_text: Some("old".into()), ..Default::default() };
        let of = |mode: &Mode, copied, is_answer| captured(mode, &target, copied, is_answer);
        let sees = mode(Preset::Super, ALL);
        assert_eq!(of(&sees, Some("copied"), false), [Captured::Selected, Captured::Copied]);
        assert_eq!(of(&sees, Some(" \n"), false), [Captured::Selected]);
        assert_eq!(of(&sees, Some("copied"), true), [Captured::Selected]);
        assert_eq!(captured(&sees, &Target::default(), None, false), []);
        let copies = mode(Preset::Custom, ContextChoice { copied_text: true, ..Default::default() });
        assert_eq!(of(&copies, Some("copied"), false), [Captured::Copied]);
        // Without a language model nothing goes anywhere
        assert_eq!(of(&mode(Preset::VoiceToText, ALL), Some("copied"), false), []);
        assert_eq!(of(&Mode { speakers: true, ..sees.clone() }, Some("copied"), false), []);
    }
}
