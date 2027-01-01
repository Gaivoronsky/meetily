//! Tells the window what happens to the recording, and does what the user asks for in the window.

use super::levels::{self, Silence, Wave, TAP};
use super::macos;
use super::phrases::{last_words, last_words_steadily, Phrases};
use super::protocol::{Asked, Kind, Request, Template, View};
use super::settings::{self, Choices, Position, Settings, Style};
use super::state::{Action, Event, Phase, WindowState};
use super::{send, DictationOffer, DictationView, Message, CONTROLLER, HIDDEN, LIVE_TEXT, MICROPHONE_SILENT};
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
        offer: DictationOffer::default(),
        size: Size::default(),
        status: None,
        meetings: 0,
        is_in_front: false,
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
    offer: DictationOffer,
    size: Size,
    /// In the menu bar
    status: Option<Status>,
    meetings: u32,
    /// The main window, see `set_in_front`
    is_in_front: bool,
}

/// Another style than that of the settings, until nothing is recorded any more
#[derive(Debug, Default)]
struct Size {
    wanted: Option<Style>,
    was_active: bool,
}

impl Size {
    fn want(&mut self, style: Style) {
        self.wanted = Some(style);
    }

    /// Another recording begins. If it follows the last one at once, nothing else has ended the style of that one.
    fn begin_next(&mut self) {
        if self.was_active {
            self.wanted = None;
        }
    }

    fn follow(&mut self, is_active: bool) {
        if std::mem::replace(&mut self.was_active, is_active) && !is_active {
            self.wanted = None;
        }
    }

    fn style(&self, saved: Style) -> Style {
        // Who wants no window gets none
        self.wanted.filter(|_| saved != Style::None).unwrap_or(saved)
    }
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

    fn style(&self) -> Style {
        self.size.style(self.settings.choices.style)
    }

    fn needs_levels(&self) -> bool {
        needs_levels(self.dictation.as_ref(), self.state.phase(), self.style())
    }

    fn makes_room(&self) -> bool {
        makes_room(self.is_in_front, self.dictation.as_ref(), &self.state)
    }

    async fn show_levels(&mut self) {
        let (peaks, microphone_peak) = TAP.read();
        let heights = self.wave.heights(&peaks);
        if self.style() != Style::None && !self.makes_room() {
            macos::show_levels(&heights);
        }
        if (self.dictation.is_some() || self.has_microphone) && self.silence.update(Instant::now(), microphone_peak) {
            self.show().await;
        }
    }

