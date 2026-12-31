//! Turns what happens to a recording into what the window shows. Knows nothing about Tauri.

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Until the interface begins the start that it was asked for
const START_LIMIT: Duration = Duration::from_secs(20);
/// Models and Bluetooth take their time, and a failure is reported. The interface gives up after this too.
const BEGUN_LIMIT: Duration = Duration::from_secs(120);
const FAILURE_SHOWN: Duration = Duration::from_secs(8);
/// The interface saves the meeting after the recording has stopped.
const SAVING_LIMIT: Duration = Duration::from_secs(90);
const NO_REASON: &str = "Open Tandem to see why.";
const NEXT_WAITS: &str = "The next one starts when this is saved";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Idle,
    Starting,
    Recording,
    Paused,
    Processing,
    Failed,
}

/// What the interface tells: how the saving goes, or that it does not start a recording
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Saving {
    Processing,
    Idle,
    Failed,
    /// There is no model for the transcription
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The user wants a recording, in the window or with the shortcut
    StartRequested,
    /// The same from the menu bar or an offer, which ask the interface themselves
    RequestedElsewhere,
    /// The start has begun: it ends with a recording or with a reason
    Begun,
    Starting,
    Started,
    StartFailed(String),
    Paused,
    Resumed,
    /// The sound has ended, but the recording waits for a stop
    CaptureEnded(String),
    /// The sound cannot be saved as it should be, or that is over
    StorageProblem(Option<String>),
    CancelRequested,
    Cancelled,
    CancelFailed,
    Stopping,
    Stopped,
    Saving(Saving, Option<String>),
    Dismissed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Cancel,
}

#[derive(Debug, Default)]
pub struct WindowState {
    phase: Phase,
    message: Option<String>,
    /// The user does not want the recording that starts or runs. The window is gone at once.
    cancelled: bool,
    /// See Event::Begun
    underway: bool,
    /// The user wants the next recording, which has to wait for the end of this one
    next_wanted: bool,
    /// The recording was made, but its meeting could not be saved
    saving_failed: bool,
    /// See Event::CaptureEnded
    sound_ended: bool,
    /// When the phase ends by itself
    deadline: Option<Instant>,
}

impl WindowState {
    /// What the window shows.
    pub fn phase(&self) -> Phase {
        match (self.cancelled, self.next_wanted) {
            (true, true) => Phase::Starting,
            (true, false) => Phase::Idle,
            (false, _) => self.phase,
        }
    }

    pub fn message(&self) -> Option<&str> {
        if self.next_wanted && self.phase() == Phase::Processing { Some(NEXT_WAITS) } else { self.message.as_deref() }
    }

    pub fn saving_failed(&self) -> bool {
        self.saving_failed
    }

