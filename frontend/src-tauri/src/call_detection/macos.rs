//! Watches the programs that use the microphone and talks to the user through a small card.
//!
//! The Core Audio process query is ported from Meetily pull request 875 by omar7l (MIT):
//! <https://github.com/Zackriya-Solutions/meetily/pull/875>

use super::apps::{identify, known_as, CallApp};
use super::card::{self, Answer, Card};
use super::commands::{data_dir, mute};
use super::detector::{Activity, Detector, Event, Next, OwnRecording, RecordedCalls, LOOK, LOOK_ANYWAY};
use super::settings::Settings;
use crate::audio::awake::Awake;
use crate::audio::recording_commands::{is_taking_sound, last_recording, set_program};
use crate::meeting_program::Program;
use crate::settings_files::LastRead;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication};
use objc2_foundation::NSString;
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;

/// An offer without an answer disappears.
const REMINDER_SHOWN: Duration = Duration::from_secs(3 * 60);
const OFFER_TIMEOUT: Duration = Duration::from_secs(60);
const START_TIMEOUT: Duration = Duration::from_secs(20);

const SYSTEM_OBJECT: u32 = 1;
const PROCESS_LIST: &[u8; 4] = b"prs#";
const PROCESS_ID: &[u8; 4] = b"ppid";
const BUNDLE_ID: &[u8; 4] = b"pbid";
const IS_RUNNING_INPUT: &[u8; 4] = b"piri";
const IS_RUNNING_OUTPUT: &[u8; 4] = b"piro";
const DEVICE_LIST: &[u8; 4] = b"dev#";
const STREAMS: &[u8; 4] = b"stm#";
/// By any program, also by Tandem itself. It is told without a permission.
const IS_RUNNING_SOMEWHERE: &[u8; 4] = b"gone";

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

fn address(selector: &[u8; 4]) -> Address {
    Address { selector: u32::from_be_bytes(*selector), scope: u32::from_be_bytes(*b"glob"), element: 0 }
}

type Listener = extern "C" fn(object: u32, count: u32, addresses: *const Address, data: *mut c_void) -> i32;

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectHasProperty(object: u32, address: *const Address) -> u8;
    fn AudioObjectGetPropertyDataSize(
        object: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
    ) -> i32;
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn AudioObjectAddPropertyListener(object: u32, address: *const Address, listener: Listener, data: *mut c_void) -> i32;
    fn AudioObjectRemovePropertyListener(object: u32, address: *const Address, listener: Listener, data: *mut c_void) -> i32;
}

/// macOS 14.2 and later list the processes that use audio.
pub fn is_supported() -> bool {
    unsafe { AudioObjectHasProperty(SYSTEM_OBJECT, &address(PROCESS_LIST)) != 0 }
}

/// `None` if the process has just ended.
fn number(object: u32, selector: &[u8; 4]) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let status = unsafe {
        AudioObjectGetPropertyData(object, &address(selector), 0, std::ptr::null(), &mut size, (&mut value as *mut u32).cast())
    };
    (status == 0).then_some(value)
}

fn bundle_id(object: u32) -> Option<String> {
    let mut value: *mut NSString = std::ptr::null_mut();
    let mut size = std::mem::size_of_val(&value) as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &address(BUNDLE_ID),
            0,
            std::ptr::null(),
            &mut size,
            (&mut value as *mut *mut NSString).cast(),
        )
    };
    if status != 0 {
        return None;
    }
    // The caller owns the string. A CFString is an NSString.
    unsafe { objc2::rc::Retained::from_raw(value) }.map(|id| id.to_string())
}

/// All processes that use audio, or all devices
fn objects(list: &[u8; 4]) -> Vec<u32> {
    let mut size = 0;
    let list = address(list);
    if unsafe { AudioObjectGetPropertyDataSize(SYSTEM_OBJECT, &list, 0, std::ptr::null(), &mut size) } != 0 {
        return Vec::new();
    }
    let mut objects = vec![0u32; size as usize / 4];
    let status = unsafe {
        AudioObjectGetPropertyData(SYSTEM_OBJECT, &list, 0, std::ptr::null(), &mut size, objects.as_mut_ptr().cast())
    };
    if status != 0 {
        return Vec::new();
    }
    objects.truncate(size as usize / 4);
    objects
}

/// There is something new: a setting, a recording, or a device that starts, stops, comes or goes.
static NEWS: Notify = Notify::const_new();

/// Look for calls at once, if nothing is looked at just now.
pub fn look_now() {
    NEWS.notify_one();
}

/// macOS calls it on a thread of its own, maybe once more after it was removed. So it has no data that could be gone.
extern "C" fn device_changed(_object: u32, _count: u32, _addresses: *const Address, _data: *mut c_void) -> i32 {
    look_now();
    0
}

