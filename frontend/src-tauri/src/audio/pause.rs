//! A paused recording lets go of the microphone and of the sound of the computer. So the orange dot of macOS goes, nothing
//! works for sound that nobody wants, and the Mac may go to sleep. macOS only: elsewhere the devices go on, and what they
//! send is thrown away.
//!
//! After the pause both are opened anew, as at the start of a recording. In a long pause the Mac may have slept, somebody
//! may have taken the headphones, or their sample rate has changed. A stream from before would be silent then, or play at
//! the wrong speed.

use anyhow::Result;
use log::{info, warn};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::MutexGuard;
use tokio::task::JoinHandle;

use super::devices::AudioDevice;
use super::recording_manager::RecordingManager;
use super::recording_state::{DeviceType, RecordingState};
use super::stream::AudioStream;

/// A headset can take seconds until it is there. Whoever takes longer counts as lost for now, and the other side does not
/// wait for it any more.
const LIMIT: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 5000 });
/// So often a device is asked. Right after the Mac has slept it may need another moment.
const TRIES: usize = 2;
const BEFORE_RETRY: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 500 });
/// Until a lost device is looked for again. Each time that it is not there this doubles, up to `RARELY`: cpal leaves a bit
/// of memory behind for each microphone that does not start.
const AGAIN: Duration = Duration::from_millis(if cfg!(test) { 30 } else { 2000 });
const RARELY: Duration = Duration::from_millis(if cfg!(test) { 60 } else { 60_000 });

static CHANGING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Whoever opens or closes a device of a recording that runs holds this. The end of a pause must not open a microphone
/// next to the one that just replaces a lost one. Nobody may wait for it with the lock of the recording.
pub async fn changing() -> MutexGuard<'static, ()> {
    CHANGING.lock().await
}

/// Opens or closes a device on a thread of its own: one that is about to go can block that for minutes. If nobody waits for
/// it any more and it opens after all, its stream is dropped, which turns it off again.
pub fn aside<T: Send + 'static>(work: impl Future<Output = Result<T>> + Send + 'static) -> JoinHandle<Result<T>> {
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || runtime.block_on(work))
}

pub async fn within<T: Send + 'static>(work: impl Future<Output = Result<T>> + Send + 'static) -> Result<T> {
    tokio::time::timeout(LIMIT, aside(work)).await??
}

/// Waits only as long as the recording runs. In a pause everything has to be off at once. If a device opens after that, its
/// stream is dropped too.
pub async fn unless_paused<T>(session: &RecordingState, work: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::select! {
        // A device that is open already is stopped as usual
        biased;
        done = work => done,
        _ = session.rests() => Err(anyhow::anyhow!("The recording does not run any more")),
    }
}

/// Makes the devices follow the recording. Call it after each press of the button. A device that does not open is tried
/// again until the next press: it is still there, so the device monitor does not miss it, and nobody else would look after
/// it. `on_lost` hears each time of those that did not open, and whether it is the first time. It can find another
/// microphone.
pub async fn keep_following<F: Future<Output = Result<AudioStream>> + Send + 'static, L: Future<Output = ()>>(
    recording: &Mutex<Option<RecordingManager>>,
    session: &Arc<RecordingState>,
    open: impl Fn(Arc<AudioDevice>, Arc<RecordingState>, DeviceType) -> F,
    on_lost: impl Fn(DeviceType, Arc<AudioDevice>, bool) -> L,
) {
    let mut late = Late::default();
    let mut wait = AGAIN;
    let mut is_first = true;
    loop {
        for (role, device) in follow(recording, session, &open, &mut late).await {
            on_lost(role, device, is_first).await;
        }
        is_first = false;
        let missing = of(recording, session, |manager| manager.missing_streams()).unwrap_or_default();
        if missing.is_empty() {
            return;
        }
        if !missing.iter().any(|(role, _)| *role == DeviceType::Microphone) {
            // Another one has taken its place
            late[place(&DeviceType::Microphone)] = None;
        }
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            // The end of a pause follows it anew
            _ = session.rests() => return,
        }
        // What opens late is on at once, and has to be taken soon
        wait = if late.iter().any(Option::is_some) { AGAIN } else { (wait * 2).min(RARELY) };
    }
}

