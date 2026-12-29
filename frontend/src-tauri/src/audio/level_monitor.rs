//! The test of a microphone before anything is recorded: the interface gets its level until the test ends.
//!
//! Only one microphone at a time. Opening all of them would switch Bluetooth headphones to the sound of a phone call
//! and wake up an iPhone nearby.

use super::devices::AudioDevice;
use crate::dictation::capture::Capture;
use anyhow::Result;
use log::{error, info};
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Runtime};

/// How often the interface gets a level
const INTERVAL: Duration = Duration::from_millis(100);
/// A forgotten test must not keep the microphone on
const LONGEST: Duration = Duration::from_secs(60);
/// The noise of a quiet room is under this
const ACTIVE_RMS: f32 = 0.001;

#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct AudioLevelData {
    pub device_name: String,
    pub device_type: String, // "input" or "output"
    pub rms_level: f32,     // RMS level (0.0 to 1.0)
    pub peak_level: f32,    // Peak level (0.0 to 1.0)
    pub is_active: bool,    // Whether audio is being detected
}

/// Without levels the test has ended by itself.
#[derive(Debug, Serialize, Clone)]
pub struct AudioLevelUpdate {
    pub timestamp: u64,
    pub levels: Vec<AudioLevelData>,
}

/// Tests are numbered. This is the running one, or 0.
static RUNNING: AtomicU64 = AtomicU64::new(0);
static LAST: AtomicU64 = AtomicU64::new(0);

fn end(test: u64) -> bool {
    RUNNING.compare_exchange(test, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

/// Ends another test. Returns when the microphone runs. Bluetooth can take seconds.
pub async fn start_monitoring<R: Runtime>(app: AppHandle<R>, device: AudioDevice) -> Result<()> {
    let test = LAST.fetch_add(1, Ordering::SeqCst) + 1;
    RUNNING.store(test, Ordering::SeqCst);
    let capture = Capture::start(&device).await.inspect_err(|_| {
        end(test);
    })?;
    info!("Testing the microphone");
    tokio::spawn(async move {
        let started = Instant::now();
        let mut heard = 0;
        while started.elapsed() < LONGEST {
            tokio::time::sleep(INTERVAL).await;
            // Before the level: the interface would take it for one of the next microphone
            if RUNNING.load(Ordering::SeqCst) != test {
                break;
            }
            let samples = capture.since(heard);
            heard += samples.len();
            send(&app, vec![measure(&device.name, &samples)]);
        }
        // Closing waits for the device
        let _ = tokio::task::spawn_blocking(move || drop(capture)).await;
        if end(test) {
            send(&app, Vec::new());
        }
        info!("The test of the microphone has ended");
    });
    Ok(())
}

pub fn stop_monitoring() {
    RUNNING.store(0, Ordering::SeqCst);
}

pub fn is_monitoring() -> bool {
    RUNNING.load(Ordering::SeqCst) != 0
}

fn send<R: Runtime>(app: &AppHandle<R>, levels: Vec<AudioLevelData>) {
    let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    if let Err(e) = app.emit("audio-levels", AudioLevelUpdate { timestamp, levels }) {
        error!("Failed to emit audio levels: {}", e);
    }
}

/// Zero if the device has sent nothing
fn measure(device_name: &str, samples: &[f32]) -> AudioLevelData {
    let energy: f32 = samples.iter().map(|sample| sample * sample).sum();
    let rms = (energy / samples.len().max(1) as f32).sqrt();
    AudioLevelData {
        device_name: device_name.to_string(),
        device_type: "input".to_string(),
        rms_level: rms.min(1.0),
        peak_level: samples.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs())).min(1.0),
        is_active: rms > ACTIVE_RMS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dead_microphone_has_no_level() {
        let silent = measure("Mac", &[]);
        assert_eq!((silent.rms_level, silent.peak_level, silent.is_active), (0.0, 0.0, false));
        assert!(!measure("Mac", &[0.0; 4800]).is_active);
        let loud = measure("Mac", &[0.5, -0.5, 0.5, -1.5]);
        assert_eq!((loud.peak_level, loud.is_active), (1.0, true));
        assert!((measure("Mac", &[0.3, -0.3]).rms_level - 0.3).abs() < 0.001);
    }

    #[test]
    fn a_newer_test_is_not_ended_by_the_older_one() {
        RUNNING.store(7, Ordering::SeqCst);
        assert!(!end(6) && is_monitoring());
        assert!(end(7) && !is_monitoring());
        stop_monitoring();
        assert!(!end(7));
    }
}
