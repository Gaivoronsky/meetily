use super::ffmpeg::find_ffmpeg_path; // Correct path to encode module
use super::AudioDevice;
use anyhow::Context;
use std::io::Write;
use std::sync::Arc;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use log::{debug, error};

pub struct AudioInput {
    pub data: Arc<Vec<f32>>,
    pub sample_rate: u32,
    pub channels: u16,
    pub device: Arc<AudioDevice>,
}

pub fn encode_single_audio(
    data: &[u8],
    sample_rate: u32,
    channels: u16,
    output_path: &PathBuf,
) -> anyhow::Result<()> {
    encode(data, sample_rate, channels, &[], output_path)
}

/// The mix, the microphone and the system in turn become a file with two tracks, see `tracks`.
pub fn encode_with_tracks(data: &[u8], sample_rate: u32, output_path: &PathBuf) -> anyhow::Result<()> {
    let split = "[0:a]asplit[a][b];[a]pan=mono|c0=c0[mix];[b]pan=stereo|c0=c1|c1=c2[apart]";
    let options = [&["-filter_complex", split, "-map", "[mix]", "-map", "[apart]"][..], &super::tracks::OPTIONS].concat();
    encode(data, sample_rate, 3, &options, output_path)
}

fn encode(
    data: &[u8],
    sample_rate: u32,
    channels: u16,
    options: &[&str],
    output_path: &PathBuf,
) -> anyhow::Result<()> {
    debug!("Starting FFmpeg process for {} bytes of audio data", data.len());

    if data.is_empty() {
        return Err(anyhow::anyhow!("No audio data provided for encoding"));
    }

    let ffmpeg_path = find_ffmpeg_path().ok_or_else(|| {
        anyhow::anyhow!("FFmpeg not found. Please install FFmpeg to save recordings.")
    })?;
    encode_by(&ffmpeg_path, data, sample_rate, channels, options, output_path)
}

fn encode_by(
    ffmpeg_path: &Path,
    data: &[u8],
    sample_rate: u32,
    channels: u16,
    options: &[&str],
    output_path: &PathBuf,
) -> anyhow::Result<()> {
    debug!("Using FFmpeg at: {:?}", ffmpeg_path);

    let mut command = Command::new(ffmpeg_path);
    command
        .args([
            "-f",
            "f32le",
            "-ar",
            &sample_rate.to_string(),
            "-ac",
            &channels.to_string(),
            "-i",
            "pipe:0",
            "-c:a",
            "aac",
            "-b:a",
            "192k", // Increased from 64k for better audio quality (especially for speech)
            "-profile:a",
            "aac_low", // Use AAC-LC profile for better compatibility
        ])
        .args(options)
        .args([
            "-movflags",
            "+faststart", // Optimize for web streaming
            "-f",
            "mp4",
            output_path.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    // Hide console window on Windows to prevent CMD popup during recording
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    debug!("FFmpeg command: {:?}", command);

    #[allow(clippy::zombie_processes)]
    let mut ffmpeg = command.spawn().context("FFmpeg could not be started")?;
    debug!("FFmpeg process spawned");
    let mut stdin = ffmpeg.stdin.take().context("FFmpeg takes no sound")?;

    // If it ends too early, FFmpeg says why
    let sent = stdin.write_all(data);

    debug!("Dropping stdin");
    drop(stdin);
    debug!("Waiting for FFmpeg process to exit");
    let output = ffmpeg.wait_with_output()?;
    let status = output.status;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    debug!("FFmpeg process exited with status: {}", status);
    debug!("FFmpeg stdout: {}", stdout);
    debug!("FFmpeg stderr: {}", stderr);

    if !status.success() {
        error!("FFmpeg process failed with status: {}", status);
        error!("FFmpeg stderr: {}", stderr);
        return Err(super::ffmpeg::failure(&output));
    }
    sent?;

    Ok(())
}

/// 16-bit WAV, 16 kHz mono
pub(crate) fn wav(samples: &[f32]) -> Vec<u8> {
    let mut wav = wav_header(16_000, samples.len() as u32 * 2).to_vec();
    wav.reserve(samples.len() * 2);
    samples.iter().for_each(|sample| wav.extend_from_slice(&to_i16(*sample).to_le_bytes()));
    wav
}

pub(crate) fn to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
}

/// `size` is the number of bytes after it
pub(crate) fn wav_header(rate: u32, size: u32) -> [u8; 44] {
    let mut header = [0; 44];
    let fields: [&[u8]; 13] = [
        b"RIFF", &(36 + size).to_le_bytes(), b"WAVE", b"fmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes(),
        &rate.to_le_bytes(), &(rate * 2).to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &size.to_le_bytes(),
    ];
    header.copy_from_slice(&fields.concat());
    header
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ffmpeg_that_cannot_be_started_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        // The app was moved while it records, or the file is no program
        std::fs::write(dir.path().join("ffmpeg"), "x").unwrap();
        for ffmpeg in [dir.path().join("gone"), dir.path().join("ffmpeg")] {
            assert!(encode_by(&ffmpeg, &[0; 64], 48_000, 1, &[], &dir.path().join("sound.mp4")).is_err());
        }
    }
}