    /// Send the whole state to the window.
    async fn show(&mut self) {
        self.show_status();
        self.size.follow(self.dictation.is_some() || self.state.phase() != Phase::Idle);
        let is_wanted = has_live_text(self.dictation.as_ref(), &self.settings.choices);
        LIVE_TEXT.store(is_wanted && self.style() == Style::Classic, Ordering::Relaxed);
        HIDDEN.store(self.style() == Style::None, Ordering::Relaxed);
        TAP.want(self.needs_levels());
        if !self.needs_levels() {
            self.silence = Silence::default();
        }
        self.tell_silence();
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
            style: self.style(),
            keep_on_screen: choices.keep_on_screen,
            makes_room: self.makes_room(),
            live_text: choices.live_text,
            phase,
            message: self.state.message(),
            is_text: false,
            offers_models: false,
            download_mb: None,
            saving_failed: self.state.saving_failed(),
            elapsed,
            time_stands: phase == Phase::Recording && recording_commands::waits_for_sound(),
            mic_silent: self.silence.is_silent(),
            shortcut: self.shortcut(),
            cancel_shortcut: None,
            meeting_shortcut: self.shortcut(),
            meeting: self.meetings,
            templates: &self.templates,
            template: &choices.template,
            modes: &self.offer.modes,
            mode: &self.offer.mode,
            dictation_shortcut: self.offer.shortcut.as_deref(),
            choosing: None,
            is_list_open: false,
            place: None,
            captured: &[],
            progress: None,
            classic_position: self.settings.classic_position,
            mini_position: self.settings.mini_position,
        });
    }

    /// The page of the main window says so too, whether this window is there or not.
    fn tell_silence(&self) {
        let is_silent = is_meeting_silent(self.dictation.as_ref(), &self.silence);
        if MICROPHONE_SILENT.swap(is_silent, Ordering::Relaxed) != is_silent {
            self.emit("recording-microphone-silent", is_silent);
        }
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
        macos::update(&dictation_view(dictation, &self.settings, self.style(), self.shortcut(), self.silence.is_silent(), self.meetings));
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
                    // In a meeting the window keeps the size of the meeting
                    if begins(&self.dictation, &dictation) && self.state.phase() == Phase::Idle {
                        self.size.begin_next();
                    }
                    // Not at every look: the dot goes, but a text can stay in the window
                    if is_done(&dictation) && !is_done(&self.dictation) {
                        self.set_status(Some(Status::Done));
                    }
                    self.dictation = dictation;
                    self.show().await;
                }
            }
            Message::Offer(offer) => {
                if offer != self.offer {
                    self.offer = offer;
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
            Message::InFront(is_in_front) => {
                let made_room = self.makes_room();
                self.is_in_front = is_in_front;
                if self.makes_room() != made_room {
                    self.show().await;
                }
            }
            Message::Recording(event) => {
                // The text of the last dictation has been shown long enough, and a list for the next one can wait
                if self.dictation.as_ref().is_some_and(|dictation| dictation.is_text || dictation.is_list_open) {
                    crate::dictation::send(crate::dictation::Message::Dismiss);
                }
                self.handle(event).await;
            }
            Message::TimeGoesOn => self.show().await,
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
                if settings.choices.style != self.settings.choices.style {
                    self.size.wanted = None;
                }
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
                        | Request::Size { .. }
                        | Request::Minimized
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
            self.size.begin_next();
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
                Request::DownloadModel => return send(Message::Download),
                Request::Start | Request::Dictate | Request::ShowModes | Request::Pause | Request::Resume => return,
                _ => {}
            }
        }
        match request {
            Request::Start => self.handle(Event::StartRequested).await,
            Request::Dictate => crate::dictation::send(crate::dictation::Message::Start),
            Request::ShowModes => crate::dictation::send(crate::dictation::Message::ShowModes),
            Request::Mode { value } => crate::dictation::send(crate::dictation::Message::ChooseMode(value)),
            // Only a dictation has these
            Request::Copy | Request::StopChoosing | Request::DownloadModel => {}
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
                self.emit("open-settings", if kind == Kind::Dictation { "shortcuts" } else { "appearance" });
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
            Request::Style { value } => {
                let was_other = self.size.wanted.take().is_some();
                self.choose(|settings| settings.choices.style = value);
                // A new style is shown when its settings come back
                if was_other && value == self.settings.choices.style {
                    self.show().await;
                }
            }
            Request::Size { value } => self.size.want(value),
            Request::Minimized => {
                // Of a meeting only: a dictation is over before the window is in the Dock
                if matches!(self.state.phase(), Phase::Starting | Phase::Recording | Phase::Paused) {
                    self.size.want(Style::Mini);
                    self.show().await;
                }
            }
            // The settings would not change what a mode has chosen itself
            Request::LiveText { value } if self.dictation.as_ref().is_some_and(|dictation| dictation.live_text.is_some()) => {
                crate::dictation::send(crate::dictation::Message::LiveText(value));
            }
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

/// Also while the window still shows the text or a notice of the last one
fn begins(last: &Option<DictationView>, next: &Option<DictationView>) -> bool {
    let is_starting = |dictation: &Option<DictationView>| dictation.as_ref().is_some_and(|dictation| dictation.phase == Phase::Starting);
    is_starting(next) && !is_starting(last)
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

/// The main window shows the meeting, so this window would only cover it. A dictation is shown nowhere else.
fn makes_room(is_in_front: bool, dictation: Option<&DictationView>, meeting: &WindowState) -> bool {
    is_in_front && dictation.is_none() && meeting.can_make_room()
}

/// For the wave, and to notice a silent microphone. The main window tells that of a meeting, also if there is no other.
fn needs_levels(dictation: Option<&DictationView>, meeting: Phase, style: Style) -> bool {
    match dictation {
        Some(dictation) => dictation.phase == Phase::Recording && style != Style::None,
        None => meeting == Phase::Recording,
    }
}

/// During a dictation `silence` is about its microphone, and that of the meeting is silent on purpose.
fn is_meeting_silent(dictation: Option<&DictationView>, silence: &Silence) -> bool {
    dictation.is_none() && silence.is_silent()
}

/// Whether words stand there instead of the wave
fn has_live_text(dictation: Option<&DictationView>, choices: &Choices) -> bool {
    dictation.and_then(|dictation| dictation.live_text).unwrap_or(choices.live_text)
}

fn dictation_view<'a>(dictation: &'a DictationView, settings: &'a Settings, style: Style, meeting_shortcut: Option<&'a str>, mic_silent: bool, meeting: u32) -> View<'a> {
    let choices = &settings.choices;
    View {
        kind: Kind::Dictation,
        title: dictation.title.as_deref(),
        style,
        keep_on_screen: choices.keep_on_screen,
        makes_room: false,
        live_text: has_live_text(Some(dictation), choices),
        phase: dictation.phase,
        message: dictation.message.as_deref(),
        is_text: dictation.is_text,
        offers_models: dictation.offers_models,
        download_mb: dictation.download_mb,
        saving_failed: false,
        elapsed: if dictation.phase == Phase::Recording { dictation.started.elapsed().as_secs_f64() } else { 0.0 },
        time_stands: false,
        // The small window has no place for the message, which tells of a microphone that hears nothing
        mic_silent: mic_silent || dictation.phase == Phase::Recording && dictation.message.is_some(),
        shortcut: dictation.shortcut.as_deref(),
        cancel_shortcut: dictation.cancel.as_deref(),
        meeting_shortcut,
        meeting,
        templates: &dictation.modes,
        template: &dictation.mode,
        modes: &[],
        mode: "",
        dictation_shortcut: None,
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
            download_mb: None,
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
            live_text: None,
        }
    }

    #[test]
    fn a_mode_can_have_its_own_choice_of_live_text() {
        let of_mode = |live_text| DictationView { live_text, ..dictation(Phase::Recording) };
        for is_on in [true, false] {
            let settings = Settings { choices: Choices { live_text: is_on, ..Default::default() }, ..Default::default() };
            let shown = |live_text| dictation_view(&of_mode(live_text), &settings, settings.choices.style, None, false, 0).live_text;
            assert_eq!([shown(None), shown(Some(true)), shown(Some(false))], [is_on, true, false]);
            assert_eq!(has_live_text(None, &settings.choices), is_on);
        }
    }

    #[test]
    fn the_window_gets_the_keys_of_a_dictation() {
        let (settings, dictation) = (Settings::default(), dictation(Phase::Recording));
        let view = serde_json::to_value(dictation_view(&dictation, &settings, Style::Mini, Some("alt+shift+KeyR"), false, 0)).unwrap();
        let shown = ["kind", "style", "shortcut", "cancelShortcut", "meetingShortcut", "place", "progress"].map(|name| view[name].to_string());
        assert_eq!(shown, [r#""dictation""#, r#""mini""#, r#""alt+Space""#, r#""Escape""#, r#""alt+shift+KeyR""#, r#""Mail""#, "30"]);
        assert_eq!(view["captured"], serde_json::json!(["selected"]));
    }

    #[test]
    fn the_small_window_warns_of_a_closed_mac_at_once() {
        let settings = Settings::default();
        let is_silent = |phase, message: Option<&str>| {
            dictation_view(&DictationView { message: message.map(str::to_string), ..dictation(phase) }, &settings, Style::Mini, None, false, 0).mic_silent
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
    fn another_size_ends_with_the_recording_and_shows_nobody_a_hidden_window() {
        let mut size = Size::default();
        // The large window was opened from the pill, and starts a dictation there
        size.want(Style::Classic);
        size.follow(false);
        for is_active in [true, true] {
            size.follow(is_active);
            assert_eq!((size.style(Style::Mini), size.style(Style::None)), (Style::Classic, Style::None));
        }
        size.follow(false);
        assert_eq!(size.style(Style::Mini), Style::Mini);
        // Nothing to forget between two dictations
        size.want(Style::Mini);
        size.follow(false);
        assert_eq!(size.style(Style::Classic), Style::Mini);
    }

    #[test]
    fn another_size_is_not_for_the_recording_that_follows_at_once() {
        let mut size = Size::default();
        size.follow(false);
        size.want(Style::Classic);
        // This is the one that was started in the large window
        size.begin_next();
        size.follow(true);
        assert_eq!(size.style(Style::Mini), Style::Classic);
        // Its text or its notice is still there, or the meeting is still being saved
        size.begin_next();
        size.follow(true);
        assert_eq!(size.style(Style::Mini), Style::Mini);
        let at = |phase| Some(dictation(phase));
        assert!(begins(&None, &at(Phase::Starting)) && begins(&at(Phase::Failed), &at(Phase::Starting)));
        assert!(!begins(&at(Phase::Starting), &at(Phase::Starting)) && !begins(&at(Phase::Starting), &at(Phase::Recording)));
    }

    #[test]
    fn the_window_makes_room_only_while_tandem_shows_the_same() {
        let mut meeting = WindowState::default();
        meeting.handle(Instant::now(), Event::Starting);
        assert!(makes_room(true, None, &meeting));
        assert!(!makes_room(false, None, &meeting));
        // A dictation covers the meeting, and is shown nowhere else
        assert!(!makes_room(true, Some(&dictation(Phase::Recording)), &meeting));
        // The pill that stays without a recording
        assert!(!makes_room(true, None, &WindowState::default()));
    }

    #[test]
    fn a_silent_microphone_is_noticed_without_a_window() {
        for style in [Style::Classic, Style::Mini, Style::None] {
            assert!(needs_levels(None, Phase::Recording, style));
            assert!(![Phase::Idle, Phase::Starting, Phase::Paused, Phase::Processing, Phase::Failed].into_iter().any(|phase| needs_levels(None, phase, style)));
        }
        // That of a dictation is told only by the window
        let dictates = |phase, style| needs_levels(Some(&dictation(phase)), Phase::Recording, style);
        assert!(dictates(Phase::Recording, Style::Mini));
        assert!(!dictates(Phase::Recording, Style::None) && !dictates(Phase::Processing, Style::Classic));
    }

    #[test]
    fn the_page_hears_only_of_the_microphone_of_the_meeting() {
        let (mut silence, start) = (Silence::default(), Instant::now());
        silence.update(start, 0.0);
        assert!(!is_meeting_silent(None, &silence));
        silence.update(start + Duration::from_secs(10), 0.0);
        assert!(is_meeting_silent(None, &silence));
        assert!(!is_meeting_silent(Some(&dictation(Phase::Recording)), &silence));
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
