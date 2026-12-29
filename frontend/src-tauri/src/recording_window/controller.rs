//! Tells the window what happens to the recording, and does what the user asks for in the window.

use super::levels::{self, Silence, Wave, TAP};
use super::macos;
use super::phrases::{last_words, last_words_steadily, Phrases};
use super::protocol::{Asked, Kind, Request, Template, View};
use super::settings::{self, Position, Settings, Style};
use super::state::{Action, Event, Phase, WindowState};
use super::{send, DictationView, Message, CONTROLLER, LIVE_TEXT};
use crate::tray::Status;
use crate::audio::recording_commands::{self, StopOutcome, TranscriptUpdate};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Listener};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::time::MissedTickBehavior;

const DONE_SHOWN: Duration = Duration::from_millis(2500);

/// Call it on the main thread.
pub fn start(app: &AppHandle) {
    let (sender, receiver) = unbounded_channel();
    if CONTROLLER.set(sender).is_err() {
        return;
    }
    listen(app);
    macos::start();
    let controller = Controller {
        app: app.clone(),
        settings: settings::load(app).unwrap_or_default(),
        state: WindowState::default(),
        wave: Wave::default(),
        silence: Silence::default(),
        shortcut_paused: false,
        has_microphone: false,
        phrases: Phrases::default(),
        templates: templates(),
        dictation: None,
        status: None,
        meetings: 0,
    };
    tauri::async_runtime::spawn(controller.run(receiver));
}

/// Some of these events are sent under the lock of the recording, so the listeners only pass them on.
fn listen(app: &AppHandle) {
    for (name, event) in [
        ("recording-starting", Event::Starting),
        ("recording-started", Event::Started),
        ("recording-paused", Event::Paused),
        ("recording-resumed", Event::Resumed),
        ("recording-stopped", Event::Stopped),
        ("recording-cancelled", Event::Cancelled),
    ] {
        app.listen(name, move |_| send(Message::Recording(event.clone())));
    }
    app.listen("recording-shutdown-progress", |event| {
        let progress: serde_json::Value = serde_json::from_str(event.payload()).unwrap_or_default();
        if progress["stage"] == "stopping_audio" {
            send(Message::Recording(Event::Stopping));
        }
    });
    app.listen("recording-error", |event| {
        if let Ok(reason) = serde_json::from_str(event.payload()) {
            send(Message::AudioError(reason));
        }
    });
    app.listen("recording-storage-problem", |event| {
        if let Ok(problem) = serde_json::from_str(event.payload()) {
            send(Message::Recording(Event::StorageProblem(problem)));
        }
    });
    app.listen("transcript-update", |event| {
        // Whisper calls every phrase under 15 seconds partial, but no phrase is ever sent again.
        if let Ok(TranscriptUpdate { sequence_id, text, .. }) = serde_json::from_str(event.payload()) {
            send(Message::Transcript { sequence_id, text });
        }
    });
}

/// The same as in the interface
fn templates() -> Vec<Template> {
    crate::summary::templates::list_templates().into_iter().map(|template| Template { id: template.id, name: template.name }).collect()
}

struct Controller {
    app: AppHandle,
    settings: Settings,
    state: WindowState,
    wave: Wave,
    silence: Silence,
    /// The settings wait for new keys, and the old ones must reach them
    shortcut_paused: bool,
    has_microphone: bool,
    phrases: Phrases,
    templates: Vec<Template>,
    dictation: Option<DictationView>,
    /// In the menu bar
    status: Option<Status>,
    meetings: u32,
}