    /// The main window can show the same: a meeting from its start until it is saved. But only this window tells why a
    /// recording did not start, or that its sound has ended.
    pub fn can_make_room(&self) -> bool {
        matches!(self.phase(), Phase::Starting | Phase::Recording | Phase::Paused | Phase::Processing) && !self.sound_ended
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    fn enter(&mut self, phase: Phase, deadline: Option<Instant>) {
        *self = Self { phase, deadline, ..Default::default() };
    }

    fn fail(&mut self, now: Instant, reason: String) {
        if self.cancelled {
            // Nobody waits for this recording
            self.enter(Phase::Idle, None);
        } else {
            self.enter(Phase::Failed, Some(now + FAILURE_SHOWN));
            self.message = Some(reason);
        }
    }

    /// A recording is wanted, so a cancel before that no longer counts for the start, and the next one
    /// follows a recording that ends.
    fn want_again(&mut self, now: Instant) {
        match self.phase {
            Phase::Processing => self.next_wanted = true,
            Phase::Recording | Phase::Paused if self.cancelled => self.next_wanted = true,
            Phase::Starting if self.cancelled => {
                self.cancelled = false;
                self.deadline = Some(now + if self.underway { BEGUN_LIMIT } else { START_LIMIT });
            }
            _ => {}
        }
    }

    pub fn handle(&mut self, now: Instant, event: Event) -> Option<Action> {
        let has_recording = matches!(self.phase, Phase::Recording | Phase::Paused);
        match event {
            Event::StartRequested => {
                let is_accepted = match self.phase {
                    Phase::Idle | Phase::Failed => {
                        self.enter(Phase::Starting, Some(now + START_LIMIT));
                        return Some(Action::Start);
                    }
                    // The interface starts it when the last recording is saved
                    Phase::Processing => true,
                    Phase::Starting => self.cancelled,
                    // The start would be refused until the discarded recording has ended
                    Phase::Recording | Phase::Paused => false,
                };
                self.want_again(now);
                return is_accepted.then_some(Action::Start);
            }
            Event::RequestedElsewhere => self.want_again(now),
            Event::Begun => {
                // Requested in the window: a cancel stays. Another start after that is another recording.
                if matches!(self.phase, Phase::Idle | Phase::Failed) || (self.phase == Phase::Starting && self.underway) {
                    self.enter(Phase::Starting, None);
                }
                if self.phase == Phase::Starting {
                    self.underway = true;
                    self.deadline = Some(now + BEGUN_LIMIT);
                }
            }
            Event::Starting => {
                if self.phase != Phase::Starting {
                    self.enter(Phase::Starting, Some(now + BEGUN_LIMIT));
                }
                self.underway = true;
            }
            Event::Started => {
                let cancelled = self.cancelled;
                self.enter(Phase::Recording, None);
                self.cancelled = cancelled;
                return cancelled.then_some(Action::Cancel);
            }
            Event::StartFailed(reason) => {
                if self.phase == Phase::Starting {
                    self.fail(now, reason);
                }
            }
            Event::Paused => self.phase = Phase::Paused,
            Event::Resumed => self.phase = Phase::Recording,
            Event::CaptureEnded(reason) => {
                if has_recording {
                    self.message = Some(reason);
                    self.sound_ended = true;
                }
            }
            Event::StorageProblem(problem) => {
                if has_recording {
                    self.message = problem;
                }
            }
            Event::CancelRequested => {
                self.next_wanted = false;
                if !self.cancelled && (has_recording || self.phase == Phase::Starting) {
                    self.cancelled = true;
                    return has_recording.then_some(Action::Cancel);
                }
            }
            Event::Cancelled if self.next_wanted => {
                self.enter(Phase::Starting, Some(now + START_LIMIT));
                return Some(Action::Start);
            }
            Event::Cancelled => self.enter(Phase::Idle, None),
            Event::CancelFailed => {
                self.cancelled = false;
                self.next_wanted = false;
            }
            Event::Stopping => self.enter(Phase::Processing, None),
            Event::Stopped => {
                if has_recording || self.phase == Phase::Processing {
                    let next_wanted = self.next_wanted && !self.cancelled;
                    self.enter(Phase::Processing, Some(now + SAVING_LIMIT));
                    self.next_wanted = next_wanted;
                }
            }
            // The next recording may run before the interface has finished with the last one
            Event::Saving(saving, message) => match (saving, self.phase) {
                (Saving::Processing, Phase::Processing) => self.message = message,
                // The interface starts the next one a moment later
                (Saving::Idle, Phase::Processing) if self.next_wanted => self.enter(Phase::Starting, Some(now + START_LIMIT)),
                (Saving::Idle, Phase::Processing) => self.enter(Phase::Idle, None),
                (Saving::Refused, Phase::Starting) => self.fail(now, message.unwrap_or_else(|| NO_REASON.to_string())),
                (Saving::Failed, _) if !has_recording => {
                    self.fail(now, message.unwrap_or_else(|| NO_REASON.to_string()));
                    self.saving_failed = self.phase == Phase::Failed;
                }
                _ => {}
            },
            Event::Dismissed => {
                if self.phase == Phase::Failed {
                    self.enter(Phase::Idle, None);
                }
            }
        }
        None
    }

    /// End the phase if its time is over.
    pub fn expire(&mut self, now: Instant) {
        if self.deadline.is_none_or(|deadline| now < deadline) {
            return;
        }
        match self.phase {
            Phase::Starting if self.cancelled && self.underway => self.deadline = None,
            // Also forgets a cancel of a start that never began: the next recording is wanted
            Phase::Starting => self.fail(now, NO_REASON.to_string()),
            _ => self.enter(Phase::Idle, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Clock {
        state: WindowState,
        now: Instant,
    }

    impl Clock {
        fn new() -> Self {
            Self { state: WindowState::default(), now: Instant::now() }
        }

        fn after(events: &[Event]) -> Self {
            let mut clock = Self::new();
            for event in events {
                clock.on(event.clone());
            }
            clock
        }

        fn on(&mut self, event: Event) -> (Phase, Option<Action>) {
            let action = self.state.handle(self.now, event);
            (self.state.phase(), action)
        }

        fn wait(&mut self, seconds: u64) -> Phase {
            for _ in 0..seconds {
                self.now += Duration::from_secs(1);
                self.state.expire(self.now);
            }
            self.state.phase()
        }
    }

    #[test]
    fn a_recording_from_start_to_the_saved_meeting() {
        let mut clock = Clock::new();
        assert_eq!(clock.on(Event::StartRequested), (Phase::Starting, Some(Action::Start)));
        assert_eq!(clock.on(Event::StartRequested), (Phase::Starting, None));
        assert_eq!(clock.on(Event::Begun), (Phase::Starting, None));
        assert_eq!(clock.on(Event::Starting), (Phase::Starting, None));
        assert_eq!(clock.on(Event::Started), (Phase::Recording, None));
        assert_eq!(clock.wait(3600), Phase::Recording);
        assert_eq!(clock.on(Event::Paused).0, Phase::Paused);
        assert_eq!(clock.on(Event::Resumed).0, Phase::Recording);
        assert_eq!(clock.on(Event::Stopping).0, Phase::Processing);
        // The transcription of a long recording takes its time
        assert_eq!(clock.wait(500), Phase::Processing);
        clock.on(Event::Stopped);
        clock.on(Event::Saving(Saving::Processing, Some("Saving".into())));
        assert_eq!((clock.wait(80), clock.state.message()), (Phase::Processing, Some("Saving")));
        assert_eq!(clock.on(Event::Saving(Saving::Idle, None)).0, Phase::Idle);
        assert_eq!(clock.state.deadline(), None);
    }

    #[test]
    fn a_recording_says_that_its_sound_is_not_saved() {
        let problem = |text: Option<&str>| Event::StorageProblem(text.map(String::from));
        let mut clock = Clock::after(&[Event::Starting, Event::Started, problem(Some("Disk full"))]);
        clock.on(Event::Paused);
        assert_eq!((clock.on(Event::Resumed).0, clock.state.message()), (Phase::Recording, Some("Disk full")));
        clock.on(problem(None));
        assert_eq!(clock.state.message(), None);
        // After the stop the interface tells it
        clock.on(Event::Stopping);
        clock.on(problem(Some("Not complete")));
        assert_eq!(clock.state.message(), None);
    }

    #[test]
    fn a_start_that_does_not_succeed_is_told_for_a_moment() {
        // Refused by the interface, for example without a model
        let mut clock = Clock::after(&[Event::StartRequested]);
        assert_eq!(clock.wait(19), Phase::Starting);
        assert_eq!((clock.wait(1), clock.state.message()), (Phase::Failed, Some(NO_REASON)));
        assert_eq!(clock.wait(7), Phase::Failed);
        assert_eq!((clock.wait(1), clock.state.message()), (Phase::Idle, None));

        let mut clock = Clock::after(&[Event::StartRequested, Event::Starting]);
        assert_eq!(clock.on(Event::StartFailed("No microphone".into())).0, Phase::Failed);
        assert_eq!(clock.state.message(), Some("No microphone"));
        assert_eq!(clock.on(Event::Dismissed).0, Phase::Idle);

        // A big model and Bluetooth. A failure would be reported.
        let mut clock = Clock::after(&[Event::StartRequested]);
        clock.wait(15);
        clock.on(Event::Begun);
        assert_eq!(clock.wait(60), Phase::Starting);
        clock.on(Event::Starting);
        assert_eq!(clock.wait(55), Phase::Starting);

        // Cancelled and wanted again
        let mut clock = Clock::after(&[Event::StartRequested, Event::Begun, Event::Starting, Event::CancelRequested]);
        clock.on(Event::StartRequested);
        assert_eq!(clock.wait(60), Phase::Starting);

        // Slow, but it did start
        let mut clock = Clock::after(&[Event::StartRequested]);
        clock.wait(22);
        assert_eq!((clock.on(Event::Started).0, clock.state.message()), (Phase::Recording, None));
        assert_eq!(clock.wait(60), Phase::Recording);
    }

    #[test]
    fn a_refused_start_is_told_only_if_the_window_waits_for_it() {
        let refused = Event::Saving(Saving::Refused, Some("No model".into()));
        let mut clock = Clock::after(&[Event::StartRequested]);
        assert_eq!(clock.on(refused.clone()).0, Phase::Failed);
        assert_eq!(clock.state.message(), Some("No model"));
        // The user started it in Tandem and sees the reason there
        assert_eq!(Clock::new().on(refused.clone()).0, Phase::Idle);
        assert_eq!(Clock::after(&[Event::StartRequested, Event::CancelRequested]).on(refused).0, Phase::Idle);
    }

    #[test]
    fn a_failure_can_be_followed_by_another_start() {
        let mut clock = Clock::after(&[Event::Starting, Event::StartFailed("No microphone".into())]);
        assert_eq!(clock.on(Event::StartRequested), (Phase::Starting, Some(Action::Start)));
        assert_eq!(clock.wait(19), Phase::Starting);
    }

    #[test]
    fn a_cancel_during_the_start_waits_for_the_recording() {
        let mut clock = Clock::after(&[Event::StartRequested]);
        assert_eq!(clock.on(Event::CancelRequested), (Phase::Idle, None));
        assert_eq!(clock.on(Event::Starting), (Phase::Idle, None));
        assert_eq!(clock.on(Event::Started), (Phase::Idle, Some(Action::Cancel)));
        assert_eq!(clock.on(Event::Cancelled), (Phase::Idle, None));
        // The next recording is not cancelled
        assert_eq!(clock.on(Event::Starting), (Phase::Starting, None));
        assert_eq!(clock.on(Event::Started), (Phase::Recording, None));
    }

    #[test]
    fn a_cancel_waits_for_a_slow_start() {
        let mut clock = Clock::after(&[Event::StartRequested, Event::Begun, Event::CancelRequested]);
        // The model, then Bluetooth
        assert_eq!(clock.wait(40), Phase::Idle);
        clock.on(Event::Starting);
        assert_eq!(clock.wait(200), Phase::Idle);
        assert_eq!(clock.on(Event::Started), (Phase::Idle, Some(Action::Cancel)));

        // Another recording is starting: the cancel was not for this one
        let mut clock = Clock::after(&[Event::Begun, Event::Starting, Event::CancelRequested, Event::Begun, Event::Starting]);
        assert_eq!(clock.on(Event::Started), (Phase::Recording, None));
    }

    #[test]
    fn a_cancel_is_forgotten_if_the_recording_does_not_start() {
        for ending in [
            |clock: &mut Clock| { clock.wait(20); },
            |clock: &mut Clock| { clock.on(Event::StartFailed("No microphone".into())); },
            |clock: &mut Clock| { clock.on(Event::Saving(Saving::Failed, None)); },
            // The user changed his mind
            |clock: &mut Clock| { assert_eq!(clock.on(Event::StartRequested).1, Some(Action::Start)); },
        ] {
            let mut clock = Clock::after(&[Event::StartRequested, Event::CancelRequested]);
            ending(&mut clock);
            assert_ne!(clock.state.phase(), Phase::Failed);
            clock.on(Event::Starting);
            assert_eq!(clock.on(Event::Started), (Phase::Recording, None));
        }
    }

    #[test]
    fn a_recording_is_cancelled_once() {
        let mut clock = Clock::after(&[Event::Starting, Event::Started, Event::Paused]);
        assert_eq!(clock.on(Event::CancelRequested), (Phase::Idle, Some(Action::Cancel)));
        assert_eq!(clock.on(Event::CancelRequested), (Phase::Idle, None));
        // It still runs, so the window says so
        assert_eq!(clock.on(Event::CancelFailed).0, Phase::Paused);
        // Without a recording there is nothing to cancel
        for events in [vec![], vec![Event::Starting, Event::Started, Event::Stopping]] {
            assert_eq!(Clock::after(&events).on(Event::CancelRequested).1, None);
        }
    }

    #[test]
    fn a_start_right_after_a_cancel_waits_for_its_end() {
        let cancelled = [Event::Starting, Event::Started, Event::CancelRequested, Event::StartRequested];
        let mut clock = Clock::after(&cancelled);
        assert_eq!(clock.state.phase(), Phase::Starting);
        assert_eq!(clock.on(Event::Cancelled), (Phase::Starting, Some(Action::Start)));
        clock.on(Event::Begun);
        assert_eq!(clock.on(Event::Started), (Phase::Recording, None));

        // Not after all
        let mut clock = Clock::after(&cancelled);
        assert_eq!(clock.on(Event::CancelRequested), (Phase::Idle, None));
        assert_eq!(clock.on(Event::Cancelled), (Phase::Idle, None));

        // The first recording goes on
        assert_eq!(Clock::after(&cancelled).on(Event::CancelFailed), (Phase::Recording, None));
    }

    #[test]
    fn a_start_from_the_menu_bar_withdraws_a_cancel() {
        let mut clock = Clock::after(&[Event::StartRequested, Event::Begun, Event::CancelRequested]);
        assert_eq!(clock.on(Event::RequestedElsewhere), (Phase::Starting, None));
        assert_eq!(clock.on(Event::Started), (Phase::Recording, None));
        // It changes nothing else
        assert_eq!(clock.on(Event::RequestedElsewhere), (Phase::Recording, None));
        assert_eq!(Clock::new().on(Event::RequestedElsewhere), (Phase::Idle, None));
        let mut clock = Clock::after(&[Event::Starting, Event::Started, Event::Stopping, Event::RequestedElsewhere]);
        assert_eq!(clock.state.message(), Some(NEXT_WAITS));
        assert_eq!(clock.on(Event::Saving(Saving::Idle, None)).0, Phase::Starting);
    }

    #[test]
    fn a_start_command_does_not_touch_a_running_recording() {
        for events in [vec![Event::Starting, Event::Started], vec![Event::Starting, Event::Started, Event::Stopping]] {
            let mut clock = Clock::after(&events);
            let phase = clock.state.phase();
            assert_eq!(clock.on(Event::Begun).0, phase);
        }
    }

    #[test]
    fn a_stop_wins_over_a_cancel() {
        let mut clock = Clock::after(&[Event::Starting, Event::Started, Event::CancelRequested]);
        assert_eq!(clock.on(Event::Stopping).0, Phase::Processing);
        assert_eq!(clock.on(Event::CancelFailed).0, Phase::Processing);
    }

    #[test]
    fn saving_ends_even_if_the_interface_is_silent() {
        let mut clock = Clock::after(&[Event::Starting, Event::Started, Event::Stopping, Event::Stopped]);
        clock.wait(60);
        // Does not make it longer
        clock.on(Event::Saving(Saving::Processing, None));
        assert_eq!(clock.wait(29), Phase::Processing);
        assert_eq!(clock.wait(1), Phase::Idle);
        assert_eq!(clock.on(Event::Saving(Saving::Processing, None)).0, Phase::Idle);
    }

    #[test]
    fn a_failed_saving_is_told() {
        let mut clock = Clock::after(&[Event::Starting, Event::Started, Event::Stopping, Event::Stopped]);
        assert_eq!(clock.on(Event::Saving(Saving::Failed, Some("The disk is full".into()))).0, Phase::Failed);
        assert_eq!((clock.state.message(), clock.state.saving_failed()), (Some("The disk is full"), true));
        assert_eq!(clock.wait(8), Phase::Idle);
    }

    #[test]
    fn the_last_recording_does_not_change_the_next_one() {
        let mut clock = Clock::after(&[Event::Starting, Event::Started, Event::Stopping, Event::Stopped]);
        // Started by the interface when the last one is saved
        assert_eq!(clock.on(Event::StartRequested), (Phase::Processing, Some(Action::Start)));
        assert_eq!(clock.state.message(), Some(NEXT_WAITS));
        clock.on(Event::Stopped);
        assert_eq!(clock.state.message(), Some(NEXT_WAITS));
        assert_eq!(clock.on(Event::Saving(Saving::Idle, None)).0, Phase::Starting);
        assert_eq!(clock.state.message(), None);
        clock.on(Event::Begun);
        clock.on(Event::Starting);
        clock.on(Event::Started);
        for saving in [Saving::Processing, Saving::Idle, Saving::Failed] {
            assert_eq!(clock.on(Event::Saving(saving, None)).0, Phase::Recording);
        }
    }

    #[test]
    fn a_running_meeting_can_be_shown_by_tandem_itself() {
        let mut clock = Clock::new();
        assert!(!clock.state.can_make_room());
        for event in [Event::StartRequested, Event::Begun, Event::Starting, Event::Started, Event::Paused, Event::Resumed, Event::Stopping, Event::Stopped] {
            clock.on(event.clone());
            assert!(clock.state.can_make_room(), "{event:?}");
        }
        clock.on(Event::Saving(Saving::Idle, None));
        assert!(!clock.state.can_make_room());
        // A recording that is discarded is gone at once
        assert!(!Clock::after(&[Event::Starting, Event::Started, Event::CancelRequested]).state.can_make_room());
    }

    #[test]
    fn a_failure_brings_the_window_back() {
        for events in [
            vec![Event::Starting, Event::StartFailed("No microphone".into())],
            vec![Event::StartRequested, Event::Saving(Saving::Refused, None)],
            vec![Event::Starting, Event::Started, Event::Stopping, Event::Stopped, Event::Saving(Saving::Failed, None)],
        ] {
            let mut clock = Clock::after(&events);
            assert!(!clock.state.can_make_room(), "{events:?}");
            // The next recording has nothing to do with it
            clock.on(Event::Starting);
            assert!(clock.state.can_make_room());
        }
    }

    #[test]
    fn only_the_window_says_that_the_sound_has_ended() {
        let mut clock = Clock::after(&[Event::Starting, Event::Started, Event::StorageProblem(Some("Disk full".into()))]);
        // Tandem itself has a message for this
        assert!(clock.state.can_make_room());
        clock.on(Event::CaptureEnded("Audio device was disconnected".into()));
        assert!(!clock.state.can_make_room());
        clock.on(Event::Stopping);
        assert!(clock.state.can_make_room());
    }

    #[test]
    fn a_recording_without_sound_can_still_be_stopped() {
        let mut clock = Clock::after(&[Event::Starting, Event::Started]);
        assert_eq!(clock.on(Event::CaptureEnded("Audio device was disconnected".into())).0, Phase::Recording);
        assert_eq!(clock.state.message(), Some("Audio device was disconnected"));
        clock.on(Event::Stopping);
        assert_eq!(clock.state.message(), None);
        clock.on(Event::CaptureEnded("late".into()));
        assert_eq!(clock.state.message(), None);
    }
}
