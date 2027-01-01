// Audio device monitoring for disconnect/reconnect detection
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use anyhow::Result;
use log::{debug, info, warn, error};

#[cfg(target_os = "macos")]
use cidre::{core_audio as ca, os};

use super::devices::AudioDevice;

/// While a device is missing, and where the system does not tell about changes
const FAST: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 2000 });
/// Where it tells, only in case that it does not
const SLOW: Duration = Duration::from_millis(if cfg!(test) { 1000 } else { 30_000 });

/// How long until the next look at the devices. The looks at a missing one are counted, so they have to be fast.
fn pace(is_told: bool, is_missing: bool) -> Duration {
    if is_told && !is_missing { SLOW } else { FAST }
}

/// The devices that are there now
async fn look() -> Result<Vec<AudioDevice>> {
    // Only the names are compared
    #[cfg(target_os = "macos")]
    return Ok(super::devices::discovery::audio_device_names()?.into_iter().map(|name| AudioDevice::new(name, super::devices::DeviceType::Output)).collect());
    #[cfg(not(target_os = "macos"))]
    super::devices::list_audio_devices().await
}

/// Device monitoring events
#[derive(Debug, Clone)]
pub enum DeviceEvent {
    /// A device that was in use has disconnected
    DeviceDisconnected {
        device_name: String,
        device_type: DeviceMonitorType,
    },
    /// A previously disconnected device has reconnected
    DeviceReconnected {
        device_name: String,
        device_type: DeviceMonitorType,
    },
    /// Device list has changed (new device added or removed)
    DeviceListChanged,
}

/// Type of device being monitored
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceMonitorType {
    Microphone,
    SystemAudio,
}

/// Monitor state for a single device
#[derive(Debug, Clone)]
struct MonitoredDevice {
    name: String,
    device_type: DeviceMonitorType,
    consecutive_missing: u32,
    is_bluetooth: bool,
}

impl MonitoredDevice {
    fn new(name: String, device_type: DeviceMonitorType) -> Self {
        // Heuristic: check if device name contains bluetooth-related keywords
        let is_bluetooth = name.to_lowercase().contains("airpods")
            || name.to_lowercase().contains("bluetooth")
            || name.to_lowercase().contains("bluez")
            || name.to_lowercase().contains("wireless");

        Self {
            name,
            device_type,
            consecutive_missing: 0,
            is_bluetooth,
        }
    }

    /// Get appropriate disconnect threshold based on device type
    fn disconnect_threshold(&self) -> u32 {
        // Bluetooth devices get more grace period (they can briefly disconnect)
        if self.is_bluetooth {
            3 // 3 polling cycles (6-15 seconds)
        } else {
            2 // 2 polling cycles (4-10 seconds)
        }
    }

    /// Get appropriate reconnect check interval
    #[allow(dead_code)]
    fn reconnect_interval(&self) -> Duration {
        if self.is_bluetooth {
            Duration::from_secs(5) // Check every 5s for Bluetooth
        } else {
            Duration::from_secs(3) // Check every 3s for wired devices
        }
    }
}

//---------- Core Audio callback-driven device detection (macOS)----------

/// Callback data shared between the Core Audio listener and the monitor loop.
#[cfg(target_os = "macos")]
struct ListenerCallbackData {
    /// Wakes the monitor loop for immediate device check
    notify: Arc<tokio::sync::Notify>,
}

/// RAII guard that unregisters the Core Audio property listener on drop.
#[cfg(target_os = "macos")]
struct DeviceChangeListenerGuard {
    data_ptr: *mut ListenerCallbackData,
}

// SAFETY: data_ptr points to a Box<ListenerCallbackData> whose fields are Send + Sync.
// The pointer is created in register_device_change_listeners() and only
// used for cleanup in Drop — always on the same tokio task.
#[cfg(target_os = "macos")]
unsafe impl Send for DeviceChangeListenerGuard {}

#[cfg(target_os = "macos")]
impl Drop for DeviceChangeListenerGuard {
    fn drop(&mut self) {
        let ptr = self.data_ptr as *mut ();
        let _ = ca::System::OBJ.remove_prop_listener(
            &ca::PropSelector::HW_DEVICES.global_addr(),
            device_list_changed_callback,
            ptr,
        );
        // Deliberately leak the Box'd callback data (~100 bytes) instead of freeing it.
        // AudioObjectRemovePropertyListener does not fence in-flight callbacks: a
        // callback already dispatched on Core Audio's internal queue can still
        // dereference this pointer after removal returns, so freeing here would be a
        // use-after-free. The leak is bounded — one allocation per recording session,
        // reclaimed at app exit. Same tradeoff as the Core Audio listeners in
        // system_detector.rs.
        // unsafe { let _ = Box::from_raw(self.data_ptr); }
        info!("Core Audio device change listener removed (1 listener, callback data intentionally leaked)");
    }
}

