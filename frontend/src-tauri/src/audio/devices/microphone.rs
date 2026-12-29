use anyhow::{anyhow, Result};
use cpal::traits::{HostTrait, DeviceTrait};
use log::{info, warn};

use super::configuration::{AudioDevice, DeviceType};
#[cfg(target_os = "linux")]
use crate::audio::capture::pulse_enumerator::PulseListError;

/// Get the default input (microphone) device for the system.
///
/// On Linux, ask PulseAudio/PipeWire for the exact default source name so that
/// "Default Microphone" points to the same item shown in the device list. Fall
/// back to cpal's default input device if the server is unreachable.
pub fn default_input_device() -> Result<AudioDevice> {
    #[cfg(target_os = "linux")]
    {
        match crate::audio::capture::default_pulse_source_name() {
            Ok(Some(source_name)) => {
                match crate::audio::capture::list_pulse_sources() {
                    Ok(sources) => {
                        return eligible_default_source(&source_name, &sources)
                            .map(|id| AudioDevice::new(id, DeviceType::Input).with_default(true));
                    }
                    Err(e) if e.is::<PulseListError>() => return Err(e),
                    Err(e) => warn!(
                        "🎤 Failed to list PulseAudio sources ({}), falling back to CPAL",
                        e
                    ),
                }
            }
            Ok(None) => {
                return Err(anyhow!("No default microphone is configured in the audio server"));
            }
            Err(e) => {
                warn!(
                    "🎤 Failed to query default PulseAudio source ({}), falling back to CPAL",
                    e
                );
            }
        }
    }

    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| anyhow!("No default input device found"))?;
    Ok(AudioDevice::new(device.name()?, DeviceType::Input))
}

/// The names of all microphones that are there
pub fn microphone_names() -> Vec<String> {
    let devices = cpal::default_host().input_devices();
    devices.map(|devices| devices.filter_map(|device| device.name().ok()).collect()).unwrap_or_default()
}

/// How a microphone is connected, as far as it matters for its start
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    /// Inside of the Mac. It is off while the Mac is closed.
    BuiltIn,
    /// Its start takes seconds, and the headset plays everything in the quality of calls while it listens
    Bluetooth,
    /// An iPhone nearby. It needs seconds too, and cannot be used for anything else meanwhile.
    Phone,
    /// A program that pretends to be a microphone
    Virtual,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Microphone {
    pub name: String,
    pub connection: Connection,
    /// Somebody uses it now, so it is ready at once
    pub is_running: bool,
}

/// All microphones that are there. How they are connected is only known on macOS.
pub fn microphones() -> Vec<Microphone> {
    #[cfg(target_os = "macos")]
    let known = known_inputs();
    #[cfg(not(target_os = "macos"))]
    let known: Vec<Microphone> = Vec::new();
    let find = |name: String| {
        let found = known.iter().find(|microphone| microphone.name == name).cloned();
        found.unwrap_or(Microphone { name, connection: Connection::Other, is_running: false })
    };
    microphone_names().into_iter().map(find).collect()
}

/// Only reads what the devices tell about themselves, and opens none.
#[cfg(target_os = "macos")]
fn known_inputs() -> Vec<Microphone> {
    use cidre::core_audio::{Device, DeviceTransportType, PropElement, PropScope, PropSelector, System};
    /// `kIOAudioInputPortSubTypeInternalMicrophone`. The socket for headphones counts as built in too.
    const INTERNAL: u32 = u32::from_be_bytes(*b"imic");
    let input = |selector: PropSelector| selector.addr(PropScope::INPUT, PropElement::MAIN);
    let connection = |device: &Device| match device.transport_type() {
        Ok(DeviceTransportType::BUILT_IN) if device.prop(&input(PropSelector::DEVICE_DATA_SRC)).map_or(true, |source: u32| source == INTERNAL) => {
            Connection::BuiltIn
        }
        Ok(DeviceTransportType::BLUETOOTH | DeviceTransportType::BLUETOOTH_LE) => Connection::Bluetooth,
        Ok(DeviceTransportType::CONTINUITY_CAPTURE_WIRED | DeviceTransportType::CONTINUITY_CAPTURE_WIRELESS) => Connection::Phone,
        Ok(DeviceTransportType::VIRTUAL | DeviceTransportType::AGGREGATE) => Connection::Virtual,
        _ => Connection::Other,
    };
    // A headset is there twice under one name: as a microphone and as headphones
    let is_input = |device: &Device| device.prop_size(&input(PropSelector::DEVICE_STREAMS)).is_ok_and(|size| size > 0);
    let devices = System::devices().unwrap_or_default();
    let inputs = devices.iter().filter(|device| is_input(device)).filter_map(|device| {
        let is_running = device.bool_prop(&PropSelector::DEVICE_IS_RUNNING_SOMEWHERE.global_addr()).unwrap_or(false);
        Some(Microphone { name: device.name().ok()?.to_string(), connection: connection(device), is_running })
    });
    inputs.collect()
}