impl Controller {
    async fn run(mut self, mut messages: UnboundedReceiver<Message>) {
        self.show().await;
        let mut moments = tokio::time::interval(levels::INTERVAL);
        moments.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let deadline = self.state.deadline();
            let end_of_phase = tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now).into());
            tokio::select! {
                message = messages.recv() => match message {
                    Some(message) => self.receive(message).await,
                    None => return,
                },
                _ = moments.tick(), if self.needs_levels() => self.show_levels().await,
                _ = end_of_phase, if deadline.is_some() => {
                    self.state.expire(Instant::now());
                    self.show().await;
                }
            }
        }
    }

    fn shortcut(&self) -> Option<&str> {
        self.settings.choices.shortcut.as_deref().filter(|_| !self.shortcut_paused)
    }

    fn needs_levels(&self) -> bool {
        let phase = self.dictation.as_ref().map_or(self.state.phase(), |dictation| dictation.phase);
        phase == Phase::Recording && self.settings.choices.style != Style::None
    }

    async fn show_levels(&mut self) {
        let (peaks, microphone_peak) = TAP.read();
        macos::show_levels(&self.wave.heights(&peaks));
        if (self.dictation.is_some() || self.has_microphone) && self.silence.update(Instant::now(), microphone_peak) {
            self.show().await;
        }
    }

    /// Send the whole state to the window.
    async fn show(&mut self) {
        self.show_status();
        let choices = &self.settings.choices;
        LIVE_TEXT.store(choices.live_text && choices.style == Style::Classic, Ordering::Relaxed);
        TAP.want(self.needs_levels());
        if !self.needs_levels() {
            self.silence = Silence::default();
        }
        if let Some(dictation) = &self.dictation {
            return self.show_dictation(dictation);
        }
        let phase = self.state.phase();
        let elapsed = match phase {
            Phase::Recording | Phase::Paused => {
                recording_commands::get_recording_state().await["active_duration"].as_f64().unwrap_or(0.0)
            }
            _ => 0.0,
        };
        let choices = &self.settings.choices;
        macos::update(&View {
            kind: Kind::Meeting,
            title: None,
            style: choices.style,
            keep_on_screen: choices.keep_on_screen,
            live_text: choices.live_text,
            phase,
            message: self.state.message(),
            is_text: false,
            offers_models: false,
            saving_failed: self.state.saving_failed(),
            elapsed,
            mic_silent: self.silence.is_silent(),
            shortcut: self.shortcut(),
            cancel_shortcut: None,
            meeting_shortcut: self.shortcut(),
            meeting: self.meetings,
            templates: &self.templates,
            template: &choices.template,
            choosing: None,
            is_list_open: false,
            place: None,
            captured: &[],
            progress: None,
            classic_position: self.settings.classic_position,
            mini_position: self.settings.mini_position,
        });
    }

    /// A dot at the icon in the menu bar
    fn show_status(&mut self) {
        let phase = self.dictation.as_ref().map_or(self.state.phase(), |dictation| dictation.phase);
        self.set_status(next_status(self.status, phase, is_done(&self.dictation)));
    }

    fn set_status(&mut self, status: Option<Status>) {
        if status == self.status {
            return;
        }
        self.status = status;
        crate::tray::show_status(&self.app, status, macos::is_motion_reduced());
        if status == Some(Status::Done) {
            tauri::async_runtime::spawn(async {
                tokio::time::sleep(DONE_SHOWN).await;
                send(Message::DoneShown);
            });
        }
    }

    fn show_dictation(&self, dictation: &DictationView) {
        macos::update(&dictation_view(dictation, &self.settings, self.shortcut(), self.silence.is_silent(), self.meetings));
    }

    async fn receive(&mut self, message: Message) {
        match message {
            Message::Dictation(dictation) => {
                if dictation != self.dictation {
                    // The microphone of the meeting is silent on purpose during a dictation
                    if dictation.is_some() != self.dictation.is_some() {
                        self.silence = Silence::default();
                    }
                    match (&self.dictation, &dictation) {
                        (None, Some(_)) => macos::show_text(""),
                        (Some(_), None) if has_words(self.state.phase()) => macos::show_text(&self.phrases.text()),
                        _ => {}
                    }
                    if needs_new_text(&self.dictation, &dictation) {
                        macos::show_text("");
                    }
                    // Not at every look: the dot goes, but a text can stay in the window
                    if is_done(&dictation) && !is_done(&self.dictation) {
                        self.set_status(Some(Status::Done));
                    }
                    self.dictation = dictation;
                    self.show().await;
                }
            }
            Message::DictationText(text) => {
                // It may come after the end
                if self.dictation.as_ref().is_some_and(|dictation| dictation.phase == Phase::Recording) {
                    macos::show_text(last_words(&text));
                }
            }
            Message::DictationAnswer(text) => {
                // The next dictation may run already
                if self.dictation.as_ref().is_some_and(|dictation| dictation.phase == Phase::Processing) {
                    macos::show_text(last_words_steadily(&text));
                }
            }
            Message::DoneShown => {
                if self.status == Some(Status::Done) {
                    self.status = None;
                    crate::tray::show_status(&self.app, None, macos::is_motion_reduced());
                }
            }
            Message::Recording(event) => {
                // The text of the last dictation has been shown long enough, and a list for the next one can wait
                if self.dictation.as_ref().is_some_and(|dictation| dictation.is_text || dictation.is_list_open) {
                    crate::dictation::send(crate::dictation::Message::Dismiss);
                }
                self.handle(event).await;
            }
            Message::AudioError(reason) => {
                let recording = recording_commands::get_recording_state().await;
                if recording["is_active"] == false && recording["is_paused"] == false {
                    self.handle(Event::CaptureEnded(reason)).await;
                }
            }
            Message::Transcript { sequence_id, text } => {
                let text = self.phrases.add(sequence_id, &text);
                if self.dictation.is_none() {
                    macos::show_text(&text);
                }
            }
            Message::Settings(settings) => {
                // The window knows where it was moved
                let changed = settings.choices != self.settings.choices;
                self.settings = settings;
                if changed {
                    self.show().await;
                }
            }
            Message::TemplatesChanged => {
                self.templates = templates();
                self.show().await;
            }
            Message::PauseShortcut(paused) => {
                self.shortcut_paused = paused;
                self.show().await;
            }
            Message::Request(asked) => {
                // A click on a dictation that has just ended must not stop the meeting behind it
                let shown = if self.dictation.is_some() { Kind::Dictation } else { Kind::Meeting };
                let is_about_place = matches!(
                    asked.request,
                    Request::Position { .. }
                        | Request::Style { .. }
                        | Request::OpenSettings
                        | Request::OpenMeetings
                        | Request::OpenDictations
                        | Request::ToggleMeeting
                );
                if asked.kind == shown || is_about_place {
                    self.answer(asked).await;
                }
            }
        }
    }

    async fn handle(&mut self, event: Event) {
        match event {
            Event::Begun | Event::Starting => {
                self.phrases = Phrases::default();
                macos::show_text("");
                // The user may have added one
                self.templates = templates();
            }
            Event::Started => self.has_microphone = recording_commands::has_microphone(),
            _ => {}
        }
        let was_starting = self.state.phase() == Phase::Starting;
        let action = self.state.handle(Instant::now(), event);
        if self.state.phase() == Phase::Starting && !was_starting {
            self.meetings += 1;
            // The interface may take a moment, and until then the last dictation or meeting would stand there
            self.phrases = Phrases::default();
            macos::show_text("");
        }
        self.show().await;
        match action {
            Some(Action::Start) => self.emit("start-recording-requested", ()),
            Some(Action::Cancel) => self.cancel(),
            None => {}
        }
    }

    async fn answer(&mut self, Asked { kind, request }: Asked) {
        if self.dictation.is_some() {
            use crate::dictation::{send, Message};
            match request {
                Request::Stop => return send(Message::Stop),
                Request::Cancel => return send(Message::Cancel),
                Request::Dismiss => return send(Message::Dismiss),
                Request::Copy => return send(Message::CopyText),
                Request::StopChoosing => return send(Message::StopChoosing),
                Request::Template { value } => return send(Message::ChooseMode(value)),
                Request::Start | Request::Dictate | Request::ShowModes | Request::Pause | Request::Resume => return,
                _ => {}
            }
        }
        match request {
            Request::Start => self.handle(Event::StartRequested).await,
            Request::Dictate => crate::dictation::send(crate::dictation::Message::Start),
            Request::ShowModes => crate::dictation::send(crate::dictation::Message::ShowModes),
            // Only a dictation has a text and modes
            Request::Copy | Request::StopChoosing => {}
            Request::Stop => {
                if matches!(self.state.phase(), Phase::Recording | Phase::Paused) {
                    crate::tray::stop_recording(&self.app);
                }
            }
            Request::ToggleMeeting => match self.state.phase() {
                Phase::Recording | Phase::Paused => crate::tray::stop_recording(&self.app),
                Phase::Idle | Phase::Failed | Phase::Processing => self.handle(Event::StartRequested).await,
                Phase::Starting => {}
            },
            Request::Pause => {
                let app = self.app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = recording_commands::pause_recording(app).await {
                        log::error!("Failed to pause the recording from its window: {}", e);
                    }
                });
            }
            Request::Resume => {
                let app = self.app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = recording_commands::resume_recording(app).await {
                        log::error!("Failed to resume the recording from its window: {}", e);
                    }
                });
            }
            Request::Cancel => {
                if self.state.phase() == Phase::Starting {
                    crate::call_detection::report_start_cancelled();
                }
                self.handle(Event::CancelRequested).await;
            }
            Request::Dismiss => self.handle(Event::Dismissed).await,
            Request::OpenSettings => {
                crate::tray::focus_main_window(&self.app);
                self.emit("open-settings", if kind == Kind::Dictation { "dictation" } else { "recording" });
            }
            Request::OpenModels => {
                crate::tray::focus_main_window(&self.app);
                self.emit("open-settings", "transcription");
                crate::dictation::send(crate::dictation::Message::Dismiss);
            }
            Request::OpenMeetings => {
                crate::tray::focus_main_window(&self.app);
                self.emit("open-meetings", ());
            }
            Request::OpenDictations => {
                crate::tray::focus_main_window(&self.app);
                self.emit("open-dictations", ());
            }
            Request::Style { value } => self.choose(|settings| settings.choices.style = value),
            Request::LiveText { value } => self.choose(|settings| settings.choices.live_text = value),
            Request::Template { value } => self.choose(|settings| settings.choices.template = value),
            Request::Position { style, x, y } => {
                if let Err(e) = settings::change(&self.app, |settings| settings.moved(style, Position { x, y })) {
                    log::error!("The place of the recording window is not remembered: {}", e);
                }
            }
        }
    }

    /// The new settings come back as a message.
    fn choose(&self, change: impl FnOnce(&mut Settings)) {
        match settings::change(&self.app, change) {
            Ok(settings) => self.emit("recording-window-settings-changed", settings.choices),
            Err(e) => log::error!("Failed to change the recording window: {}", e),
        }
    }

    fn cancel(&self) {
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            let event = match recording_commands::cancel_recording(app).await {
                // The event of the recording says the rest
                Ok(StopOutcome::Stopped) => return,
                Ok(StopOutcome::NotActive) => Event::Cancelled,
                Ok(StopOutcome::AlreadyStopping) => Event::CancelFailed,
                Err(e) => {
                    log::error!("Failed to discard the recording: {}", e);
                    Event::CancelFailed
                }
            };
            send(Message::Recording(event));
        });
    }

    fn emit(&self, event: &str, payload: impl serde::Serialize + Clone) {
        if let Err(e) = self.app.emit(event, payload) {
            log::error!("Failed to emit {}: {}", event, e);
        }
    }
}

