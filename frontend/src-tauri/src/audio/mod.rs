// src/audio/mod.rs
pub mod audio_processing;
pub mod decoder;
pub mod encode;
pub mod ffmpeg;
pub mod vad;

// Modularized device management
pub mod devices;
pub mod capture;
pub mod permissions;

// Device detection for adaptive buffering
pub mod device_detection;

// New simplified audio system
pub mod recording_state;
pub mod awake;
#[cfg(target_os = "macos")]
pub(crate) mod pause;
pub mod sources;
pub mod phrases;
pub mod pipeline;
pub mod stream;
pub mod recording_manager;
pub mod recording_commands;
pub mod recording_preferences;
pub mod recording_saver;
pub mod incremental_saver;  // NEW: Incremental audio saving with checkpoints
pub mod checkpoints;
pub mod tracks;
pub mod level_monitor;
pub mod hardware_detector;
pub mod device_monitor;  // NEW: Device disconnect/reconnect monitoring

// Transcription module (provider abstraction, engine management, worker pool)
pub mod transcription;

// Shared utilities for import and retranscription
pub(crate) mod common;

// Shared constants
pub mod constants;

// Retranscription module (re-process stored audio with different settings)
pub mod retranscription;
pub mod join;
pub mod player;
pub mod speaker_sound;

// Import module (import external audio files as new meetings)
pub mod import;

pub use devices::{
    default_input_device, default_output_device, device_from_id, list_audio_devices, trigger_audio_permission,
    AudioDevice, DeviceType,
};

// Export new simplified components
pub use recording_state::{RecordingState, AudioChunk};
pub use recording_manager::{RecordingManager};
pub use hardware_detector::{HardwareProfile, PerformanceTier, GpuType};

