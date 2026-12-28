//! Tells the window what happens to the recording, and does what the user asks for in the window.

use super::levels::{self, Silence, Wave, TAP};
use super::macos;
use super::phrases::Phrases;
use super::protocol::{Request, Template, View};
use super::settings::{self, Position, Settings, Style};
use super::state::{Action, Event, Phase, WindowState};
use super::{send, Message, CONTROLLER};
use crate::audio::recording_commands::{self, StopOutcome, TranscriptUpdate};
use std::time::Instant;
use tauri::{AppHandle, Emitter, Listener};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::time::MissedTickBehavior;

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
    app.listen("transcript-update", |event| {
        // Whisper calls every phrase under 15 seconds partial, but no phrase is ever sent again.
        if let Ok(TranscriptUpdate { sequence_id, text, .. }) = serde_json::from_str(event.payload()) {
            send(Message::Transcript { sequence_id, text });
        }
    });
}

/// The same as in the interface
fn templates() -> Vec<Template> {
    crate::summary::templates::list_templates().into_iter().map(|(id, name, _)| Template { id, name }).collect()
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

    fn needs_levels(&self) -> bool {
        self.state.phase() == Phase::Recording && self.settings.choices.style != Style::None
    }

    async fn show_levels(&mut self) {
        let (peaks, microphone_peak) = TAP.read();
        macos::show_levels(&self.wave.heights(&peaks));
        if self.has_microphone && self.silence.update(Instant::now(), microphone_peak) {
            self.show().await;
        }
    }

    /// Send the whole state to the window.
    async fn show(&mut self) {
        TAP.want(self.needs_levels());
        if !self.needs_levels() {
            self.silence = Silence::default();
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
            style: choices.style,
            keep_on_screen: choices.keep_on_screen,
            live_text: choices.live_text,
            phase,
            message: self.state.message(),
            saving_failed: self.state.saving_failed(),
            elapsed,
            mic_silent: self.silence.is_silent(),
            shortcut: choices.shortcut.as_deref().filter(|_| !self.shortcut_paused),
            templates: &self.templates,
            template: &choices.template,
            classic_position: self.settings.classic_position,
            mini_position: self.settings.mini_position,
        });
    }

    async fn receive(&mut self, message: Message) {
        match message {
            Message::Recording(event) => self.handle(event).await,
            Message::AudioError(reason) => {
                let recording = recording_commands::get_recording_state().await;
                if recording["is_active"] == false && recording["is_paused"] == false {
                    self.handle(Event::CaptureEnded(reason)).await;
                }
            }
            Message::Transcript { sequence_id, text } => macos::show_text(&self.phrases.add(sequence_id, &text)),
            Message::Settings(settings) => {
                // The window knows where it was moved
                let changed = settings.choices != self.settings.choices;
                self.settings = settings;
                if changed {
                    self.show().await;
                }
            }
            Message::PauseShortcut(paused) => {
                self.shortcut_paused = paused;
                self.show().await;
            }
            Message::Request(request) => self.answer(request).await,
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
        let action = self.state.handle(Instant::now(), event);
        self.show().await;
        match action {
            Some(Action::Start) => self.emit("start-recording-requested", ()),
            Some(Action::Cancel) => self.cancel(),
            None => {}
        }
    }

    async fn answer(&mut self, request: Request) {
        match request {
            Request::Start => self.handle(Event::StartRequested).await,
            Request::Stop => {
                if matches!(self.state.phase(), Phase::Recording | Phase::Paused) {
                    crate::tray::stop_recording(&self.app);
                }
            }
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
                self.emit("open-settings", "recording");
            }
            Request::OpenMeetings => {
                crate::tray::focus_main_window(&self.app);
                self.emit("open-meetings", ());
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