/// The microphone and the system that need longer than `LIMIT`. They go on opening, and are not asked a second time.
type Late = [Option<JoinHandle<Result<AudioStream>>>; 2];

fn place(role: &DeviceType) -> usize {
    (*role == DeviceType::System) as usize
}

/// Closes the devices while the recording is paused, and opens them otherwise. The user can change it again meanwhile, and
/// the last wish counts. Returns the devices that do not open.
async fn follow<F: Future<Output = Result<AudioStream>> + Send + 'static>(
    recording: &Mutex<Option<RecordingManager>>,
    session: &Arc<RecordingState>,
    open: impl Fn(Arc<AudioDevice>, Arc<RecordingState>, DeviceType) -> F,
    late: &mut Late,
) -> Vec<(DeviceType, Arc<AudioDevice>)> {
    let _changing = changing().await;
    // Of the microphone and of the system
    let mut failures = [0; 2];
    loop {
        if session.is_paused() {
            failures = [0; 2];
            let streams = of(recording, session, |manager| manager.take_streams()).unwrap_or_default();
            if streams.is_empty() {
                return Vec::new();
            }
            for stream in streams {
                if let Err(e) = within(stream.stop()).await {
                    warn!("A device does not stop for the pause: {}", e);
                }
            }
            continue;
        }
        let Some(missing) = of(recording, session, |manager| manager.missing_streams()).filter(|_| session.is_recording()) else { return Vec::new() };
        // The microphone first, as at the start: a headset can change the sample rate of the sound that it plays
        let next = missing.iter().filter(|(role, _)| failures[place(role)] < TRIES).min_by_key(|(role, _)| failures[place(role)]);
        let Some((role, device)) = next.cloned() else { return missing };
        let failures = &mut failures[place(&role)];
        let late = &mut late[place(&role)];
        if *failures > 0 {
            tokio::time::sleep(BEFORE_RETRY).await;
            if session.is_paused() {
                continue;
            }
        }
        // One that is late has had its time already
        let limit = if late.is_some() { Duration::ZERO } else { LIMIT };
        let mut opening = late.take().unwrap_or_else(|| aside(open(device, session.clone(), role.clone())));
        let opened = tokio::select! {
            biased;
            opened = tokio::time::timeout(limit, &mut opening) => opened,
            // The other device must not stay on until this one is open
            _ = session.rests() => continue,
        };
        let Ok(opened) = opened else {
            warn!("The {:?} still opens after the pause", role);
            *late = Some(opening);
            *failures = TRIES;
            continue;
        };
        match opened.map_err(Into::into).and_then(|opened| opened) {
            Ok(stream) => {
                let mut stream = Some(stream);
                of(recording, session, |manager| stream.take().map(|stream| manager.set_stream(&role, stream)));
                if let Some(stream) = stream {
                    info!("The recording has ended before its device was open");
                    let _ = within(stream.stop()).await;
                    return Vec::new();
                }
            }
            Err(e) => {
                warn!("The {:?} does not open after the pause: {}", role, e);
                *failures += 1;
            }
        }
    }
}

/// `None` if this recording is over
fn of<T>(recording: &Mutex<Option<RecordingManager>>, session: &Arc<RecordingState>, work: impl FnOnce(&mut RecordingManager) -> T) -> Option<T> {
    let mut recording = recording.lock().unwrap();
    recording.as_mut().filter(|manager| Arc::ptr_eq(manager.get_state(), session)).map(work)
}

#[cfg(test)]
mod tests {
    use super::super::devices;
    use super::super::stream::made_up;
    use super::*;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use DeviceType::{Microphone, System};