/// Core Audio callback: hardware device list changed (add/remove).
#[cfg(target_os = "macos")]
extern "C-unwind" fn device_list_changed_callback(
    _obj_id: ca::Obj,
    _number_addresses: u32,
    _addresses: *const ca::PropAddr,
    client_data: *mut (),
) -> os::Status {
    let data = unsafe { &*(client_data as *const ListenerCallbackData) };
    data.notify.notify_one();
    debug!("Core Audio device list changed — waking monitor loop");
    os::Status::NO_ERR
}

/// Register the Core Audio property listener for device list changes.
/// Returns an RAII guard that unregisters the listener on drop.
#[cfg(target_os = "macos")]
fn register_device_change_listeners(
    notify: Arc<tokio::sync::Notify>,
) -> Option<DeviceChangeListenerGuard> {
    let data_ptr = Box::into_raw(Box::new(ListenerCallbackData { notify }));
    let ptr = data_ptr as *mut ();

    // Register HW_DEVICES listener (required — bail if fails)
    match ca::System::OBJ.add_prop_listener(
        &ca::PropSelector::HW_DEVICES.global_addr(),
        device_list_changed_callback,
        ptr,
    ) {
        Ok(()) => info!("Registered Core Audio HW_DEVICES listener"),
        Err(e) => {
            error!("Failed to register HW_DEVICES listener: {:?}", e);
            unsafe { let _ = Box::from_raw(data_ptr); }
            return None;
        }
    }

    Some(DeviceChangeListenerGuard { data_ptr })
}

/// Audio device monitor that detects disconnects and reconnects
pub struct AudioDeviceMonitor {
    monitor_handle: Option<JoinHandle<()>>,
    event_sender: mpsc::UnboundedSender<DeviceEvent>,
    stop_signal: Arc<tokio::sync::Notify>,
    /// Wakes the monitor loop instantly when Core Audio reports a device
    /// change (macOS); never signaled on other platforms.
    device_change_notify: Arc<tokio::sync::Notify>,
    /// Mailbox for hot-swap device updates. When a mic hot-swap completes,
    /// the new device names are written here. The monitor loop reads it on
    /// its next poll cycle and updates its tracked device list.
    /// Format: (new_mic_name, optional_new_system_name)
    device_update_mailbox: Arc<std::sync::Mutex<Option<(String, Option<String>)>>>,
    is_resting: Arc<AtomicBool>,
}

impl AudioDeviceMonitor {
    /// Create a new device monitor
    pub fn new() -> (Self, mpsc::UnboundedReceiver<DeviceEvent>) {
        let (event_sender, event_receiver) = mpsc::unbounded_channel();
        let stop_signal = Arc::new(tokio::sync::Notify::new());
        let device_change_notify = Arc::new(tokio::sync::Notify::new());

        (
            Self {
                monitor_handle: None,
                event_sender,
                stop_signal,
                device_change_notify,
                device_update_mailbox: Arc::new(std::sync::Mutex::new(None)),
                is_resting: Arc::default(),
            },
            event_receiver,
        )
    }

    /// Notify the monitor that the mic has been hot-swapped to a new device.
    /// Optionally also update the system audio tracked name (since BT devices
    /// like AirPods are often both mic AND speaker — when they disconnect,
    /// both entries go stale). The monitor loop picks this up on its next
    /// poll cycle.
    pub fn notify_mic_swapped(&self, new_mic_name: String, new_system_name: Option<String>) {
        if let Ok(mut mailbox) = self.device_update_mailbox.lock() {
            #[cfg(not(target_os = "linux"))]
            { *mailbox = Some((new_mic_name, new_system_name)); }
            #[cfg(target_os = "linux")]
            {
                let pending = mailbox.get_or_insert_with(|| (String::new(), None));
                if !new_mic_name.is_empty() { pending.0 = new_mic_name; }
                if new_system_name.is_some() { pending.1 = new_system_name; }
            }
        }
        // The next look can be far away
        #[cfg(target_os = "macos")]
        self.device_change_notify.notify_one();
    }

