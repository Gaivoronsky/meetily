//! Decides when to offer a recording and when a call has ended. Knows nothing about macOS.

use super::apps::CallApp;
use std::time::{Duration, Instant};

/// Two-way sound for this long is a call.
const TWO_WAY: Duration = Duration::from_secs(4);
/// The microphone alone for this long is a call too: nobody else has joined yet.
const ONE_WAY: Duration = Duration::from_secs(20);
/// A call without the microphone for this long has ended. Changing the device takes a few seconds.
const ENDED: Duration = Duration::from_secs(15);
/// How often the programs are looked at while somebody uses a microphone. The times above are counted from look to look.
pub const LOOK: Duration = Duration::from_secs(2);
/// Otherwise macOS tells when somebody begins. If it does not, a call is offered so much later.
pub const LOOK_ANYWAY: Duration = Duration::from_secs(60);

/// When the programs are looked at again
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// After `LOOK`
    Soon,
    /// When there is news about a microphone, a recording or a setting, or after `LOOK_ANYWAY`
    AfterNews,
    /// There is nothing to look for
    OnlyAfterNews,
}

impl Next {
    /// `is_used`: somebody uses a microphone. With a detector that is not idle it is always `Soon`.
    /// `is_old`: the settings could not be read now. Nobody tells when they can be, and then there may be something to look for.
    pub fn after(is_watching: bool, is_recording: bool, is_used: bool, is_old: bool) -> Self {
        if is_recording || is_watching && is_used {
            Self::Soon
        } else if is_watching || is_old {
            Self::AfterNews
        } else {
            Self::OnlyAfterNews
        }
    }
}

/// An app that uses the microphone right now.
#[derive(Debug, Clone)]
pub struct Activity {
    pub app: CallApp,
    /// The app also plays sound.
    pub output: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Offer to record the call.
    Offer(CallApp),
    /// The recorded call is over: offer to stop.
    Ended(CallApp),
    /// The last offer no longer applies.
    Withdraw,
}

struct Call {
    app: CallApp,
    started: Instant,
    two_way_since: Option<Instant>,
    last_seen: Instant,
    /// Offered, refused or recorded: do not offer again.
    settled: bool,
    recorded: bool,
}

impl Call {
    fn new(app: &CallApp, now: Instant) -> Self {
        Self { app: app.clone(), started: now, two_way_since: None, last_seen: now, settled: false, recorded: false }
    }

    /// The app uses the microphone now.
    fn seen(&mut self, now: Instant, output: bool) {
        self.last_seen = now;
        self.two_way_since = if output { self.two_way_since.or(Some(now)) } else { None };
    }

    fn is_certain(&self) -> bool {
        self.two_way_since.is_some_and(|since| self.last_seen - since >= TWO_WAY)
            || (!self.app.messenger && self.last_seen - self.started >= ONE_WAY)
    }
}

#[derive(Default)]
pub struct Detector {
    calls: Vec<Call>,
    was_recording: bool,
    /// What the user is being asked, by app
    offer: Option<(String, Question)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Question {
    Record,
    Stop,
}

impl Detector {
    /// Take the current state of all apps, every few seconds.
    pub fn update(&mut self, now: Instant, active: &[Activity], recording: bool) -> Option<Event> {
        for activity in active {
            let index = match self.calls.iter().position(|call| call.app.id == activity.app.id) {
                Some(index) => index,
                None => {
                    self.calls.push(Call::new(&activity.app, now));
                    self.calls.len() - 1
                }
            };
            self.calls[index].seen(now, activity.output);
        }

        if self.was_recording && !recording {
            // Stopped during a call: the user does not want this call recorded.
            for call in &mut self.calls {
                call.settled = true;
                call.recorded = false;
            }
        }
        self.was_recording = recording;
        if recording {
            for call in self.calls.iter_mut().filter(|call| call.is_certain()) {
                call.settled = true;
                call.recorded = true;
            }
        }

        let event = self.withdraw(now, recording).or_else(|| {
            if self.offer.is_some() {
                None
            } else if recording {
                self.ended(now)
            } else {
                self.new_call(now)
            }
        });
        self.calls.retain(|call| now - call.last_seen < ENDED);
        event
    }