    type Opening = Pin<Box<dyn Future<Output = Result<AudioStream>> + Send>>;

    /// The devices of the computer, and a recording that has both of them open
    struct Computer {
        /// Everybody who listens to a device has one of these
        microphone: Arc<()>,
        system: Arc<()>,
        opened: Mutex<Vec<DeviceType>>,
        recording: Mutex<Option<RecordingManager>>,
        session: Arc<RecordingState>,
    }

    impl Computer {
        fn records() -> Self {
            let manager = RecordingManager::new();
            let session = manager.get_state().clone();
            session.start_recording().unwrap();
            session.set_microphone_device(Arc::new(AudioDevice::new("headset".into(), devices::DeviceType::Input)));
            session.set_system_device(Arc::new(AudioDevice::new("headphones".into(), devices::DeviceType::Output)));
            let computer = Self { microphone: Arc::new(()), system: Arc::new(()), opened: Mutex::default(), recording: Mutex::new(Some(manager)), session };
            for role in [Microphone, System] {
                let stream = computer.stream(&role);
                computer.manager(|manager| manager.set_stream(&role, stream));
            }
            computer
        }

        fn manager<T>(&self, work: impl FnOnce(&mut RecordingManager) -> T) -> T {
            work(self.recording.lock().unwrap().as_mut().unwrap())
        }

        fn stream(&self, role: &DeviceType) -> AudioStream {
            let device = Arc::new(AudioDevice::new("made up".into(), devices::DeviceType::Input));
            let (on, sample) = if *role == Microphone { (&self.microphone, 0.1) } else { (&self.system, 0.5) };
            made_up::stream(device, self.session.clone(), role.clone(), sample, on.clone())
        }

        /// `false` if the user has pressed the button too late
        fn pause(&self) -> bool {
            self.recording.lock().unwrap().as_ref().is_some_and(|manager| manager.pause_recording().is_ok())
        }

        fn resume(&self) -> bool {
            self.recording.lock().unwrap().as_ref().is_some_and(|manager| manager.resume_recording().is_ok())
        }

        /// The devices open at once
        async fn follow(&self) -> Vec<DeviceType> {
            self.follow_with(|role| Box::pin(std::future::ready(Ok(self.stream(&role))))).await
        }

        async fn follow_with(&self, open: impl Fn(DeviceType) -> Opening) -> Vec<DeviceType> {
            let lost = follow(&self.recording, &self.session, |_, _, role| {
                self.opened.lock().unwrap().push(role.clone());
                open(role)
            }, &mut Late::default()).await;
            lost.into_iter().map(|(role, _)| role).collect()
        }

        /// Until nothing is missing or the button is pressed. Returns what was lost, and whether for the first time.
        async fn keep_following(&self, open: impl Fn(DeviceType) -> Opening, on_lost: impl Fn()) -> Vec<(DeviceType, bool)> {
            let lost = Mutex::new(Vec::new());
            keep_following(&self.recording, &self.session, |_, _, role| {
                self.opened.lock().unwrap().push(role.clone());
                open(role)
            }, |role, _, is_first| {
                lost.lock().unwrap().push((role, is_first));
                on_lost();
                std::future::ready(())
            }).await;
            lost.into_inner().unwrap()
        }

        /// The microphone needs so long. On the thread that asks, as with cpal.
        fn slow_microphone(&self, time: Duration, is_there: Arc<AtomicBool>) -> impl Fn(DeviceType) -> Opening + '_ {
            move |role| {
                if role == System {
                    return Box::pin(std::future::ready(Ok(self.stream(&role))));
                }
                let (state, on, is_there) = (self.session.clone(), self.microphone.clone(), is_there.clone());
                Box::pin(async move {
                    std::thread::sleep(time);
                    is_there.store(true, SeqCst);
                    let device = Arc::new(AudioDevice::new("made up".into(), devices::DeviceType::Input));
                    Ok(made_up::stream(device, state, role, 0.1, on))
                })
            }
        }