fn is_done(dictation: &Option<DictationView>) -> bool {
    dictation.as_ref().is_some_and(|dictation| dictation.is_done)
}

/// After a dictation the words of the meeting come back, also of one that only starts: nobody else would take the text of
/// the dictation away. Without a meeting the window fades with the text that it has.
fn has_words(meeting: Phase) -> bool {
    meeting != Phase::Idle
}

/// The words of the last dictation go when the next one starts. After the stop the raw words go too: what stands there from
/// then on is the answer of the language model.
fn needs_new_text(last: &Option<DictationView>, next: &Option<DictationView>) -> bool {
    let phase = |dictation: &Option<DictationView>| dictation.as_ref().map(|dictation| dictation.phase);
    phase(next) == Some(Phase::Starting) || phase(next) == Some(Phase::Processing) && phase(last) != Some(Phase::Processing)
}

/// The dot for a phase. Green comes after the work, and goes when `DoneShown` has set it to `None`.
fn next_status(last: Option<Status>, phase: Phase, is_done: bool) -> Option<Status> {
    match phase {
        Phase::Starting | Phase::Paused => Some(Status::Waiting),
        Phase::Recording => Some(Status::Recording),
        Phase::Processing => Some(Status::Processing),
        Phase::Idle if matches!(last, Some(Status::Processing | Status::Done)) => Some(Status::Done),
        Phase::Failed if is_done && last == Some(Status::Done) => Some(Status::Done),
        Phase::Idle | Phase::Failed => None,
    }
}