    /// No call goes on or has just ended, and the user is not being asked. Then the time makes no difference.
    pub fn is_idle(&self) -> bool {
        self.calls.is_empty() && self.offer.is_none()
    }

    /// The user answered, or the offer disappeared.
    pub fn answered(&mut self) {
        self.offer = None;
    }

    fn withdraw(&mut self, now: Instant, recording: bool) -> Option<Event> {
        let (id, question) = self.offer.as_ref()?;
        let is_active = self.calls.iter().any(|call| call.app.id == *id && now == call.last_seen);
        let applies = match question {
            Question::Record => {
                let is_over = !self.calls.iter().any(|call| call.app.id == *id && now - call.last_seen < ENDED);
                !recording && !is_over
            }
            Question::Stop => recording && !is_active,
        };
        if applies {
            return None;
        }
        self.offer = None;
        Some(Event::Withdraw)
    }

    fn new_call(&mut self, now: Instant) -> Option<Event> {
        let call = self.calls.iter_mut().find(|call| !call.settled && call.last_seen == now && call.is_certain())?;
        call.settled = true;
        self.offer = Some((call.app.id.clone(), Question::Record));
        Some(Event::Offer(call.app.clone()))
    }

    /// Every recorded call has ended.
    fn ended(&mut self, now: Instant) -> Option<Event> {
        let mut recorded = self.calls.iter().filter(|call| call.recorded).peekable();
        recorded.peek()?;
        if !recorded.all(|call| now - call.last_seen >= ENDED) {
            return None;
        }
        let call = self.calls.iter().filter(|call| call.recorded).max_by_key(|call| call.last_seen)?;
        self.offer = Some((call.app.id.clone(), Question::Stop));
        Some(Event::Ended(call.app.clone()))
    }
}

/// Finds the program of a recording: the one that had calls for the longest time while it ran. So another call in between
/// does not count, and neither does a voice message, which is no call.
#[derive(Default)]
pub struct RecordedCalls {
    /// Number of the recording with these calls
    recording: u64,
    /// The last call of every program, and how long those before it were
    calls: Vec<(Call, Duration)>,
}

impl RecordedCalls {
    /// Take the current state of all apps, every few seconds while sound is recorded. The next recording begins without
    /// the calls of the last one.
    pub fn update(&mut self, recording: u64, now: Instant, active: &[Activity]) -> Option<&CallApp> {
        if self.recording != recording {
            *self = Self { recording, calls: Vec::new() };
        }
        for activity in active {
            let index = match self.calls.iter().position(|(call, _)| call.app.id == activity.app.id) {
                Some(index) => index,
                None => {
                    self.calls.push((Call::new(&activity.app, now), Duration::ZERO));
                    self.calls.len() - 1
                }
            };
            let (call, before) = &mut self.calls[index];
            if now - call.last_seen >= ENDED {
                *before += recorded_time(call);
                *call = Call::new(&activity.app, now);
            }
            call.seen(now, activity.output);
            call.recorded |= call.is_certain();
        }
        let times = self.calls.iter().map(|(call, before)| (*before + recorded_time(call), &call.app));
        // Of two with the same time the first one, so that the answer does not change to and fro
        times.filter(|(time, _)| !time.is_zero()).rev().max_by_key(|(time, _)| *time).map(|(_, app)| app)
    }
}

/// Nothing for what was too short to be a call
fn recorded_time(call: &Call) -> Duration {
    if call.recorded { call.last_seen - call.started } else { Duration::ZERO }
}

/// Knows the recording that began with an offer or a reminder, or by itself with a call. Only this one may stop
/// without an answer: a recording that the user started by hand can be about something else.
pub struct OwnRecording(Option<u64>);

impl OwnRecording {
    pub const fn none() -> Self {
        Self(None)
    }

    /// Asked for now, after so many recordings. If one runs already, there will be no new one.
    pub fn requested(&mut self, (recordings, is_running): (u64, bool)) {
        if !is_running {
            self.0 = Some(recordings + 1);
        }
    }