/// The server's default source is only a usable microphone if capture can
/// resolve it, i.e. it is in the microphone source list (sink monitors are
/// excluded there). An excluded default is an error, never another microphone
/// and never an ALSA name.
#[cfg(target_os = "linux")]
fn eligible_default_source(
    default_name: &str,
    sources: &[crate::audio::capture::PulseSource],
) -> Result<String> {
    if sources.iter().any(|s| s.source_name == default_name) {
        Ok(default_name.to_string())
    } else {
        Err(anyhow!(
            "Default input source '{}' is not a usable microphone (e.g. a playback monitor)",
            default_name
        ))
    }
}

/// Find the built-in microphone device (wired, stable, consistent sample rate)
///
/// Searches for MacBook/built-in microphone patterns to find the hardware
/// microphone instead of Bluetooth devices. This is useful for:
/// - Avoiding Bluetooth variable sample rate issues
/// - Getting stable wired audio for recording
/// - Fallback when Bluetooth device is default but unreliable
///
/// Returns None if no built-in microphone found
pub fn find_builtin_input_device() -> Result<Option<AudioDevice>> {
    let host = cpal::default_host();

    // Built-in microphone name patterns (platform-specific)
    let builtin_patterns = [
        // macOS patterns
        "macbook",
        "built-in microphone",
        "internal microphone",
        // Windows patterns
        "microphone array",
        "realtek",
        "conexant",
        // Linux patterns
        "hda intel",
        "built-in audio",
    ];

    // Search all input devices for built-in pattern matches
    for device in host.input_devices()? {
        if let Ok(name) = device.name() {
            let name_lower = name.to_lowercase();

            // Check if this is a built-in device
            for pattern in &builtin_patterns {
                if name_lower.contains(pattern) {
                    // Additional filter: exclude Bluetooth/wireless devices
                    if name_lower.contains("bluetooth") ||
                       name_lower.contains("airpods") ||
                       name_lower.contains("wireless") {
                        continue; // Skip Bluetooth devices
                    }

                    info!("🎤 Found built-in microphone: '{}'", name);
                    return Ok(Some(AudioDevice::new(name, DeviceType::Input)));
                }
            }
        }
    }

    warn!("⚠️ No built-in microphone found (searched {} patterns)", builtin_patterns.len());
    Ok(None)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::audio::capture::PulseSource;

    fn source(name: &str) -> PulseSource {
        PulseSource {
            description: name.to_string(),
            source_name: name.to_string(),
        }
    }

    #[test]
    fn eligible_non_first_default_resolves_to_that_exact_source() {
        let sources = [source("alsa_input.a"), source("alsa_input.b")];
        assert_eq!(
            eligible_default_source("alsa_input.b", &sources).unwrap(),
            "alsa_input.b"
        );
    }

    #[test]
    fn sink_monitor_default_is_rejected_not_replaced() {
        let sources = [source("alsa_input.a")];
        assert!(eligible_default_source("alsa_output.speakers.monitor", &sources).is_err());
    }

    #[test]
    fn empty_source_list_rejects_any_default() {
        assert!(eligible_default_source("alsa_input.a", &[]).is_err());
    }
}