fn dictation_view<'a>(dictation: &'a DictationView, settings: &'a Settings, meeting_shortcut: Option<&'a str>, mic_silent: bool, meeting: u32) -> View<'a> {
    let choices = &settings.choices;
    View {
        kind: Kind::Dictation,
        title: dictation.title.as_deref(),
        style: choices.style,
        keep_on_screen: choices.keep_on_screen,
        live_text: choices.live_text,
        phase: dictation.phase,
        message: dictation.message.as_deref(),
        is_text: dictation.is_text,
        offers_models: dictation.offers_models,
        saving_failed: false,
        elapsed: if dictation.phase == Phase::Recording { dictation.started.elapsed().as_secs_f64() } else { 0.0 },
        // The small window has no place for the message, which tells of a microphone that hears nothing
        mic_silent: mic_silent || dictation.phase == Phase::Recording && dictation.message.is_some(),
        shortcut: dictation.shortcut.as_deref(),
        cancel_shortcut: dictation.cancel.as_deref(),
        meeting_shortcut,
        meeting,
        templates: &dictation.modes,
        template: &dictation.mode,
        choosing: dictation.choosing.as_deref(),
        is_list_open: dictation.is_list_open,
        place: dictation.place.as_deref(),
        captured: &dictation.captured,
        progress: dictation.progress,
        classic_position: settings.classic_position,
        mini_position: settings.mini_position,
    }
}

