use anyhow::{anyhow, Result};
#[cfg(not(target_os = "linux"))]
use cpal::traits::{HostTrait, DeviceTrait};

use super::configuration::{AudioDevice, DeviceType};

/// Get the default output (speaker/system audio) device for the system
pub fn default_output_device() -> Result<AudioDevice> {
    #[cfg(target_os = "macos")]
    {
        // Use default host for all macOS devices
        // Core Audio backend uses direct cidre API for system capture, not cpal
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| anyhow!("No default output device found"))?;
        return Ok(AudioDevice::new(device.name()?, DeviceType::Output));
    }

    #[cfg(target_os = "windows")]
    {
        // Try WASAPI host first for Windows
        if let Ok(wasapi_host) = cpal::host_from_id(cpal::HostId::Wasapi) {
            if let Some(device) = wasapi_host.default_output_device() {
                if let Ok(name) = device.name() {
                    return Ok(AudioDevice::new(name, DeviceType::Output));
                }
            }
        }
        // Fallback to default host if WASAPI fails
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| anyhow!("No default output device found"))?;
        return Ok(AudioDevice::new(device.name()?, DeviceType::Output));
    }

    #[cfg(target_os = "linux")]
    {
        // System audio on Linux is captured natively via PulseAudio/PipeWire
        // (see audio/capture/pulse_linux.rs), not via cpal's ALSA host, so the
        // "default" device must be a real Pulse sink, identified by its exact
        // name like configure_linux_audio() lists them. Use the server's actual default
        // sink; the first listed sink is not necessarily the one in use.
        let sink = match crate::audio::capture::default_pulse_sink() {
            Ok(Some(sink)) => sink,
            Ok(None) => {
                return Err(anyhow!(
                    "PulseAudio/PipeWire reports no default output with a monitor source"
                ))
            }
            Err(e) => {
                return Err(anyhow!(
                    "System audio is unavailable. Ensure PulseAudio or PipeWire’s PulseAudio compatibility service is running. ({})",
                    e
                ))
            }
        };
        return Ok(AudioDevice::new(sink.name, DeviceType::Output).with_default(true));
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| anyhow!("No default output device found"))?;
        return Ok(AudioDevice::new(device.name()?, DeviceType::Output));
    }
}
