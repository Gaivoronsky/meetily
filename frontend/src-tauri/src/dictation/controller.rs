//! Starts and ends dictations and tells the window about them.

use super::capture::{Capture, Listener, Recorded, SafeCopy, SystemSound, LONGEST_SECONDS};
use super::key::{Key, Wish};
use super::macos::{self, Awake, Shortcut, Target};
use super::modes::{Mode, Modes};
use super::pictures::{Picture, Shot};
use super::process::{self, Job};
use super::settings::Settings;
use super::{send, speech, KeyEvent, Message, Outcome, CONTROLLER, IN_BACKGROUND, LISTENING, PROCESSING};
use crate::audio::devices::{default_input_device, device_from_id, AudioDevice, DeviceType};
use crate::recording_window::protocol::Template;
use crate::recording_window::state::Phase;
use crate::recording_window::{show_dictation, DictationView};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;

/// Said while the text is being written
const MICROPHONE_LOST: &str = "The microphone was disconnected";
/// The last word is still on its way when the user lets go
const TAIL: Duration = Duration::from_millis(200);
const NOTICE_SHOWN: Duration = Duration::from_secs(5);
/// Until the user closes it, but not for ever
const TEXT_SHOWN: Duration = Duration::from_secs(30 * 60);
const LIVE_INTERVAL: Duration = Duration::from_millis(500);
/// More than the window shows, so that its first words do not change any more
const LIVE_SECONDS: usize = 20;
const TOGGLE: &str = "toggle";
const TALK: &str = "talk";
const NEXT_MODE: &str = "next-mode";
const SEND: &str = "send";
const SEND_KEY: &str = "send-key";
const ANSWER: &str = "answer";
const MODE: &str = "mode:";
/// The start sound is heard before everything else gets quiet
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
        are_shortcuts_paused: false,
        has_card: false,
        choosing: None,
        dictation: None,
        pictures: HashMap::new(),
        notice: None,
        jobs,
        files,
    };
    macos::listen_to_drawing();
    controller.reload();
    // Meetily may have crashed during a dictation
    macos::restore_other_sound();
    macos::raise_microphone(false);
    let (app, dir, keep_days) = (app.clone(), controller.data_dir.clone(), controller.settings.keep_days);
    tauri::async_runtime::spawn(async move {
        if let Some(state) = app.try_state::<crate::state::AppState>() {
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
        // Meetily can run for weeks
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
static KEEP_MODEL_SECONDS: AtomicU64 = AtomicU64::new(300);

/// Gives the memory of the model back some time after its last use.
async fn unload_unused_model(app: AppHandle) {
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        // The next dictation is faster with a loaded model
        if !super::is_busy() && speech::is_unused_for(Duration::from_secs(KEEP_MODEL_SECONDS.load(Ordering::Relaxed))) {
            crate::audio::recording_commands::unload_model_after_dictation(&app).await;
        }
    }
}

/// Nothing was said for the card of Claude Code. It can be answered again.
fn end_answer(id: Option<u64>) {
    if let Some(id) = id {
        crate::agents::answer(id, "");
    }
}

/// Loads the model while the user speaks, and shows the last words if the window wants them.
async fn write_live(app: AppHandle, mut listener: Listener, language: Option<String>) {
    // Failures are reported when the text is needed
    if speech::prepare(&app).await.is_err() {
        return;
    }
    loop {
        tokio::time::sleep(LIVE_INTERVAL).await;
        if !crate::recording_window::wants_live_text() {
            if super::is_listening() { continue } else { return }
        }
        let heard = tokio::task::spawn_blocking(move || {
            let recent = listener.recent(LIVE_SECONDS);
            (listener, recent)
        });
        let Ok((back, Some(recent))) = heard.await else { return };
        listener = back;
        match speech::preview(&app, recent, language.clone()).await {
            Ok(text) => crate::recording_window::show_dictation_text(text),
            Err(_) => return,
        }
    }
}

struct Running {
    capture: Capture,
    /// From the microphones before
    earlier: Recorded,
    /// What the computer plays, if the mode wants it
    system: Option<SystemSound>,
    /// All of the microphone on the disk
    copies: Vec<SafeCopy>,
    awake: Awake,
    started: Instant,
    target: Target,
    copied_text: Option<String>,
    mode: Mode,
    /// The request of Claude Code that this answers
    reply_to: Option<u64>,
    /// What was drawn on
    shots: Vec<Shot>,
}

impl Running {
    /// How much was said
    fn seconds(&self) -> f64 {
        self.earlier.seconds() + self.capture.seconds()
    }
}

struct Notice {
    title: String,
    message: String,
    /// `message` is the text of a dictation
    is_text: bool,
    lasts: Duration,
    /// From when it is seen: until then the window may show a dictation
    until: Option<Instant>,
}

struct Controller {
    app: AppHandle,
    data_dir: PathBuf,
    settings: Settings,
    modes: Modes,
    key: Key,
    are_shortcuts_paused: bool,
    /// Claude Code waits for an answer
    has_card: bool,
    /// The mode that is marked in the list, while the keys for the next one are held
    choosing: Option<String>,
    dictation: Option<Running>,
    /// Dictations that wait for these pictures of the screen
    pictures: HashMap<u32, oneshot::Sender<Picture>>,
    notice: Option<Notice>,
    jobs: UnboundedSender<Job>,
    files: UnboundedSender<(PathBuf, Mode)>,
}

impl Controller {
    async fn run(mut self, mut messages: UnboundedReceiver<Message>) {
        loop {
            // What ends by itself: a notice, or a dictation that was forgotten
            let deadline = match (&self.dictation, &self.notice) {
                (Some(running), _) => Some(running.started + Duration::from_secs(LONGEST_SECONDS as u64)),
                (None, notice) => notice.as_ref().and_then(|notice| notice.until),
            };
            let end = tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now).into());
            tokio::select! {
                message = messages.recv() => match message {
                    Some(message) => self.receive(message).await,
                    None => return,
                },
                _ = end, if deadline.is_some() => {
                    if self.dictation.is_some() { self.stop(false).await } else { self.notice = None }
                }
            }
            self.show(None);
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
        crate::tray::let_click_dictate(&self.app, self.settings.menu_bar_dictates);
        crate::tray::show_in_dock(&self.app, self.settings.shows_in_dock);
        self.listen_to_keys();
    }

    fn listen_to_keys(&self) {
        let names: Vec<String> = self.modes.modes.iter().map(|mode| format!("{MODE}{}", mode.id)).collect();
        let mut shortcuts = Vec::new();
        if !self.are_shortcuts_paused {
            let general = [(TOGGLE, &self.settings.shortcut), (TALK, &self.settings.push_to_talk), (NEXT_MODE, &self.settings.change_mode)];
            let own = names.iter().map(String::as_str).zip(self.modes.modes.iter().map(|mode| &mode.shortcut));
            // Only while it means something, so that it can be a key that other programs use
            let sending = [(SEND, &self.settings.send), (SEND_KEY, &self.settings.send_key)];
            let sending = sending.into_iter().filter(|_| self.dictation.is_some());
            // Only while there is something to answer, or an answer to end
            let is_answering = self.dictation.as_ref().is_some_and(|running| running.reply_to.is_some());
            let answering = (self.has_card || is_answering).then_some((ANSWER, &self.settings.answer));
            for (name, keys) in general.into_iter().chain(own).chain(sending).chain(answering) {
                if let Some(keys) = keys {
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
            Message::Key { name, event, .. } if name == SEND || name == SEND_KEY => {
                if event == KeyEvent::Down {
                    self.stop(true).await;
                }
            }
            Message::Key { name, event, at } if name == ANSWER => self.answer_key(event, at).await,
            // The time of the key itself: it may have waited until the microphone was ready
            Message::Key { name, event, at: now } => {
                let wish = match event {
                    KeyEvent::Down => self.key.press(now, self.dictation.is_some()),
                    KeyEvent::Up => self.key.release(now),
                    KeyEvent::Mixed => {
                        // Later it is an accident, and what was said must not be lost
                        if self.is_fresh(now) {
                            self.key.release(now);
                            self.cancel();
                        }
                        None
                    }
                };
                let mode = name.strip_prefix(MODE).map(str::to_string);
                self.follow(wish, mode).await;
            }
            Message::Toggle => {
                let wish = if self.dictation.is_some() { Wish::Stop } else { Wish::Start };
                self.follow(Some(wish), None).await;
            }
            Message::Start => self.follow(Some(Wish::Start), None).await,
            Message::Stop => self.stop(false).await,
            Message::File(path) => self.write_file(path),
            Message::DrawStart => self.follow(Some(Wish::Start), None).await,
            Message::Drawn { number, age } => {
                if let Some(running) = &mut self.dictation {
                    let (sender, picture) = oneshot::channel();
                    running.shots.push(Shot { at: (running.seconds() - age).max(0.0), picture });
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
                if self.dictation.as_ref().is_some_and(|running| running.capture.id == id) && !self.change_microphone().await {
                    self.stop(false).await;
                    self.notify(MICROPHONE_LOST, "Only what you said before is written.".into());
                }
            }
            Message::MicrophoneChosen => {
                self.change_microphone().await;
            }
            Message::Cancel => self.cancel(),
            Message::Dismiss => self.notice = None,
            Message::ChooseMode(id) => self.choose(&id).await,
            Message::ModeKeysUp => self.finish_choosing().await,
            Message::StopChoosing => self.choosing = None,
            // The window is drawn after every message
            Message::Slow => {}
            Message::Reload => {
                self.reload();
                crate::tray::update_tray_menu(&self.app);
            }
            Message::PauseShortcuts(paused) => {
                self.are_shortcuts_paused = paused;
                self.listen_to_keys();
            }
            Message::Done(outcome, text) => self.tell(outcome, text).await,
            Message::CopyText => {
                if let Some(notice) = self.notice.take().filter(|notice| notice.is_text) {
                    macos::copy(&notice.message, !self.settings.clipboard_history);
                }
            }
        }
    }

    async fn follow(&mut self, wish: Option<Wish>, mode: Option<String>) {
        match wish {
            Some(Wish::Start) if self.dictation.is_none() => self.begin(mode, None).await,
            Some(Wish::Stop) => self.stop(false).await,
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
            Some(Wish::Stop) => self.stop(false).await,
            None => {}
        }
    }

    async fn begin_answer(&mut self, id: Option<u64>) {
        if let Some(reply) = crate::agents::begin_answer(id) {
            self.begin(None, Some(reply)).await;
        }
    }

    fn cancel(&mut self) {
        self.notice = None;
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
                self.notice = Some(Notice { title, message: "Mode of the next dictation".into(), is_text: false, lasts, until: None });
            }
            return;
        }
        if is_first {
            self.notice = None;
            tauri::async_runtime::spawn(async {
                while macos::are_modifiers_down() {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                send(Message::ModeKeysUp);
            });
        }
    }

    async fn finish_choosing(&mut self) {
        let Some(id) = self.choosing.take() else { return };
        self.choose(&id).await;
    }

    /// By hand, so it also stays for the next dictations
    async fn choose(&mut self, id: &str) {
        // A click in the list ends the choice with the keys
        self.choosing = None;
        let Some(mode) = self.modes.modes.iter().find(|mode| mode.id == id).cloned() else { return };
        self.modes.active = mode.id.clone();
        if let Err(e) = Modes::activate(&self.data_dir, id) {
            log::error!("The mode is not remembered: {}", e);
        }
        let wants_system = mode.system_sound && self.dictation.as_ref().is_none_or(|running| running.reply_to.is_none());
        if let Some(running) = &mut self.dictation {
            running.mode = mode;
            if !wants_system {
                // What the others have said does not belong to this mode, and must not go to its company
                running.system = None;
            }
        }
        if wants_system && self.dictation.as_ref().is_some_and(|running| running.system.is_none()) {
            macos::restore_other_sound();
            let system = self.system_sound().await;
            if let Some(running) = &mut self.dictation {
                running.system = system;
            }
        }
        use tauri::Emitter;
        let _ = self.app.emit("dictation-changed", ());
        crate::tray::update_tray_menu(&self.app);
    }

    /// `reply`: for an agent, with the program of its session and its name
    async fn begin(&mut self, mode: Option<String>, reply: Option<(u64, Option<String>, &'static str)>) {
        self.finish_choosing().await;
        self.notice = None;
        // From the first word on, nothing of it belongs to a meeting that is being recorded
        LISTENING.store(true, Ordering::Relaxed);
        self.show(Some(Phase::Starting));
        let started = Instant::now();
        let (device, is_default) = match self.microphone().await {
            Ok((device, is_default)) => (Ok(device), is_default),
            Err(e) => (Err(e), false),
        };
        let (capture, target) = tokio::join!(
            async {
                match device {
                    Ok(device) => Capture::start(&device).await,
                    Err(e) => Err(e),
                }
            },
            macos::target(),
        );
        let (reply_to, target) = match reply {
            Some((id, app_id, agent)) => (Some(id), Target { app_id, app_name: Some(agent.into()), ..Default::default() }),
            None => (None, target),
        };
        let capture = match capture {
            Ok(capture) => capture,
            Err(e) => {
                log::error!("The microphone does not start: {}", e);
                LISTENING.store(false, Ordering::Relaxed);
                end_answer(reply_to);
                return self.notify("Dictation did not start", "The microphone is not available.".into());
            }
        };
        let chosen = mode.and_then(|id| self.modes.modes.iter().find(|mode| mode.id == id));
        let mode = chosen.unwrap_or_else(|| self.modes.choose(target.app_id.as_deref(), target.url.as_deref())).clone();
        let copied_text = if mode.context.copied_text { macos::copied_text() } else { None };
        if self.settings.raises_microphone && is_default {
            macos::raise_microphone(true);
        }
        macos::play_effect(&self.settings, true);
        // In a call the others must still be heard
        // Only the user answers an agent, not what a video or a call says
        let system = if mode.system_sound && reply_to.is_none() { self.system_sound().await } else { None };
        if system.is_none() && !crate::audio::recording_commands::is_recording().await {
            let wanted = mode.other_sound.unwrap_or(self.settings.other_sound);
            macos::quiet_other_sound(wanted, BEFORE_QUIET);
        }
        tauri::async_runtime::spawn(write_live(self.app.clone(), capture.listener(), mode.language.clone()));
        let copies = capture.keep_safe(&self.data_dir.join("dictations")).into_iter().collect();
        self.dictation = Some(Running {
            capture, earlier: Recorded::default(), system, copies, awake: Awake::new(), started, target, copied_text, mode, reply_to, shots: Vec::new(),
        });
        self.listen_to_keys();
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

    /// Goes on with the microphone that is the right one now. Returns false if there is none.
    async fn change_microphone(&mut self) -> bool {
        if self.dictation.is_none() {
            return true;
        }
        let started = match self.microphone().await {
            Ok((device, _)) => Capture::start(&device).await,
            Err(e) => Err(e),
        };
        let capture = match started {
            Ok(capture) => capture,
            Err(e) => {
                log::error!("The dictation does not go on with another microphone: {}", e);
                return false;
            }
        };
        let Some(running) = &mut self.dictation else { return true };
        running.copies.extend(capture.keep_safe(&self.data_dir.join("dictations")));
        tauri::async_runtime::spawn(write_live(self.app.clone(), capture.listener(), running.mode.language.clone()));
        let last = std::mem::replace(&mut running.capture, capture);
        match tokio::task::spawn_blocking(move || last.finish()).await {
            Ok(recorded) => running.earlier = std::mem::take(&mut running.earlier).then(recorded),
            Err(e) => log::error!("The sound of the last microphone is lost: {}", e),
        }
        true
    }

    /// The microphone, and whether it is the one of the system
    async fn microphone(&self) -> anyhow::Result<(AudioDevice, bool)> {
        use cpal::traits::{DeviceTrait, HostTrait};
        let preferences = crate::audio::recording_preferences::load_recording_preferences(&self.app).await?;
        let wanted = preferences.preferred_mic_device.and_then(|id| device_from_id(&id, DeviceType::Input).ok());
        let there: Vec<String> =
            cpal::default_host().input_devices().map(|devices| devices.filter_map(|device| device.name().ok()).collect()).unwrap_or_default();
        if let Some(wanted) = wanted.filter(|wanted| there.contains(&wanted.name)) {
            return Ok((wanted, false));
        }
        let of_system = default_input_device();
        let chosen = self.settings.microphone(&there, of_system.as_ref().ok().map(|device| device.name.as_str()));
        match chosen {
            Some(name) => Ok((AudioDevice::new(name.clone(), DeviceType::Input), false)),
            None => Ok((of_system?, true)),
        }
    }

    async fn stop(&mut self, sends: bool) {
        // The keys can still be down, for example those that are held to talk
        self.finish_choosing().await;
        // Return belongs to the program where the user has asked for it, not to the one that is in front later
        let sends = sends.then(macos::program);
        let Some(running) = self.dictation.take() else { return };
        let said = running.seconds();
        let Running { capture, earlier, system, copies, target, copied_text, mode, reply_to, mut shots, awake, .. } = running;
        drop(awake);
        // What was copied while the user spoke
        let copied_text = if mode.context.copied_text { macos::copied_text().or(copied_text) } else { None };
        if let Some(number) = macos::finish_drawing().await {
            let (sender, picture) = oneshot::channel();
            shots.push(Shot { at: said, picture });
            self.pictures.insert(number, sender);
        }
        self.show(Some(Phase::Processing));
        self.listen_to_keys();
        tokio::time::sleep(TAIL).await;
        let system = system.filter(|_| mode.system_sound && reply_to.is_none()).map(SystemSound::finish);
        // Closing waits for the device
        let recorded = tokio::task::spawn_blocking(move || earlier.then(capture.finish())).await;
        LISTENING.store(false, Ordering::Relaxed);
        macos::raise_microphone(false);
        macos::restore_other_sound();
        macos::play_effect(&self.settings, false);
        match recorded {
            Ok(recorded) => {
                PROCESSING.fetch_add(1, Ordering::Relaxed);
                // Saved at once, also while an earlier dictation is still being written
                let saved = tauri::async_runtime::spawn(process::keep(self.app.clone(), recorded, system, copies, mode.name.clone(), target.clone()));
                let _ = self.jobs.send(Job { saved, mode, target, copied_text, settings: self.settings.clone(), sends, reply_to, shots });
            }
            Err(e) => {
                log::error!("The sound of a dictation is lost: {}", e);
                end_answer(reply_to);
                self.notify("Dictation failed", "The recorded sound could not be read.".into());
            }
        }
    }

    async fn tell(&mut self, outcome: Outcome, text: String) {
        let has_text = matches!(outcome, Outcome::Inserted | Outcome::MaybeInserted { .. } | Outcome::Copied { needs_permission: false });
        // In a meeting the window belongs to the meeting
        let is_wanted = self.settings.window_stays && has_text && !text.is_empty();
        if is_wanted && !crate::audio::recording_commands::is_recording().await {
            self.notice = Some(Notice { title: String::new(), message: text, is_text: true, lasts: TEXT_SHOWN, until: None });
            return;
        }
        match outcome {
            Outcome::Inserted => {}
            Outcome::MaybeInserted { is_copied } => self.notify(
                "Did the text appear?",
                if is_copied { "If not, press ⌘V where you want it." } else { "If not, it is in the dictations." }.into(),
            ),
            Outcome::Copied { needs_permission: false } => {
                self.notify("Copied to the clipboard", "Press ⌘V where you want the text.".into())
            }
            Outcome::Copied { needs_permission: true } => self.notify(
                "Copied to the clipboard",
                "To insert text, allow Meetily in System Settings, Privacy & Security, Accessibility.".into(),
            ),
            Outcome::Interrupted => self.notify("You went to another program", "Press ⌘V where you want the rest of the text.".into()),
            Outcome::Incomplete(reason) => self.notify("The text is there", reason.into()),
            Outcome::OnlyPictures => self.notify("Nothing was said", "The picture is in the dictations.".into()),
            Outcome::NoSpeech if macos::is_lid_closed() => {
                self.notify("No voice found", "The Mac is closed, and its own microphone is off then.".into())
            }
            Outcome::NoSpeech => self.notify("No voice found", "Nothing was said, or the microphone is too quiet.".into()),
            Outcome::FileWritten(name) => self.notify("The file is written down", format!("{name} is in the dictations.")),
            Outcome::Failed(reason) => self.notify("Dictation failed", reason),
        }
    }

    fn notify(&mut self, title: &str, message: String) {
        self.notice = Some(Notice { title: title.to_string(), message, is_text: false, lasts: NOTICE_SHOWN, until: None });
    }

    /// `phase` is what happens while the controller itself waits
    fn show(&mut self, phase: Option<Phase>) {
        let is_free = phase.is_none() && self.dictation.is_none() && PROCESSING.load(Ordering::Relaxed) == 0;
        if let Some(notice) = self.notice.as_mut().filter(|notice| is_free && notice.until.is_none()) {
            notice.until = Some(Instant::now() + notice.lasts);
        }
        let running = self.dictation.as_ref();
        let phase = match (phase, running, PROCESSING.load(Ordering::Relaxed), &self.notice) {
            (Some(phase), ..) => phase,
            // The list needs a window
            (None, None, 0, None) if self.choosing.is_some() => Phase::Failed,
            (None, Some(_), ..) => Phase::Recording,
            (None, None, 1.., _) => Phase::Processing,
            (None, None, 0, Some(_)) => Phase::Failed,
            (None, None, 0, None) => return show_dictation(None),
        };
        let notice = self.notice.as_ref().filter(|_| phase == Phase::Failed);
        show_dictation(Some(DictationView {
            phase,
            title: notice.map(|notice| notice.title.clone()),
            message: match phase {
                Phase::Processing => super::SLOW.lock().unwrap_or_else(|e| e.into_inner()).map(|company| format!("Slow connection to {company}")),
                _ => notice.map(|notice| notice.message.clone()),
            },
            is_text: notice.is_some_and(|notice| notice.is_text),
            started: running.map_or_else(Instant::now, |running| running.started),
            shortcut: self.settings.shortcut.clone(),
            cancel: self.settings.cancel.clone(),
            modes: self.modes.modes.iter().map(|mode| Template { id: mode.id.clone(), name: mode.name.clone() }).collect(),
            choosing: self.choosing.clone(),
            mode: running.map_or(&self.modes.active().id, |running| &running.mode.id).clone(),
        }));
    }
}