fn listen(object: u32, selector: &[u8; 4]) -> bool {
    unsafe { AudioObjectAddPropertyListener(object, &address(selector), device_changed, std::ptr::null_mut()) == 0 }
}

/// Fails for a device that is gone, but its listener is gone with it.
fn stop_listening(object: u32, selector: &[u8; 4]) {
    unsafe { AudioObjectRemovePropertyListener(object, &address(selector), device_changed, std::ptr::null_mut()) };
}

fn is_microphone(device: u32) -> bool {
    let streams = Address { scope: u32::from_be_bytes(*b"inpt"), ..address(STREAMS) };
    let mut size = 0;
    unsafe { AudioObjectGetPropertyDataSize(device, &streams, 0, std::ptr::null(), &mut size) == 0 && size > 0 }
}

/// Listens to every microphone, so that nothing has to be looked at while nobody uses one.
#[derive(Default)]
struct Microphones {
    is_list_heard: bool,
    heard: Vec<u32>,
}

impl Microphones {
    /// Follows those that come and go, and returns whether somebody uses one. First it listens and then it looks, so that
    /// nothing is missed in between.
    fn are_used(&mut self) -> bool {
        self.is_list_heard = self.is_list_heard || listen(SYSTEM_OBJECT, DEVICE_LIST);
        let mut there = objects(DEVICE_LIST);
        there.retain(|device| is_microphone(*device));
        for gone in self.heard.extract_if(.., |device| !there.contains(device)) {
            stop_listening(gone, IS_RUNNING_SOMEWHERE);
        }
        for device in &there {
            if !self.heard.contains(device) && listen(*device, IS_RUNNING_SOMEWHERE) {
                self.heard.push(*device);
            }
        }
        there.iter().any(|device| number(*device, IS_RUNNING_SOMEWHERE) == Some(1))
    }
}

impl Drop for Microphones {
    fn drop(&mut self) {
        self.heard.iter().for_each(|device| stop_listening(*device, IS_RUNNING_SOMEWHERE));
        if self.is_list_heard {
            stop_listening(SYSTEM_OBJECT, DEVICE_LIST);
        }
    }
}

/// Name of a running app with a Dock icon.
fn app_name(id: &str) -> Option<String> {
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(id))
        .iter()
        .find(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .filter(|app| !app.executableURL().and_then(|url| url.to_file_path()).is_some_and(|program| is_tandem(&program)))
        .and_then(|app| app.localizedName())
        .map(|name| name.to_string())
}

/// Another Tandem, which can be built with any identifier. Its program has the same name, and what it records is no call.
fn is_tandem(program: &Path) -> bool {
    std::env::current_exe().is_ok_and(|own| own.file_name() == program.file_name())
}

/// The app that a process is a part of. `None` for an app itself, and for a service of macOS.
fn owner(process: u32) -> Option<String> {
    let app = |process: i32| {
        NSRunningApplication::runningApplicationWithProcessIdentifier(process).filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
    };
    let process = process as i32;
    if app(process).is_some() {
        return None;
    }
    app(responsible(process)?)?.bundleIdentifier().map(|id| id.to_string())
}

/// Which process macOS holds responsible for another one, such as for a part of a browser. It has no public header, so it is
/// looked for while the app runs, as in recording-window/Sounds.swift.
fn responsible(process: i32) -> Option<i32> {
    static ASK: OnceLock<Option<unsafe extern "C" fn(i32) -> i32>> = OnceLock::new();
    let ask = (*ASK.get_or_init(|| {
        let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"responsibility_get_pid_responsible_for_pid".as_ptr()) };
        (!found.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn(i32) -> i32>(found) })
    }))?;
    Some(unsafe { ask(process) }).filter(|found| *found > 0 && *found != process)
}

/// Apps that use the microphone right now and may be calls.
fn activity() -> Vec<Activity> {
    let own_process = std::process::id();
    let mut active: Vec<Activity> = Vec::new();
    for object in objects(PROCESS_LIST) {
        if number(object, IS_RUNNING_INPUT) != Some(1) || number(object, PROCESS_ID) == Some(own_process) {
            continue;
        }
        let part_of = number(object, PROCESS_ID).and_then(owner);
        let Some(app) = bundle_id(object).and_then(|bundle| identify(&known_as(bundle, part_of), app_name)) else { continue };
        let output = number(object, IS_RUNNING_OUTPUT) == Some(1);
        match active.iter_mut().find(|known| known.app == app) {
            Some(known) => known.output |= output,
            None => active.push(Activity { app, output }),
        }
    }
    active
}

static DETECTOR: Mutex<Option<Detector>> = Mutex::new(None);

fn with_detector<T>(action: impl FnOnce(&mut Detector) -> T) -> T {
    let mut detector = DETECTOR.lock().unwrap_or_else(|e| e.into_inner());
    action(detector.get_or_insert_with(Detector::default))
}