    /// The next recording is one of the user.
    pub fn did_not_start(&mut self) {
        self.0 = None;
    }

    pub fn is(&self, (recordings, is_running): (u64, bool)) -> bool {
        is_running && self.0 == Some(recordings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the detector with an update every two seconds.
    struct Clock {
        detector: Detector,
        now: Instant,
    }

    impl Clock {
        fn new() -> Self {
            Self { detector: Detector::default(), now: Instant::now() }
        }

        /// Events during `seconds`, with the seconds since the start of this period.
        fn run(&mut self, seconds: u64, active: &[Activity], recording: bool) -> Vec<(u64, Event)> {
            (0..seconds / 2)
                .filter_map(|step| {
                    self.now += Duration::from_secs(2);
                    self.detector.update(self.now, active, recording).map(|event| (step * 2, event))
                })
                .collect()
        }
    }

    /// Runs the detector as macos.rs does. `uses` are seconds in which the app has the microphone.
    /// Returns the seconds of all looks, and the events with theirs.
    fn looks(app: &CallApp, uses_of_app: &[std::ops::Range<u64>], is_told: bool, seconds: u64) -> (Vec<u64>, Vec<(u64, Event)>) {
        let (mut detector, start) = (Detector::default(), Instant::now());
        let (mut next, mut last) = (Next::Soon, 0);
        let (mut looks, mut events) = (Vec::new(), Vec::new());
        for second in 1..seconds {
            let has_news = is_told && uses_of_app.iter().any(|used| [used.start, used.end].contains(&second));
            let is_due = match next {
                Next::Soon => second - last >= LOOK.as_secs(),
                Next::AfterNews => has_news || second - last >= LOOK_ANYWAY.as_secs(),
                Next::OnlyAfterNews => has_news,
            };
            if !is_due {
                continue;
            }
            last = second;
            looks.push(second);
            let is_used = uses_of_app.iter().any(|used| used.contains(&second));
            let active = if is_used { uses(app, true) } else { Vec::new() };
            if let Some(event) = detector.update(start + Duration::from_secs(second), &active, false) {
                events.push((second, event));
            }
            next = if detector.is_idle() { Next::after(true, false, is_used, false) } else { Next::Soon };
        }
        (looks, events)
    }

    #[test]
    fn nothing_is_looked_at_while_nobody_uses_a_microphone() {
        let zoom = app("Zoom", false);
        let offered = |second: u64| [(second, Event::Offer(zoom.clone())), (second + 26, Event::Withdraw)];
        // The rhythm begins with the call. After it there is one until the call is forgotten, and then none.
        let (seen, events) = looks(&zoom, &[101..117], true, 400);
        let expected: Vec<u64> = [2, 62].into_iter().chain((101..=131).step_by(2)).chain((191..400).step_by(60)).collect();
        assert_eq!(seen, expected);
        assert_eq!(events, offered(105));
        // A short break is not the end, and what comes later is another call
        let (_, events) = looks(&zoom, &[101..107, 113..117, 1000..1016], true, 1500);
        assert_eq!(events, [offered(105), offered(1004)].concat());
        // Also if the last look at a microphone that is free was just before
        assert_eq!(looks(&zoom, &[63..79], true, 200).1, offered(67));
    }

    #[test]
    fn a_call_that_macos_does_not_tell_is_found_too() {
        let zoom = app("Zoom", false);
        let (_, events) = looks(&zoom, &[63..600], false, 900);
        assert_eq!(events[0], (126, Event::Offer(zoom)));
    }

    #[test]
    fn without_offers_only_a_recording_is_watched() {
        assert_eq!(Next::after(false, false, false, false), Next::OnlyAfterNews);
        for is_watching in [false, true] {
            assert_eq!(Next::after(is_watching, true, false, false), Next::Soon);
        }
    }

    #[test]
    fn settings_that_are_not_readable_are_looked_at_again() {
        for state in 0..8 {
            let [is_watching, is_recording, is_used] = [1, 2, 4].map(|bit| state & bit != 0);
            let [known, old] = [false, true].map(|is_old| Next::after(is_watching, is_recording, is_used, is_old));
            assert_eq!(old, if known == Next::OnlyAfterNews { Next::AfterNews } else { known });
        }
    }

    fn app(name: &str, messenger: bool) -> CallApp {
        CallApp { id: name.to_lowercase(), name: name.into(), messenger }
    }

    fn uses(app: &CallApp, output: bool) -> Vec<Activity> {
        vec![Activity { app: app.clone(), output }]
    }

    #[test]
    fn a_call_is_offered_once_and_again_only_after_it_ended() {
        let (zoom, mut clock) = (app("Zoom", false), Clock::new());
        assert_eq!(clock.run(60, &uses(&zoom, true), false), [(4, Event::Offer(zoom.clone()))]);
        clock.detector.answered();
        assert_eq!(clock.run(600, &uses(&zoom, true), false), []);
        // Changing the microphone is not a new call.
        assert_eq!(clock.run(8, &[], false), []);
        assert_eq!(clock.run(60, &uses(&zoom, true), false), []);
        // The next call is.
        clock.run(20, &[], false);
        assert_eq!(clock.run(60, &uses(&zoom, true), false), [(4, Event::Offer(zoom))]);
    }

    #[test]
    fn waiting_alone_is_a_call_but_a_voice_message_is_not() {
        let mut clock = Clock::new();
        assert_eq!(clock.run(60, &uses(&app("Chrome", false), false), false), [(20, Event::Offer(app("Chrome", false)))]);
        let mut clock = Clock::new();
        assert_eq!(clock.run(300, &uses(&app("Telegram", true), false), false), []);
        assert_eq!(clock.run(10, &uses(&app("Telegram", true), true), false), [(4, Event::Offer(app("Telegram", true)))]);
        // A few words into the microphone of a web page
        let mut clock = Clock::new();
        assert_eq!(clock.run(10, &uses(&app("Chrome", false), false), false), []);
    }

    #[test]
    fn an_offer_disappears_when_the_call_ends_or_is_recorded() {
        let (zoom, mut clock) = (app("Zoom", false), Clock::new());
        clock.run(10, &uses(&zoom, true), false);
        assert_eq!(clock.run(60, &[], false), [(14, Event::Withdraw)]);

        let mut clock = Clock::new();
        clock.run(10, &uses(&zoom, true), false);
        assert_eq!(clock.run(10, &uses(&zoom, true), true), [(0, Event::Withdraw)]);
    }

    #[test]
    fn the_end_of_a_recorded_call_is_noticed_once() {
        let (zoom, mut clock) = (app("Zoom", false), Clock::new());
        clock.run(10, &uses(&zoom, true), false);
        clock.detector.answered();
        assert_eq!(clock.run(100, &uses(&zoom, true), true), []);
        assert_eq!(clock.run(100, &[], true), [(14, Event::Ended(zoom.clone()))]);
        clock.detector.answered();
        assert_eq!(clock.run(100, &[], true), []);
    }

    #[test]
    fn a_call_that_continues_takes_the_question_back() {
        let (zoom, mut clock) = (app("Zoom", false), Clock::new());
        clock.run(20, &uses(&zoom, true), true);
        assert_eq!(clock.run(20, &[], true), [(14, Event::Ended(zoom.clone()))]);
        assert_eq!(clock.run(10, &uses(&zoom, true), true), [(0, Event::Withdraw)]);
        assert_eq!(clock.run(20, &[], true), [(14, Event::Ended(zoom))]);
    }

    #[test]
    fn a_recording_without_a_call_is_left_alone() {
        let mut clock = Clock::new();
        assert_eq!(clock.run(600, &[], true), []);
        // Dictating for a moment during the recording is not a call that ended.
        clock.run(6, &uses(&app("Chrome", false), false), true);
        assert_eq!(clock.run(60, &[], true), []);
    }

    #[test]
    fn stopping_the_recording_during_a_call_is_respected() {
        let (zoom, mut clock) = (app("Zoom", false), Clock::new());
        clock.run(30, &uses(&zoom, true), true);
        assert_eq!(clock.run(600, &uses(&zoom, true), false), []);
    }

    /// The program of a recording with these uses of the microphone one after the other, in seconds
    fn program(uses: &[(u64, &[Activity])]) -> Option<String> {
        let (mut calls, mut now, mut found) = (RecordedCalls::default(), Instant::now(), None);
        for (seconds, active) in uses {
            for _ in 0..seconds / 2 {
                now += Duration::from_secs(2);
                found = calls.update(1, now, active).map(|app| app.name.clone());
            }
        }
        found
    }

    #[test]
    fn a_recording_has_the_program_of_its_longest_call() {
        let (zoom, telegram, chrome) = (app("Zoom", false), app("Telegram", true), app("Chrome", false));
        let both = [uses(&zoom, true), uses(&telegram, true)].concat();
        // It begins some minutes later, and another one comes in between or after it
        assert_eq!(program(&[(300, &[]), (600, &uses(&zoom, true)), (60, &both), (300, &uses(&telegram, true))]).as_deref(), Some("Zoom"));
        assert_eq!(program(&[(60, &uses(&telegram, true)), (600, &uses(&zoom, true))]).as_deref(), Some("Zoom"));
        // It had breaks, for example while the microphone was off
        let parts = [(200, &uses(&zoom, true)[..]), (40, &[]), (200, &uses(&zoom, true)), (40, &[]), (300, &uses(&chrome, true))];
        assert_eq!(program(&parts).as_deref(), Some("Zoom"));
        // The others are silent at the end
        assert_eq!(program(&[(60, &uses(&telegram, true)), (60, &uses(&telegram, false))]).as_deref(), Some("Telegram"));
        // Of two with the same time always the same
        assert_eq!(program(&[(60, &both)]).as_deref(), Some("Zoom"));
    }

    #[test]
    fn a_recording_without_a_call_has_no_program() {
        let (telegram, chrome) = (app("Telegram", true), app("Chrome", false));
        assert_eq!(program(&[(600, &[])]), None);
        // Voice messages, also with a sound at their beginning, and a few words into a web page, again and again
        let message = [(2, &uses(&telegram, true)[..]), (20, &uses(&telegram, false)), (30, &[]), (10, &uses(&chrome, false)), (30, &[])];
        assert_eq!(program(&message.repeat(10)), None);
        // They do not win over a short call
        let call = [(8, &uses(&app("Zoom", false), true)[..])];
        assert_eq!(program(&[&message.repeat(10)[..], &call].concat()).as_deref(), Some("Zoom"));
    }

    #[test]
    fn the_next_recording_does_not_get_the_program_of_the_last_one() {
        let (zoom, mut calls, start) = (uses(&app("Zoom", false), true), RecordedCalls::default(), Instant::now());
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        for second in 0..60 {
            calls.update(1, at(second), &zoom);
        }
        assert!(calls.update(1, at(60), &[]).is_some());
        assert_eq!(calls.update(2, at(62), &[]), None);
        // The call goes on, and has to be recognised anew
        assert_eq!(calls.update(2, at(64), &zoom), None);
        assert!(calls.update(2, at(68), &zoom).is_some());
    }

    #[test]
    fn only_a_recording_that_began_with_a_call_is_an_own_one() {
        let mut own = OwnRecording::none();
        assert!(!own.is((1, true)));
        own.requested((1, false));
        assert!(!own.is((1, false)) && own.is((2, true)));
        // Stopped, and started again by hand
        assert!(!own.is((2, false)) && !own.is((3, true)));
    }

    #[test]
    fn a_recording_by_hand_does_not_become_an_own_one() {
        let mut own = OwnRecording::none();
        // An old reminder is answered while something is recorded
        own.requested((4, true));
        assert!(!own.is((4, true)) && !own.is((5, true)));
        // There was no model, and the user starts it later
        own.requested((4, false));
        own.did_not_start();
        assert!(!own.is((5, true)));
        // The answer to a second card does not change what the recording is
        own.requested((5, false));
        own.requested((6, true));
        assert!(own.is((6, true)));
    }
}