#[cfg(test)]
mod tests {
    use super::super::protocol::Captured;
    use super::*;

    fn dictation(phase: Phase) -> DictationView {
        DictationView {
            phase,
            title: None,
            message: None,
            is_text: false,
            offers_models: false,
            is_done: false,
            started: Instant::now(),
            shortcut: Some("alt+Space".into()),
            cancel: Some("Escape".into()),
            modes: Vec::new(),
            mode: "default".into(),
            choosing: None,
            is_list_open: false,
            place: Some("Mail".into()),
            captured: vec![Captured::Selected],
            progress: Some(30),
        }
    }

    #[test]
    fn the_window_gets_the_keys_of_a_dictation() {
        let (settings, dictation) = (Settings::default(), dictation(Phase::Recording));
        let view = serde_json::to_value(dictation_view(&dictation, &settings, Some("alt+shift+KeyR"), false, 0)).unwrap();
        let shown = ["kind", "shortcut", "cancelShortcut", "meetingShortcut", "place", "progress"].map(|name| view[name].to_string());
        assert_eq!(shown, [r#""dictation""#, r#""alt+Space""#, r#""Escape""#, r#""alt+shift+KeyR""#, r#""Mail""#, "30"]);
        assert_eq!(view["captured"], serde_json::json!(["selected"]));
    }

    #[test]
    fn the_small_window_warns_of_a_closed_mac_at_once() {
        let settings = Settings::default();
        let is_silent = |phase, message: Option<&str>| {
            dictation_view(&DictationView { message: message.map(str::to_string), ..dictation(phase) }, &settings, None, false, 0).mic_silent
        };
        assert!(is_silent(Phase::Recording, Some("The Mac is closed: no microphone")));
        assert!(!is_silent(Phase::Recording, None) && !is_silent(Phase::Processing, Some("Slow connection")));
    }

    #[test]
    fn raw_words_are_never_shown_as_the_answer() {
        let at = |phase| Some(dictation(phase));
        assert!(needs_new_text(&at(Phase::Recording), &at(Phase::Processing)));
        assert!(needs_new_text(&None, &at(Phase::Starting)) && needs_new_text(&at(Phase::Processing), &at(Phase::Starting)));
        // The answer stays while it is written, and until the window is gone
        assert!(!needs_new_text(&at(Phase::Processing), &at(Phase::Processing)));
        assert!(!needs_new_text(&at(Phase::Processing), &None) && !needs_new_text(&at(Phase::Processing), &at(Phase::Failed)));
        assert!(!needs_new_text(&at(Phase::Starting), &at(Phase::Recording)));
    }

    #[test]
    fn a_dictation_leaves_no_text_in_a_meeting() {
        assert!([Phase::Starting, Phase::Recording, Phase::Paused].into_iter().all(has_words));
        // Not in the middle of the fading
        assert!(!has_words(Phase::Idle));
    }

    #[test]
    fn the_dot_is_green_after_the_work_and_only_once() {
        use Status::*;
        // The text was inserted, and the window goes
        assert_eq!(next_status(Some(Processing), Phase::Idle, false), Some(Done));
        // The window keeps the text, or says that it was copied
        assert_eq!(next_status(Some(Done), Phase::Failed, true), Some(Done));
        // `DoneShown` has taken it away, and the text is still there
        assert_eq!(next_status(None, Phase::Failed, true), None);
        assert_eq!(next_status(None, Phase::Idle, false), None);
        // A failure right after a success, or after the work
        assert_eq!(next_status(Some(Done), Phase::Failed, false), None);
        assert_eq!(next_status(Some(Processing), Phase::Failed, false), None);
        assert_eq!(next_status(Some(Done), Phase::Recording, false), Some(Recording));
    }
}