static OWN: Mutex<OwnRecording> = Mutex::new(OwnRecording::none());

fn with_own<T>(action: impl FnOnce(&mut OwnRecording) -> T) -> T {
    action(&mut OWN.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Returns false if there was no news for a long time.
async fn wait(next: Next) -> bool {
    match next {
        // News waits too, so that the rhythm stays the same
        Next::Soon => tokio::time::sleep(LOOK).await,
        Next::AfterNews => return tokio::time::timeout(LOOK_ANYWAY, NEWS.notified()).await.is_ok(),
        Next::OnlyAfterNews => NEWS.notified().await,
    }
    true
}

/// Watch for calls until the app quits. While the setting is off, a recording from a reminder still has to end with its
/// call, and every recording is told the program of its call. Otherwise nothing is done then.
pub fn start(app: &AppHandle) {
    if !is_supported() {
        log::info!("Call detection needs macOS 14.2 or later");
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut awake = None;
        let mut microphones = None;
        let mut was_watching = false;
        let mut recorded = RecordedCalls::default();
        let mut read = LastRead::default();
        let mut next = Next::Soon;
        loop {
            let is_told = wait(next).await;
            let Ok(data_dir) = data_dir(&app) else { continue };
            read.update(Settings::load(&data_dir));
            let settings = &read.settings;
            // First, so that a recording that starts just now is not taken for the last one
            let is_heard = is_taking_sound();
            let running = last_recording();
            let is_own = with_own(|own| own.is(running));
            let is_watching = settings.enabled || is_own;
            if std::mem::replace(&mut was_watching, is_watching) && !is_watching {
                with_detector(|detector| *detector = Detector::default());
                card::hide(&app);
            }
            let is_used = settings.enabled && microphones.get_or_insert_with(Microphones::default).are_used();
            if !settings.enabled || is_used && !is_told {
                // macOS should have told it. Its sound service may be a new one, so the next look listens anew.
                microphones = None;
            }
            next = Next::after(is_watching, running.1, is_used, read.is_old);
            if !is_watching {
                awake = None;
                if !is_heard {
                    continue;
                }
            }
            let mut active = autoreleasepool(|_| activity());
            if is_heard {
                // Also of an app with "Never for ...", which is only about offers
                if let Some(call) = recorded.update(running.0, Instant::now(), &active) {
                    set_program(Program { id: call.program_id().to_string(), name: call.name.clone() });
                }
            }
            if !is_watching {
                continue;
            }
            active.retain(|activity| !settings.is_muted(&activity.app.id));
            match with_detector(|detector| detector.update(Instant::now(), &active, running.1)) {
                Some(Event::Offer(call)) if settings.automatic => {
                    log::info!("Recording a call in {}", call.name);
                    with_detector(Detector::answered);
                    record(&app, &call, true);
                }
                Some(Event::Ended(call)) if is_own => {
                    log::info!("The recorded call in {} has ended, the recording stops soon", call.name);
                    stop_soon(&app, call, running);
                }
                Some(Event::Offer(call)) => {
                    log::info!("Offering to record a call in {}", call.name);
                    ask(&app, Card::Offer(call));
                }
                Some(Event::Ended(call)) => {
                    log::info!("The recorded call in {} has ended", call.name);
                    ask(&app, Card::Ended(call));
                }
                Some(Event::Withdraw) => card::hide(&app),
                None => {}
            }
            if !with_detector(|detector| detector.is_idle()) {
                next = Next::Soon;
            }
            if next == Next::Soon {
                awake.get_or_insert_with(|| Awake::while_waiting("Waiting for calls"));
            } else {
                awake = None;
            }
        }
    });
}

fn ask(app: &AppHandle, question: Card) {
    let call = question.call().clone();
    let answering_app = app.clone();
    let shown = card::show(app, question, move |answer| answered(&answering_app, &call, answer));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(OFFER_TIMEOUT).await;
        if card::hide_if_shown(&app, shown) {
            with_detector(Detector::answered);
        }
    });
}

/// Stops a recording that began with the call after a countdown, unless the user wants to go on or the call does.
fn stop_soon(app: &AppHandle, call: CallApp, recording: (u64, bool)) {
    let (answering_app, answered_call) = (app.clone(), call.clone());
    let shown = card::show(app, Card::Stopping(call), move |answer| answered(&answering_app, &answered_call, answer));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for left in (1..=card::SECONDS_TO_STOP).rev() {
            card::tell(&app, shown, card::stopping_in(left));
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        // Not if it was answered or withdrawn meanwhile
        if card::hide_if_shown(&app, shown) {
            with_detector(Detector::answered);
            if last_recording() == recording {
                crate::tray::stop_recording(&app);
            }
        }
    });
}