    /// In a pause no device is open, so none can be lost. After it all of them are looked at at once.
    #[cfg(target_os = "macos")]
    pub fn rest(&self, is_resting: bool) {
        self.is_resting.store(is_resting, Ordering::SeqCst);
        self.device_change_notify.notify_one();
    }

    /// Start monitoring specified devices
    pub fn start_monitoring(
        &mut self,
        microphone: Option<Arc<AudioDevice>>,
        system_audio: Option<Arc<AudioDevice>>,
    ) -> Result<()> {
        if self.monitor_handle.is_some() {
            warn!("Device monitor already running");
            return Ok(());
        }

        let mut monitored_devices = Vec::new();

        if let Some(mic) = microphone {
            monitored_devices.push(MonitoredDevice::new(
                mic.name.clone(),
                DeviceMonitorType::Microphone,
            ));
            info!("🔍 Monitoring microphone: '{}' (Bluetooth: {})",
                  mic.name, monitored_devices.last().unwrap().is_bluetooth);
        }

        if let Some(sys) = system_audio {
            monitored_devices.push(MonitoredDevice::new(
                sys.name.clone(),
                DeviceMonitorType::SystemAudio,
            ));
            info!("🔍 Monitoring system audio: '{}' (Bluetooth: {})",
                  sys.name, monitored_devices.last().unwrap().is_bluetooth);
        }

        if monitored_devices.is_empty() {
            return Err(anyhow::anyhow!("No devices to monitor"));
        }

        let event_sender = self.event_sender.clone();
        let stop_signal = self.stop_signal.clone();
        let device_change_notify = self.device_change_notify.clone();
        let device_update_mailbox = self.device_update_mailbox.clone();
        let is_resting = self.is_resting.clone();

        let handle = tokio::spawn(async move {
            #[cfg(target_os = "macos")]
            let listener = register_device_change_listeners(device_change_notify.clone());
            #[cfg(target_os = "macos")]
            let is_told = listener.is_some();
            #[cfg(not(target_os = "macos"))]
            let is_told = false;
            Self::monitor_loop(monitored_devices, event_sender, stop_signal, device_change_notify, device_update_mailbox, is_resting, is_told, look).await;
        });

        self.monitor_handle = Some(handle);
        info!("✅ Device monitor started");
        Ok(())
    }

    /// Stop monitoring
    pub async fn stop_monitoring(&mut self) {
        info!("Stopping device monitor");
        self.stop_signal.notify_one();

        if let Some(handle) = self.monitor_handle.take() {
            let _ = handle.await;
        }

        info!("Device monitor stopped");
    }