        /// How many listen to the microphone and to the system
        async fn waits_for(&self, listeners: (usize, usize)) {
            let now = || (Arc::strong_count(&self.microphone) - 1, Arc::strong_count(&self.system) - 1);
            made_up::wait_until(&format!("{listeners:?} listen"), || now() == listeners).await;
        }

        fn opened(&self) -> Vec<DeviceType> {
            std::mem::take(&mut self.opened.lock().unwrap())
        }
    }

    #[tokio::test]
    async fn the_devices_are_off_during_a_pause() {
        let computer = Computer::records();
        for _ in 0..2 {
            assert!(computer.pause());
            assert!(computer.follow().await.is_empty());
            computer.waits_for((0, 0)).await;
            assert!(computer.resume());
            assert!(computer.follow().await.is_empty());
            computer.waits_for((1, 1)).await;
            // The microphone first: a headset can change the sample rate of what it plays
            assert_eq!(computer.opened(), [Microphone, System]);
        }
        assert_eq!(computer.manager(|manager| manager.active_stream_count()), 2);
    }

    #[tokio::test]
    async fn the_last_press_of_the_button_counts() {
        let computer = Computer::records();
        // The devices have not even noticed the pause
        assert!(computer.pause() && computer.resume());
        computer.follow().await;
        assert!(computer.opened().is_empty());
        computer.waits_for((1, 1)).await;
        // Paused again while the microphone opens
        assert!(computer.pause());
        computer.follow().await;
        assert!(computer.resume());
        let lost = computer.follow_with(|role| {
            computer.pause();
            Box::pin(std::future::ready(Ok(computer.stream(&role))))
        }).await;
        assert!(lost.is_empty());
        assert_eq!(computer.opened(), [Microphone]);
        computer.waits_for((0, 0)).await;
        // Several presses at once, and each one is followed
        let press = |is_on: bool| {
            let computer = &computer;
            async move {
                if is_on { computer.resume() } else { computer.pause() };
                computer.follow().await
            }
        };
        tokio::join!(press(true), press(false), press(true), press(false), press(true));
        computer.waits_for((1, 1)).await;
        assert!(computer.session.is_active());
    }

    #[tokio::test]
    async fn a_stop_leaves_nothing_on() {
        // During the pause
        let computer = Computer::records();
        computer.pause();
        computer.follow().await;
        let mut manager = computer.recording.lock().unwrap().take().unwrap();
        manager.stop_streams_and_force_flush().await.unwrap();
        assert!(!computer.resume());
        assert!(computer.follow().await.is_empty() && computer.opened().is_empty());

        // While the devices open after it
        let computer = Computer::records();
        computer.pause();
        computer.follow().await;
        computer.resume();
        let lost = computer.follow_with(|role| {
            let mut manager = computer.recording.lock().unwrap().take().unwrap();
            let stream = computer.stream(&role);
            Box::pin(async move {
                manager.stop_streams_and_force_flush().await?;
                Ok(stream)
            })
        }).await;
        assert!(lost.is_empty());
        assert_eq!(computer.opened(), [Microphone]);
        computer.waits_for((0, 0)).await;
    }

    #[tokio::test]
    async fn a_lost_microphone_does_not_take_the_others_with_it() {
        let computer = Computer::records();
        computer.pause();
        computer.follow().await;
        computer.resume();
        // It is not there any more
        let open = |role: DeviceType| -> Opening {
            let stream = (role == System).then(|| computer.stream(&role));
            Box::pin(async move { stream.ok_or_else(|| anyhow::anyhow!("Device not found")) })
        };
        assert_eq!(computer.follow_with(open).await, [Microphone]);
        assert_eq!(computer.opened(), [Microphone, System, Microphone]);
        computer.waits_for((0, 1)).await;

        // Only the first try fails, as it can right after the Mac has slept
        let tries = std::sync::atomic::AtomicUsize::new(0);
        let open = |role: DeviceType| -> Opening {
            let is_first = tries.fetch_add(1, SeqCst) == 0;
            let stream = computer.stream(&role);
            Box::pin(async move { if is_first { anyhow::bail!("Not yet") } else { Ok(stream) } })
        };
        assert!(computer.follow_with(open).await.is_empty());
        computer.waits_for((1, 1)).await;
    }

    #[tokio::test]
    async fn nobody_waits_for_a_device_that_hangs() {
        let computer = Computer::records();
        computer.pause();
        computer.follow().await;
        computer.resume();
        let asked = Mutex::new(Vec::new());
        let open = |role: DeviceType| -> Opening {
            asked.lock().unwrap().push(std::time::Instant::now());
            let stream = computer.stream(&role);
            // As cpal does, on the thread that asks
            Box::pin(async move {
                if role == Microphone {
                    std::thread::sleep(LIMIT * 3);
                }
                Ok(stream)
            })
        };
        assert_eq!(computer.follow_with(open).await, [Microphone]);
        // It is not asked a second time
        assert_eq!(computer.opened(), [Microphone, System]);
        let asked = asked.into_inner().unwrap();
        let waited = asked[1] - asked[0];
        assert!(waited < LIMIT * 2, "{waited:?}");
        // When it opens after all, nobody wants it any more
        computer.waits_for((0, 1)).await;
        assert_eq!(computer.manager(|manager| manager.missing_streams().len()), 1);
    }

    #[tokio::test]
    async fn a_slow_microphone_is_taken_when_it_is_there() {
        let computer = Computer::records();
        computer.pause();
        computer.follow().await;
        computer.resume();
        let is_there = Arc::new(AtomicBool::new(false));
        let lost = computer.keep_following(computer.slow_microphone(LIMIT * 2, is_there.clone()), || {
            // The others are recorded meanwhile
            assert_eq!(computer.manager(|manager| manager.missing_streams().len()), 1);
        }).await;
        assert_eq!(lost.first(), Some(&(Microphone, true)));
        assert!(lost[1..].iter().all(|lost| *lost == (Microphone, false)));
        // It was asked only once
        assert_eq!(computer.opened(), [Microphone, System]);
        assert_eq!(computer.manager(|manager| manager.active_stream_count()), 2);
        computer.waits_for((1, 1)).await;
    }

    #[tokio::test]
    async fn a_microphone_that_does_not_start_is_tried_again() {
        let computer = Computer::records();
        computer.pause();
        computer.follow().await;
        computer.resume();
        let failures = std::sync::atomic::AtomicUsize::new(0);
        let open = |role: DeviceType| -> Opening {
            // Right after the Mac has slept
            let is_ready = role == System || failures.fetch_add(1, SeqCst) == TRIES * 2;
            let stream = is_ready.then(|| computer.stream(&role));
            Box::pin(async move { stream.ok_or_else(|| anyhow::anyhow!("Not yet")) })
        };
        assert_eq!(computer.keep_following(open, || ()).await, [(Microphone, true), (Microphone, false)]);
        computer.waits_for((1, 1)).await;
        assert_eq!(computer.manager(|manager| manager.active_stream_count()), 2);
    }

    #[tokio::test]
    async fn a_microphone_that_comes_too_late_is_turned_off() {
        // The recording has another one, or is paused
        for has_another in [true, false] {
            let computer = Computer::records();
            computer.pause();
            computer.follow().await;
            computer.resume();
            let is_there = Arc::new(AtomicBool::new(false));
            let lost = computer.keep_following(computer.slow_microphone(LIMIT * 2, is_there.clone()), || {
                if has_another {
                    let next = computer.stream(&Microphone);
                    let device = Arc::new(AudioDevice::new("of the computer".into(), devices::DeviceType::Input));
                    computer.manager(|manager| manager.set_mic_stream_after_swap(next, device, None));
                } else {
                    computer.pause();
                }
            }).await;
            assert_eq!(lost, [(Microphone, true)]);
            assert!(!is_there.load(SeqCst));
            if !has_another {
                computer.follow().await;
            }
            made_up::wait_until("it opens", || is_there.load(SeqCst)).await;
            computer.waits_for(if has_another { (1, 1) } else { (0, 0) }).await;
        }
    }

    /// Otherwise both would be heard, one after the other in small pieces
    #[tokio::test]
    async fn a_late_microphone_is_not_heard_next_to_another_one() {
        let computer = Computer::records();
        computer.pause();
        computer.follow().await;
        computer.resume();
        let is_there = Arc::new(AtomicBool::new(false));
        let slow = computer.slow_microphone(LIMIT * 2, is_there.clone());
        // The system is still missing, so that nobody is done
        let open = |role: DeviceType| -> Opening {
            if role == System { Box::pin(std::future::ready(Err(anyhow::anyhow!("Not yet")))) } else { slow(role) }
        };
        let follow = computer.keep_following(open, || {
            if computer.manager(|manager| manager.missing_streams().len()) == 2 {
                let next = computer.stream(&Microphone);
                computer.manager(|manager| manager.set_stream(&Microphone, next));
            }
        });
        let look = async {
            made_up::wait_until("it opens", || is_there.load(SeqCst)).await;
            computer.waits_for((1, 0)).await;
            computer.pause();
        };
        tokio::join!(follow, look);
    }

    #[tokio::test]
    async fn a_pause_does_not_wait_for_a_device_that_opens() {
        let computer = Computer::records();
        computer.pause();
        computer.follow().await;
        computer.resume();
        let is_late = Arc::new(AtomicBool::new(false));
        let open = |role: DeviceType| -> Opening {
            if role == Microphone {
                return Box::pin(std::future::ready(Ok(computer.stream(&role))));
            }
            let (state, on, is_late) = (computer.session.clone(), computer.system.clone(), is_late.clone());
            Box::pin(async move {
                std::thread::sleep(LIMIT * 4 / 5);
                is_late.store(true, SeqCst);
                let device = Arc::new(AudioDevice::new("made up".into(), devices::DeviceType::Input));
                Ok(made_up::stream(device, state, role, 0.5, on))
            })
        };
        let pause = async {
            computer.waits_for((1, 1)).await;
            computer.pause();
        };
        let (lost, _) = tokio::join!(computer.follow_with(open), pause);
        assert!(lost.is_empty() && computer.opened() == [Microphone, System]);
        // The one that opens has only what it needs for that
        computer.waits_for((0, 1)).await;
        assert!(!is_late.load(SeqCst));
        // It comes after all, and is turned off
        computer.waits_for((0, 0)).await;
        assert!(is_late.load(SeqCst));
    }

    #[tokio::test]
    async fn a_pause_waits_until_a_microphone_is_changed() {
        let computer = Computer::records();
        let changing = changing().await;
        computer.pause();
        let follow = computer.follow();
        tokio::pin!(follow);
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut follow).await.is_err());
        // The new microphone of the change. The pause turns it off, and the end of the pause opens it again.
        let next = computer.stream(&Microphone);
        computer.manager(|manager| {
            manager.set_mic_stream_after_swap(next, Arc::new(AudioDevice::new("of the computer".into(), devices::DeviceType::Input)), None)
        });
        drop(changing);
        follow.await;
        computer.waits_for((0, 0)).await;
        computer.resume();
        let missing = computer.manager(|manager| manager.missing_streams());
        assert_eq!(missing.iter().map(|(_, device)| device.name.as_str()).collect::<Vec<_>>(), ["of the computer", "headphones"]);
    }

    /// Through the pipeline, as it is saved
    #[tokio::test]
    async fn both_sides_stay_next_to_each_other_after_a_pause() {
        use super::super::device_detection::InputDeviceKind::Unknown;
        use super::super::pipeline::AudioPipelineManager;
        let computer = Computer::records();
        let (phrases, _phrases) = tokio::sync::mpsc::unbounded_channel();
        let (recorded, mut chunks) = tokio::sync::mpsc::unbounded_channel();
        let mut pipeline = AudioPipelineManager::new();
        pipeline.start(computer.session.clone(), phrases, 0, 48000, Some(recorded), String::new(), Unknown, String::new(), Unknown).unwrap();
        let time = || computer.session.get_active_recording_duration().unwrap();
        let begun = time();
        tokio::time::sleep(Duration::from_millis(300)).await;
        computer.pause();
        computer.follow().await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        computer.resume();
        // Each of them takes its time, one after the other
        let open = |role: DeviceType| -> Opening {
            let state = computer.session.clone();
            let (on, sample) = if role == Microphone { (computer.microphone.clone(), 0.2) } else { (computer.system.clone(), 0.7) };
            Box::pin(async move {
                tokio::time::sleep(Duration::from_millis(150)).await;
                let device = Arc::new(AudioDevice::new("made up".into(), devices::DeviceType::Input));
                Ok(made_up::stream(device, state, role, sample, on))
            })
        };
        assert!(computer.follow_with(open).await.is_empty());
        tokio::time::sleep(Duration::from_millis(500)).await;
        let mut manager = computer.recording.lock().unwrap().take().unwrap();
        let seconds = time() - begun;
        manager.stop_streams_and_force_flush().await.unwrap();
        pipeline.force_flush_and_stop().await.unwrap();

        let mut pairs = Vec::new();
        while let Ok(chunk) = chunks.try_recv() {
            pairs.extend(chunk.apart.unwrap());
        }
        let system: Vec<f32> = pairs.iter().skip(1).step_by(2).copied().collect();
        let microphone: Vec<f32> = pairs.iter().step_by(2).copied().collect();
        // Of the pause nothing is there, only that the system came later than the microphone
        let last_before = system.iter().rposition(|sample| *sample == 0.5).unwrap();
        let first_after = system.iter().position(|sample| *sample == 0.7).unwrap();
        let between = (first_after - last_before) as f64 / 48000.0;
        assert!((0.12..0.25).contains(&between), "{between} s of {seconds} s");
        assert!(microphone[last_before + 4800..first_after].iter().all(|sample| *sample != 0.0));
        // The time that is shown is that of the file
        let saved = microphone.len() as f64 / 48000.0;
        assert!((seconds - saved).abs() < 0.1, "{seconds} s and {saved} s");
    }

    #[tokio::test]
    async fn a_microphone_goes_on_as_loud_as_before() {
        let computer = Computer::records();
        computer.pause();
        computer.follow().await;
        assert!(computer.session.take_loudness("another").is_none());
        let stream = computer.stream(&Microphone);
        drop(stream);
        assert!(computer.session.take_loudness("made up").is_some());
    }

    #[tokio::test]
    async fn devices_that_go_later_do_not_end_the_recording() {
        use super::super::pipeline::AudioCapture;
        let computer = Computer::records();
        let device = Arc::new(AudioDevice::new("headset".into(), devices::DeviceType::Input));
        let error = || cpal::StreamError::DeviceNotAvailable;
        // cpal tells it for every stream that the device has ever had, one for each pause
        for _ in 0..20 {
            let capture = AudioCapture::new(device.clone(), computer.session.clone(), 48000, 1, Microphone, None);
            capture.close();
            capture.handle_stream_error(error());
        }
        assert_eq!(computer.session.get_error_count(), 0);
        AudioCapture::new(device, computer.session.clone(), 48000, 1, Microphone, None).handle_stream_error(error());
        assert_eq!(computer.session.get_error_count(), 1);
        assert!(computer.session.is_recording());
    }
}