/// A meeting in the calendar begins. Joining opens its link in the browser or in the app of the call. `on_record` is
/// told before the recording starts.
pub fn remind(app: &AppHandle, title: String, link: Option<String>, on_record: impl Fn() + Send + 'static) {
    let calendar = CallApp { id: "com.apple.iCal".to_string(), name: title, messenger: false };
    let (answering_app, call, address) = (app.clone(), calendar.clone(), link.clone());
    let shown = card::show(app, Card::Upcoming(calendar, link), move |answer| {
        if answer != Answer::Record {
            return answered(&answering_app, &call, answer);
        }
        if let Some(Err(e)) = address.as_ref().map(open::that_detached) {
            log::error!("The call did not open: {}", e);
        }
        with_detector(Detector::answered);
        on_record();
        // Without a link it can be a meeting in a room, which does not end with a call
        record(&answering_app, &call, address.is_some());
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(REMINDER_SHOWN).await;
        card::hide_if_shown(&app, shown);
    });
}

fn answered(app: &AppHandle, call: &CallApp, answer: Answer) {
    with_detector(Detector::answered);
    match answer {
        Answer::Record => record(app, call, true),
        Answer::Stop => {
            card::hide(app);
            crate::tray::stop_recording(app);
        }
        Answer::Never => {
            card::hide(app);
            if let Err(e) = mute(app, &call.id, &call.name) {
                log::error!("Failed to mute calls of {}: {}", call.name, e);
            }
        }
        Answer::Open => {
            card::hide(app);
            crate::tray::focus_main_window(app);
        }
        Answer::Dismiss => card::hide(app),
    }
}

/// Start recording without opening the main window, and say whether it worked.
fn record(app: &AppHandle, call: &CallApp, ends_with_call: bool) {
    let (app, call) = (app.clone(), call.clone());
    super::take_start_failure();
    super::take_start_cancel();
    if ends_with_call {
        with_own(|own| own.requested(last_recording()));
    }
    let starting = card::show(&app, Card::Starting(call.clone()), |_| {});
    crate::recording_window::report_start_request();
    if let Err(e) = app.emit("start-recording-requested", ()) {
        log::error!("Failed to request a recording: {}", e);
    }
    tauri::async_runtime::spawn(async move {
        let deadline = Instant::now() + START_TIMEOUT;
        let mut reason = None;
        while reason.is_none() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if super::take_start_cancel() {
                with_own(OwnRecording::did_not_start);
                card::hide_if_shown(&app, starting);
                return;
            }
            reason = super::take_start_failure();
            if crate::audio::recording_commands::is_recording().await {
                let shown = card::show(&app, Card::Recording(call), |_| {});
                tokio::time::sleep(Duration::from_secs(3)).await;
                card::hide_if_shown(&app, shown);
                return;
            }
        }
        with_own(OwnRecording::did_not_start);
        log::error!("The recording requested for a call did not start");
        let answering_app = app.clone();
        let failed_call = call.clone();
        let reason = reason.unwrap_or_else(|| "Open Tandem to see why.".to_string());
        card::show(&app, Card::Failed(call, reason), move |answer| answered(&answering_app, &failed_call, answer));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_tells_which_programs_use_audio() {
        if !is_supported() {
            return;
        }
        let programs: Vec<String> = objects(PROCESS_LIST).into_iter().filter_map(bundle_id).collect();
        // No sound system in some test environments
        assert!(objects(PROCESS_LIST).is_empty() || programs.iter().any(|id| id.starts_with("com.apple.")));
        assert_eq!(app_name("com.example.not-installed"), None);
    }

    #[test]
    fn every_microphone_is_listened_to_once() {
        let mut microphones = Microphones::default();
        microphones.are_used();
        let there: Vec<u32> = objects(DEVICE_LIST).into_iter().filter(|device| is_microphone(*device)).collect();
        assert_eq!(microphones.heard, there);
        // One has come, and another one is gone
        if let Some(new) = microphones.heard.pop() {
            stop_listening(new, IS_RUNNING_SOMEWHERE);
        }
        microphones.heard.push(u32::MAX);
        microphones.are_used();
        assert_eq!(microphones.heard, there);
        // Nothing is left behind, or macOS would refuse a second listener
        drop(microphones);
        assert!(there.iter().all(|device| listen(*device, IS_RUNNING_SOMEWHERE)));
        there.iter().for_each(|device| stop_listening(*device, IS_RUNNING_SOMEWHERE));
    }

    #[test]
    fn a_second_tandem_is_known_by_its_program() {
        let own = std::env::current_exe().unwrap();
        assert!(is_tandem(&Path::new("/Applications/Second.app/Contents/MacOS").join(own.file_name().unwrap())));
        assert!(!is_tandem(Path::new("/Applications/zoom.us.app/Contents/MacOS/zoom.us")));
    }
}
