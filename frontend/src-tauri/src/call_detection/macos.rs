//! Watches the programs that use the microphone and talks to the user through a small card.
//!
//! The Core Audio process query is ported from Meetily pull request 875 by omar7l (MIT):
//! <https://github.com/Zackriya-Solutions/meetily/pull/875>

use super::apps::{identify, known_as, CallApp};
use super::card::{self, Answer, Card};
use super::commands::{data_dir, mute};
use super::detector::{Activity, Detector, Event, OwnRecording, RecordedCalls};
use super::settings::Settings;
use crate::audio::recording_commands::{is_taking_sound, last_recording, set_program};
use crate::meeting_program::Program;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const INTERVAL: Duration = Duration::from_secs(2);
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

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

fn address(selector: &[u8; 4]) -> Address {
    Address { selector: u32::from_be_bytes(*selector), scope: u32::from_be_bytes(*b"glob"), element: 0 }
}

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

fn processes() -> Vec<u32> {
    let mut size = 0;
    let list = address(PROCESS_LIST);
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
    for object in processes() {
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
        let mut recorded = RecordedCalls::default();
        loop {
            tokio::time::sleep(INTERVAL).await;
            let Ok(data_dir) = data_dir(&app) else { continue };
            let settings = Settings::load(&data_dir).unwrap_or_default();
            // First, so that a recording that starts just now is not taken for the last one
            let is_heard = is_taking_sound();
            let running = last_recording();
            let is_own = with_own(|own| own.is(running));
            let is_watching = settings.enabled || is_own;
            if !is_watching && awake.take().is_some() {
                with_detector(|detector| *detector = Detector::default());
                card::hide(&app);
            }
            if !is_watching && !is_heard {
                continue;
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
            // Without this macOS slows down apps without a visible window, for minutes.
            awake.get_or_insert_with(StayAwake::new);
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
        }
    });
}

struct StayAwake(objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_foundation::NSObjectProtocol>>);
unsafe impl Send for StayAwake {}

impl StayAwake {
    fn new() -> Self {
        // The computer may still go to sleep.
        Self(NSProcessInfo::processInfo().beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
            &NSString::from_str("Waiting for calls"),
        ))
    }
}

impl Drop for StayAwake {
    fn drop(&mut self) {
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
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
        let programs: Vec<String> = processes().into_iter().filter_map(bundle_id).collect();
        // No sound system in some test environments
        assert!(processes().is_empty() || programs.iter().any(|id| id.starts_with("com.apple.")));
        assert_eq!(app_name("com.example.not-installed"), None);
    }

    #[test]
    fn a_second_tandem_is_known_by_its_program() {
        let own = std::env::current_exe().unwrap();
        assert!(is_tandem(&Path::new("/Applications/Second.app/Contents/MacOS").join(own.file_name().unwrap())));
        assert!(!is_tandem(Path::new("/Applications/zoom.us.app/Contents/MacOS/zoom.us")));
    }
}