    /// Main monitoring loop
    async fn monitor_loop<F: std::future::Future<Output = Result<Vec<AudioDevice>>>>(
        mut monitored_devices: Vec<MonitoredDevice>,
        event_sender: mpsc::UnboundedSender<DeviceEvent>,
        stop_signal: Arc<tokio::sync::Notify>,
        device_change_notify: Arc<tokio::sync::Notify>,
        device_update_mailbox: Arc<std::sync::Mutex<Option<(String, Option<String>)>>>,
        is_resting: Arc<AtomicBool>,
        is_told: bool,
        look: impl Fn() -> F,
    ) {
        let mut last_device_list = Vec::new();
        // Something may have gone before anybody told about changes
        let mut next_look = FAST;

        loop {
            // Check for stop signal with timeout
            tokio::select! {
                _ = stop_signal.notified() => {
                    info!("Device monitor received stop signal");
                    break;
                }
                _ = device_change_notify.notified() => {
                    debug!("Device monitor woken by Core Audio callback — checking devices immediately");
                    // Fall through to poll/diff below
                }
                _ = tokio::time::sleep(next_look), if !is_resting.load(Ordering::SeqCst) => {
                    // Continue with monitoring check
                }
            }
            if is_resting.load(Ordering::SeqCst) {
                monitored_devices.iter_mut().for_each(|device| device.consecutive_missing = 0);
                continue;
            }

            // Get current device list
            let current_devices = match look().await {
                Ok(devices) => devices,
                Err(e) => {
                    error!("Failed to list audio devices: {}", e);
                    next_look = FAST;
                    continue;
                }
            };

            // Check for hot-swap device update from the mailbox.
            // If a hot-swap completed since our last cycle, update our tracked
            // devices so we stop polling for the dead ones and start watching
            // the fallback devices instead. Rebuilding via MonitoredDevice::new
            // re-derives is_bluetooth from the new name and resets
            // consecutive_missing.
            if let Ok(mut mailbox) = device_update_mailbox.lock() {
                if let Some((new_mic_name, new_system_name)) = mailbox.take() {
                    #[cfg(target_os = "linux")]
                    {
                        if !new_mic_name.is_empty() && !monitored_devices.iter().any(|d| d.device_type == DeviceMonitorType::Microphone) {
                            monitored_devices.push(MonitoredDevice::new(new_mic_name.clone(), DeviceMonitorType::Microphone));
                        }
                        if let Some(name) = &new_system_name {
                            if !monitored_devices.iter().any(|d| d.device_type == DeviceMonitorType::SystemAudio) {
                                monitored_devices.push(MonitoredDevice::new(name.clone(), DeviceMonitorType::SystemAudio));
                            }
                        }
                    }
                    for dev in &mut monitored_devices {
                        match dev.device_type {
                            DeviceMonitorType::Microphone => {
                                #[cfg(target_os = "linux")]
                                if new_mic_name.is_empty() { continue; }
                                info!("[DEVICE_MONITOR] Updated tracked mic: '{}' → '{}' (hot-swap)", dev.name, new_mic_name);
                                *dev = MonitoredDevice::new(new_mic_name.clone(), dev.device_type.clone());
                            }
                            DeviceMonitorType::SystemAudio => {
                                if let Some(ref sys_name) = new_system_name {
                                    info!("[DEVICE_MONITOR] Updated tracked system audio: '{}' → '{}' (hot-swap)", dev.name, sys_name);
                                    *dev = MonitoredDevice::new(sys_name.clone(), dev.device_type.clone());
                                }
                            }
                        }
                    }
                }
            }

            // Check if device list changed
            if current_devices.len() != last_device_list.len() {
                debug!("Device list changed: {} -> {} devices",
                       last_device_list.len(), current_devices.len());
                let _ = event_sender.send(DeviceEvent::DeviceListChanged);
            }
            last_device_list = current_devices.clone();

            // Check each monitored device
            for monitored in &mut monitored_devices {
                let device_found = current_devices.iter().any(|d| {
                    #[cfg(target_os = "linux")]
                    { d.name == monitored.name && d.device_type == match monitored.device_type {
                        DeviceMonitorType::Microphone => super::devices::DeviceType::Input,
                        DeviceMonitorType::SystemAudio => super::devices::DeviceType::Output,
                    } }
                    #[cfg(not(target_os = "linux"))]
                    { d.name == monitored.name }
                });

                if device_found {
                    // Device is present
                    if monitored.consecutive_missing > 0 {
                        // Device has reconnected!
                        info!("✅ Device '{}' reconnected after {} missing checks",
                              monitored.name, monitored.consecutive_missing);

                        let _ = event_sender.send(DeviceEvent::DeviceReconnected {
                            device_name: monitored.name.clone(),
                            device_type: monitored.device_type.clone(),
                        });

                        monitored.consecutive_missing = 0;
                    }
                } else {
                    // Device is missing
                    monitored.consecutive_missing += 1;

                    debug!("⚠️ Device '{}' missing for {} checks (threshold: {})",
                          monitored.name, monitored.consecutive_missing,
                          monitored.disconnect_threshold());

                    // Re-fire every `threshold` cycles while the device is still missing. A
                    // successful hot-swap retargets us via the mailbox (resets the counter); a
                    // FAILED swap leaves the dead device tracked, so this re-fire is what retries
                    // it. Total attempts are bounded in trigger_mic_fallback_to_default. (P1 #2)
                    if monitored.consecutive_missing % monitored.disconnect_threshold() == 0 {
                        warn!("❌ Device '{}' ({:?}) disconnected!",
                              monitored.name, monitored.device_type);

                        let _ = event_sender.send(DeviceEvent::DeviceDisconnected {
                            device_name: monitored.name.clone(),
                            device_type: monitored.device_type.clone(),
                        });
                    }
                }
            }

            next_look = pace(is_told, monitored_devices.iter().any(|d| d.consecutive_missing > 0));
        }
    }
}

impl Default for AudioDeviceMonitor {
    fn default() -> Self {
        Self::new().0
    }
}

impl Drop for AudioDeviceMonitor {
    fn drop(&mut self) {
        // Signal stop
        self.stop_signal.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bluetooth_detection() {
        let airpods = MonitoredDevice::new(
            "John's AirPods Pro".to_string(),
            DeviceMonitorType::Microphone,
        );
        assert!(airpods.is_bluetooth);
        assert_eq!(airpods.disconnect_threshold(), 3);

        let builtin = MonitoredDevice::new(
            "Built-in Microphone".to_string(),
            DeviceMonitorType::Microphone,
        );
        assert!(!builtin.is_bluetooth);
        assert_eq!(builtin.disconnect_threshold(), 2);
    }

    #[tokio::test]
    async fn test_monitor_creation() {
        let (mut monitor, _receiver) = AudioDeviceMonitor::new();
        assert!(monitor.monitor_handle.is_none());

        // Stop should be safe even if not started
        monitor.stop_monitoring().await;
    }

    /// Devices that come and go as the test wants it
    struct MadeUp {
        monitor: AudioDeviceMonitor,
        events: mpsc::UnboundedReceiver<DeviceEvent>,
        there: Arc<std::sync::Mutex<Vec<&'static str>>>,
        looks: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl MadeUp {
        /// Watches the microphone "headset"
        fn watch(is_told: bool) -> Self {
            let (monitor, events) = AudioDeviceMonitor::new();
            let there = Arc::new(std::sync::Mutex::new(vec!["headset", "of the computer"]));
            let looks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            tokio::spawn(AudioDeviceMonitor::monitor_loop(
                vec![MonitoredDevice::new("headset".into(), DeviceMonitorType::Microphone)],
                monitor.event_sender.clone(), monitor.stop_signal.clone(), monitor.device_change_notify.clone(),
                monitor.device_update_mailbox.clone(), monitor.is_resting.clone(), is_told,
                { let (there, looks) = (there.clone(), looks.clone()); move || {
                    looks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let there = there.lock().unwrap().iter().map(|name| AudioDevice::new(name.to_string(), super::super::devices::DeviceType::Input)).collect();
                    std::future::ready(Ok(there))
                } },
            ));
            Self { monitor, events, there, looks }
        }

        /// With the slow pace
        async fn after_the_start(self) -> Self {
            while self.looks() == 0 {
                tokio::time::sleep(FAST).await;
            }
            self
        }

        fn looks(&self) -> usize {
            self.looks.load(std::sync::atomic::Ordering::SeqCst)
        }

        /// The first device that is missed within this time
        async fn missed(&mut self, limit: Duration) -> Option<String> {
            let missed = async {
                while let Some(event) = self.events.recv().await {
                    if let DeviceEvent::DeviceDisconnected { device_name, .. } = event {
                        return Some(device_name);
                    }
                }
                None
            };
            tokio::time::timeout(limit, missed).await.ok().flatten()
        }
    }

    #[tokio::test]
    async fn devices_that_are_there_are_hardly_looked_at() {
        let (told, not_told) = (MadeUp::watch(true), MadeUp::watch(false));
        tokio::time::sleep(SLOW / 2).await;
        // The one after the start
        assert_eq!(told.looks(), 1);
        assert!(not_told.looks() > 3);
    }

    #[tokio::test]
    async fn a_lost_microphone_is_noticed_as_fast_as_before() {
        let mut devices = MadeUp::watch(true).after_the_start().await;
        devices.there.lock().unwrap().remove(0);
        devices.monitor.device_change_notify.notify_one();
        // One look is not enough, and the next ones do not wait for the slow pace
        assert_eq!(devices.missed(SLOW * 3 / 4).await.as_deref(), Some("headset"));
        assert!(devices.looks() >= 2);
    }

    #[tokio::test]
    async fn a_change_that_nobody_tells_is_found_too() {
        let mut devices = MadeUp::watch(true).after_the_start().await;
        devices.there.lock().unwrap().remove(0);
        assert_eq!(devices.missed(SLOW * 5).await.as_deref(), Some("headset"));
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn in_a_pause_nothing_is_missed() {
        let mut devices = MadeUp::watch(true).after_the_start().await;
        devices.monitor.rest(true);
        devices.there.lock().unwrap().remove(0);
        devices.monitor.device_change_notify.notify_one();
        let looks = devices.looks();
        assert_eq!(devices.missed(SLOW * 3 / 2).await, None);
        assert_eq!(devices.looks(), looks);
        // The headphones are still in their case after it
        devices.monitor.rest(false);
        assert_eq!(devices.missed(SLOW * 3 / 4).await.as_deref(), Some("headset"));
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn a_new_microphone_is_watched_at_once() {
        let mut devices = MadeUp::watch(true).after_the_start().await;
        devices.monitor.notify_mic_swapped("another".into(), None);
        assert_eq!(devices.missed(SLOW * 3 / 4).await.as_deref(), Some("another"));
    }
}
