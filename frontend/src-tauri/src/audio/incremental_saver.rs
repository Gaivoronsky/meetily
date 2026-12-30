use std::path::PathBuf;
use anyhow::{Result, anyhow};
use log::{info, warn, error};
use super::encode::{encode_single_audio, encode_with_tracks};
use super::recording_state::AudioChunk;
use serde::{Serialize, Deserialize};

use super::ffmpeg::find_ffmpeg_path;

/// Audio data without device type
#[derive(Clone)]
struct AudioData {
    data: Vec<f32>,
    /// See `AudioChunk`
    apart: Option<Vec<f32>>,
    // sample_rate: u32,
}

/// Fainter sound is nobody
const SILENCE: f32 = 0.002;

/// Incremental audio saver that writes checkpoints every 30 seconds
/// to minimize memory usage and enable crash recovery
pub struct IncrementalAudioSaver {
    checkpoint_buffer: Vec<AudioData>,
    checkpoint_interval_samples: usize,  // 30s at 48kHz = 1,440,000 samples
    /// So many samples in the buffer are the next checkpoint. More after a failure
    save_at_samples: usize,
    checkpoint_count: u32,
    checkpoints_dir: PathBuf,
    meeting_folder: PathBuf,
    sample_rate: u32,
    /// The checkpoints have both sounds in a second track, see `tracks`. Then all of them must have it.
    has_tracks: bool,
    /// Whether the microphone and the system have been heard
    heard: [bool; 2],
}

impl IncrementalAudioSaver {
    /// Create a new incremental saver
    ///
    /// # Arguments
    /// * `meeting_folder` - Path to the meeting folder (contains .checkpoints/)
    /// * `sample_rate` - Sample rate of audio (typically 48000)
    pub fn new(meeting_folder: PathBuf, sample_rate: u32) -> Result<Self> {
        let checkpoints_dir = meeting_folder.join(".checkpoints");

        // Verify checkpoints directory exists
        if !checkpoints_dir.exists() {
            return Err(anyhow!("Checkpoints directory does not exist: {}", checkpoints_dir.display()));
        }

        Ok(Self {
            checkpoint_buffer: Vec::new(),
            checkpoint_interval_samples: sample_rate as usize * 30, // 30 seconds
            save_at_samples: sample_rate as usize * 30,
            checkpoint_count: 0,
            checkpoints_dir,
            meeting_folder,
            sample_rate,
            has_tracks: false,
            heard: [false; 2],
        })
    }

    /// Add an audio chunk to the buffer
    /// Automatically saves a checkpoint when buffer reaches 30 seconds
    pub fn add_chunk(&mut self, chunk: AudioChunk) -> Result<()> {
        for pair in chunk.apart.iter().flat_map(|apart| apart.chunks_exact(2)) {
            self.heard = [self.heard[0] || pair[0].abs() > SILENCE, self.heard[1] || pair[1].abs() > SILENCE];
        }
        self.has_tracks |= chunk.apart.is_some();
        let audio_data = AudioData {
            data: chunk.data,
            apart: chunk.apart,
            // sample_rate: chunk.sample_rate,
        };

        self.checkpoint_buffer.push(audio_data);

        // Calculate total samples in buffer
        let total_samples: usize = self.checkpoint_buffer
            .iter()
            .map(|c| c.data.len())
            .sum();

        // Save checkpoint when buffer reaches threshold (30 seconds)
        if total_samples >= self.save_at_samples {
            // If it fails, for example on a full disk, the sound stays in the buffer for the next attempt
            self.save_at_samples = total_samples + self.checkpoint_interval_samples;
            self.save_checkpoint().inspect_err(|_| {
                // The memory is for what cannot be done without: the mix
                self.checkpoint_buffer.iter_mut().for_each(|part| part.apart = None);
            })?;
            self.checkpoint_buffer.clear();
            self.save_at_samples = self.checkpoint_interval_samples;
        }

        Ok(())
    }

    /// Save current buffer as a checkpoint file
    fn save_checkpoint(&mut self) -> Result<()> {
        // Concatenate all chunks in buffer
        let (channels, audio_data): (usize, Vec<f32>) = if self.has_tracks {
            (3, self.with_tracks())
        } else {
            (1, self.checkpoint_buffer.iter().flat_map(|c| &c.data).cloned().collect())
        };

        if audio_data.is_empty() {
            warn!("Attempted to save empty checkpoint, skipping");
            return Ok(());
        }

        // Generate checkpoint filename
        let checkpoint_path = self.checkpoints_dir
            .join(format!("audio_chunk_{:03}.mp4", self.checkpoint_count));

        // Encode and save checkpoint
        let encoded = if self.has_tracks {
            encode_with_tracks(bytemuck::cast_slice(&audio_data), self.sample_rate, &checkpoint_path)
        } else {
            encode_single_audio(
                bytemuck::cast_slice(&audio_data),
                self.sample_rate,
                1,  // mono
                &checkpoint_path
            )
        };
        encoded.inspect_err(|_| {
            // FFmpeg does not write over a file, and a recovery would take a part of one for sound
            let _ = std::fs::remove_file(&checkpoint_path);
        })?;

        let sample_count = audio_data.len() / channels;
        let duration_seconds = sample_count as f32 / self.sample_rate as f32;
        self.checkpoint_count += 1;

        info!("Saved checkpoint {}: {:.2}s of audio ({} samples)",
              self.checkpoint_count,
              duration_seconds,
              sample_count);

        Ok(())
    }

    /// The mix, the microphone and the system in turn. What is not known about the last two is silent.
    fn with_tracks(&self) -> Vec<f32> {
        let mut samples = Vec::with_capacity(self.checkpoint_buffer.iter().map(|part| part.data.len() * 3).sum());
        for part in &self.checkpoint_buffer {
            let mut apart = part.apart.iter().flat_map(|apart| apart.chunks_exact(2));
            for mix in &part.data {
                let pair = apart.next().unwrap_or(&[0.0; 2]);
                samples.extend([*mix, pair[0], pair[1]]);
            }
        }
        samples
    }

    /// Save final buffer if not empty
    pub fn save_rest(&mut self) -> Result<()> {
        if !self.checkpoint_buffer.is_empty() {
            info!("Saving final checkpoint with remaining {} chunks", self.checkpoint_buffer.len());
            self.save_checkpoint()?;
            self.checkpoint_buffer.clear();
        }
        Ok(())
    }

    /// Finalize the recording: save final checkpoint, merge all checkpoints, cleanup
    ///
    /// Returns the path to the final merged audio.mp4 file
    pub async fn finalize(&mut self) -> Result<PathBuf> {
        info!("Finalizing incremental recording...");

        self.save_rest()?;

        if self.checkpoint_count == 0 {
            return Err(anyhow!("No audio checkpoints to merge - recording may have failed"));
        }

        // Merge all checkpoints using FFmpeg concat
        let final_audio_path = self.meeting_folder.join("audio.mp4");
        self.merge_checkpoints(&final_audio_path).await?;

        // Clean up checkpoints directory
        info!("Cleaning up {} checkpoint files", self.checkpoint_count);
        if let Err(_) = std::fs::remove_dir_all(&self.checkpoints_dir) {
            warn!("Failed to clean up checkpoints");
            // Non-fatal - user can manually delete
        }

        info!("Finalized recording");

        Ok(final_audio_path)
    }

    /// Merge all checkpoint files into final audio.mp4 using FFmpeg concat
    /// Uses concat demuxer for fast merging without re-encoding
    async fn merge_checkpoints(&self, output: &PathBuf) -> Result<()> {
        info!("Merging {} checkpoints into final audio file...", self.checkpoint_count);

        // Create concat list file for FFmpeg
        let list_file = self.checkpoints_dir.join("concat_list.txt");
        let mut list_content = String::new();

        for i in 0..self.checkpoint_count {
            let checkpoint_path = self.checkpoints_dir
                .join(format!("audio_chunk_{:03}.mp4", i));

            // Verify checkpoint exists
            if !checkpoint_path.exists() {
                return Err(anyhow!("Checkpoint file missing: {}", checkpoint_path.display()));
            }

            // Use absolute path for FFmpeg (required for safe mode)
            let abs_path = checkpoint_path.canonicalize()?;
            list_content.push_str(&format!("file '{}'\n", abs_path.display()));
        }

        std::fs::write(&list_file, list_content)?;

        let ffmpeg_path = find_ffmpeg_path()
            .ok_or_else(|| anyhow!("FFmpeg not found. Please install FFmpeg to finalize recordings."))?;
        info!("FFmpeg selected");

        // Run FFmpeg concat command
        // Using concat demuxer with copy codec for fast merging (no re-encoding)
        
        let mut command = std::process::Command::new(ffmpeg_path);
        
        command.args(&[
            "-f", "concat",          // Use concat demuxer
            "-safe", "0",            // Allow absolute paths
            "-i", list_file.to_str().unwrap(),
            // Without a call the second track would tell nothing
            "-map", if self.heard == [true; 2] { "0:a" } else { "0:a:0" },
            "-c", "copy",            // Copy codec - no re-encoding!
            "-y",                    // Overwrite output file
            output.to_str().unwrap()
        ]);

        // Hide console window on Windows to prevent CMD popup during finalization
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let ffmpeg_output = command.output()?;

        if !ffmpeg_output.status.success() {
            let stderr = String::from_utf8_lossy(&ffmpeg_output.stderr);
            error!("FFmpeg merge failed");
            return Err(anyhow!("FFmpeg concat failed: {}", stderr));
        }

        // Verify output file was created
        if !output.exists() {
            return Err(anyhow!("Merged audio file was not created: {}", output.display()));
        }

        info!("Successfully merged {} checkpoints", self.checkpoint_count);

        Ok(())
    }

    /// Get the meeting folder path
    pub fn get_meeting_folder(&self) -> &PathBuf {
        &self.meeting_folder
    }

    /// Get current checkpoint count
    pub fn get_checkpoint_count(&self) -> u32 {
        self.checkpoint_count
    }
}

/// Audio recovery status for transcript recovery feature
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioRecoveryStatus {
    pub status: String, // "success" | "partial" | "failed" | "none"
    pub chunk_count: u32,
    pub estimated_duration_seconds: f64,
    pub audio_file_path: Option<String>,
    pub message: String,
}

/// Recover audio from checkpoint files
/// This is called by the transcript recovery system to merge audio chunks after a crash
#[tauri::command]
pub async fn recover_audio_from_checkpoints(
    meeting_folder: String,
    _sample_rate: u32
) -> Result<AudioRecoveryStatus, String> {
    info!("Starting audio recovery");

    let folder_path = PathBuf::from(&meeting_folder);
    let checkpoints_dir = folder_path.join(".checkpoints");

    // Check if checkpoints directory exists
    if !checkpoints_dir.exists() {
        info!("No checkpoints directory found");
        return Ok(AudioRecoveryStatus {
            status: "none".to_string(),
            chunk_count: 0,
            estimated_duration_seconds: 0.0,
            audio_file_path: None,
            message: "No audio checkpoints found".to_string(),
        });
    }

    // Scan for checkpoint files
    let mut checkpoint_files: Vec<_> = std::fs::read_dir(&checkpoints_dir)
        .map_err(|e| format!("Failed to read checkpoints directory: {}", e))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry.path().extension().and_then(|s| s.to_str()) == Some("mp4")
        })
        .collect();

    if checkpoint_files.is_empty() {
        info!("No checkpoint files found");
        return Ok(AudioRecoveryStatus {
            status: "none".to_string(),
            chunk_count: 0,
            estimated_duration_seconds: 0.0,
            audio_file_path: None,
            message: "No audio checkpoint files found".to_string(),
        });
    }

    // Sort by filename (audio_chunk_000.mp4, audio_chunk_001.mp4, etc.)
    checkpoint_files.sort_by_key(|entry| entry.path());

    let chunk_count = checkpoint_files.len() as u32;
    let estimated_duration = (chunk_count as f64) * 30.0; // 30 seconds per chunk

    info!("Found {} checkpoint files, estimated duration: {:.2}s", chunk_count, estimated_duration);

    // Create FFmpeg concat file
    let concat_file_path = checkpoints_dir.join("concat_list.txt");
    let mut concat_content = String::new();

    for entry in &checkpoint_files {
        let path = entry.path().canonicalize()
            .map_err(|e| format!("Failed to canonicalize path: {}", e))?;
        concat_content.push_str(&format!("file '{}'\n", path.display()));
    }

    std::fs::write(&concat_file_path, concat_content)
        .map_err(|e| format!("Failed to write concat file: {}", e))?;

    // Run FFmpeg to merge chunks
    let output_path = folder_path.join("audio.mp4");
    let output_path_str = output_path.to_str()
        .ok_or("Invalid output path")?
        .to_string();

    let ffmpeg_path = find_ffmpeg_path()
        .ok_or_else(|| "FFmpeg not found. Please install FFmpeg to recover audio.".to_string())?;
    info!("FFmpeg selected for recovery");

    let mut command = std::process::Command::new(ffmpeg_path);

    command.args(&[
        "-f", "concat",
        "-safe", "0",
        "-i", concat_file_path.to_str().unwrap(),
        "-map", "0:a", // Both tracks, if there are two
        "-c", "copy",
        "-y", // Overwrite if exists
        &output_path_str
    ]);

    // Hide console window on Windows
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let ffmpeg_result = command.output();

    match ffmpeg_result {
        Ok(output) if output.status.success() => {
            // Clean up concat file
            let _ = std::fs::remove_file(concat_file_path);

            info!("Successfully recovered audio from {} checkpoints", chunk_count);

            Ok(AudioRecoveryStatus {
                status: "success".to_string(),
                chunk_count,
                estimated_duration_seconds: estimated_duration,
                audio_file_path: Some(output_path_str),
                message: format!("Successfully recovered {} audio chunks", chunk_count),
            })
        }
        Ok(output) => {
            let error = String::from_utf8_lossy(&output.stderr);
            error!("FFmpeg recovery failed");
            Ok(AudioRecoveryStatus {
                status: "failed".to_string(),
                chunk_count,
                estimated_duration_seconds: estimated_duration,
                audio_file_path: None,
                message: format!("FFmpeg failed: {}", error),
            })
        }
        Err(e) => {
            error!("Failed to run FFmpeg");
            Ok(AudioRecoveryStatus {
                status: "failed".to_string(),
                chunk_count,
                estimated_duration_seconds: estimated_duration,
                audio_file_path: None,
                message: format!("Failed to run FFmpeg: {}", e),
            })
        }
    }
}

/// Clean up checkpoint files after successful recording or recovery
/// This command is called by the frontend after successful save to clean up checkpoint files
#[tauri::command]
pub async fn cleanup_checkpoints(meeting_folder: String) -> Result<(), String> {
    info!("Cleaning up checkpoints");

    let folder_path = PathBuf::from(&meeting_folder);
    let checkpoints_dir = folder_path.join(".checkpoints");

    if checkpoints_dir.exists() {
        std::fs::remove_dir_all(&checkpoints_dir)
            .map_err(|e| format!("Failed to remove checkpoints directory: {}", e))?;
        info!("Successfully cleaned up checkpoints directory");
    } else {
        info!("No checkpoints directory to clean up");
    }

    Ok(())
}

/// Check if a meeting folder has audio checkpoint files
/// Returns true if .checkpoints/ directory exists and contains .mp4 files
#[tauri::command]
pub async fn has_audio_checkpoints(meeting_folder: String) -> Result<bool, String> {
    let folder_path = PathBuf::from(&meeting_folder);
    let checkpoints_dir = folder_path.join(".checkpoints");

    // Check if checkpoints directory exists
    if !checkpoints_dir.exists() {
        return Ok(false);
    }

    // Scan for .mp4 checkpoint files
    let has_mp4_files = std::fs::read_dir(&checkpoints_dir)
        .map_err(|e| format!("Failed to read checkpoints directory: {}", e))?
        .filter_map(|entry| entry.ok())
        .any(|entry| {
            entry.path().extension().and_then(|s| s.to_str()) == Some("mp4")
        });

    Ok(has_mp4_files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use super::super::recording_state::DeviceType;

    #[tokio::test]
    async fn test_checkpoint_creation() {
        // Create temp meeting folder
        let temp_dir = tempdir().unwrap();
        let meeting_folder = temp_dir.path().join("Test_Meeting");
        std::fs::create_dir_all(&meeting_folder).unwrap();
        std::fs::create_dir_all(meeting_folder.join(".checkpoints")).unwrap();

        let mut saver = IncrementalAudioSaver::new(
            meeting_folder.clone(),
            48000
        ).unwrap();

        // Add 60 seconds worth of audio (should create 2 checkpoints)
        for i in 0..120 {  // 120 chunks of 0.5s each
            let chunk = AudioChunk {
                data: vec![0.5f32; 24000],  // 0.5s at 48kHz
                sample_rate: 48000,
                timestamp: i as f64 * 0.5,  // timestamp in seconds
                chunk_id: i as u64,
                device_type: DeviceType::Microphone,
                source: None,
                apart: None,
            };
            saver.add_chunk(chunk).unwrap();
        }

        // Verify 2 checkpoints created
        assert_eq!(saver.checkpoint_count, 2);

        // Finalize and verify merge
        let final_path = saver.finalize().await.unwrap();
        assert!(final_path.exists());

        // Verify checkpoints directory deleted
        assert!(!meeting_folder.join(".checkpoints").exists());
    }

    #[tokio::test]
    async fn sound_that_the_disk_did_not_take_is_saved_later() {
        let dir = tempdir().unwrap();
        let checkpoints = dir.path().join(".checkpoints");
        std::fs::create_dir(&checkpoints).unwrap();
        let mut saver = IncrementalAudioSaver::new(dir.path().to_path_buf(), 48000).unwrap();
        let part = || AudioChunk {
            data: vec![0.5; 48000 * 10], sample_rate: 48000, timestamp: 0.0, chunk_id: 0, device_type: DeviceType::Microphone, source: None, apart: None,
        };
        std::fs::remove_dir(&checkpoints).unwrap();
        let results: Vec<bool> = (0..4).map(|_| saver.add_chunk(part()).is_ok()).collect();
        // It is not tried again with every chunk
        assert_eq!(results, [true, true, false, true]);
        std::fs::create_dir(&checkpoints).unwrap();
        assert!(saver.add_chunk(part()).is_ok() && saver.add_chunk(part()).is_ok());
        assert_eq!(saver.checkpoint_count, 1);
        let sound = crate::audio::decoder::decode_audio_file(&saver.finalize().await.unwrap()).unwrap();
        assert!((sound.duration_seconds - 60.0).abs() < 0.5, "{}", sound.duration_seconds);
    }

    mod tracks {
        use super::*;
        use crate::audio::decoder::decode_audio_file;
        use crate::audio::tracks::{are_in, made_up::*};
        use std::path::Path;

        const WINDOW: usize = RATE * 6 / 10;

        /// A folder for the recording, and its saver
        fn saver() -> (tempfile::TempDir, IncrementalAudioSaver) {
            let dir = tempdir().unwrap();
            std::fs::create_dir(dir.path().join(".checkpoints")).unwrap();
            let saver = IncrementalAudioSaver::new(dir.path().to_path_buf(), RATE as u32).unwrap();
            (dir, saver)
        }

        /// As the pipeline sends it, and for `None` as it was before there were tracks
        fn chunks<'a>(microphone: &'a [f32], system: &'a [f32], is_apart: bool) -> impl Iterator<Item = AudioChunk> + 'a {
            microphone.chunks(WINDOW).zip(system.chunks(WINDOW)).map(move |(microphone, system)| AudioChunk {
                data: mix(microphone, system),
                sample_rate: RATE as u32,
                timestamp: 0.0,
                chunk_id: 0,
                device_type: DeviceType::Microphone,
                source: None,
                apart: is_apart.then(|| microphone.iter().zip(system).flat_map(|(a, b)| [*a, *b]).collect()),
            })
        }

        async fn saved(microphone: &[f32], system: &[f32], is_apart: bool) -> (tempfile::TempDir, PathBuf) {
            let (dir, mut saver) = saver();
            chunks(microphone, system, is_apart).for_each(|chunk| saver.add_chunk(chunk).unwrap());
            let path = saver.finalize().await.unwrap();
            (dir, path)
        }

        /// 80 seconds and a bit: the user, the others for 30 seconds, and the user again until the end
        fn call() -> (Vec<f32>, Vec<f32>) {
            let end = 20.123;
            ([speech(30.0, 1), silence(30.0), speech(end, 2)].concat(), [silence(30.0), speech(30.0, 3), silence(end)].concat())
        }

        /// At these seconds the mix is what the microphone has heard, or what the computer has played
        fn check([mix, microphone, system]: &[Vec<f32>; 3], times: &[(f64, bool)]) {
            assert_eq!((microphone.len(), system.len()), (mix.len(), mix.len()));
            for (time, is_microphone) in times {
                let from = (time * RATE as f64) as usize;
                let part = |samples: &Vec<f32>| samples[from..(from + RATE * 2).min(samples.len())].to_vec();
                let (heard, other) = if *is_microphone { (microphone, system) } else { (system, microphone) };
                let (samples, likeness) = delay(&part(mix), &part(heard));
                assert!(samples == 0 && likeness > 0.95, "{time}: {samples} {likeness}");
                assert!(loudness(&part(other)) < 0.0001, "{time}");
            }
        }

        #[tokio::test]
        async fn a_call_has_both_sounds_and_the_same_mix_as_before() {
            let (microphone, system) = call();
            let (_dir, path) = saved(&microphone, &system, true).await;
            let sounds = decoded(&path);
            // On both sides of the borders between the checkpoints, and at the very end
            check(&sounds, &[(5.0, true), (27.0, true), (31.0, false), (57.0, false), (62.0, true), (77.8, true)]);
            let (_dir, old) = saved(&microphone, &system, false).await;
            assert!(decode_audio_file(&old).unwrap().samples == sounds[0], "The mix sounds different");
            assert!(played(&path) == played(&old), "A player takes something else");
            let size = |path: &Path| std::fs::metadata(path).unwrap().len() as f64;
            assert!(size(&path) < 1.6 * size(&old), "{} {}", size(&path), size(&old));
        }

        #[tokio::test]
        async fn the_sound_does_not_come_later_with_every_checkpoint() {
            let (microphone, system) = call();
            let whole = mix(&microphone, &system);
            let (_dir, path) = saved(&microphone, &system, true).await;
            let [samples, ..] = decoded(&path);
            assert!(samples.len().abs_diff(whole.len()) < 3000, "{} of {}", samples.len(), whole.len());
            // Also across a border, at 30 seconds, and after the next one
            let delays = [5.0, 29.0, 70.0].map(|second: f64| {
                let part = (second * RATE as f64) as usize..((second + 2.0) * RATE as f64) as usize;
                delay(&whole[part.clone()], &samples[part])
            });
            assert!(delays.iter().all(|(samples, likeness)| *samples == delays[0].0 && *likeness > 0.95), "{delays:?}");
        }

        #[tokio::test]
        async fn without_a_call_the_file_is_as_before() {
            let (voice, nothing) = (speech(32.0, 4), silence(32.0));
            for (microphone, system) in [(&voice, &nothing), (&nothing, &voice)] {
                let (_dir, path) = saved(microphone, system, true).await;
                assert!(!are_in(&path));
                let (_dir, old) = saved(microphone, system, false).await;
                assert!(decode_audio_file(&path).unwrap().samples == decode_audio_file(&old).unwrap().samples);
            }
        }

        #[tokio::test]
        async fn a_crash_keeps_both_sounds() {
            let (microphone, system) = call();
            for is_apart in [true, false] {
                let (dir, mut saver) = saver();
                chunks(&microphone, &system, is_apart).for_each(|chunk| saver.add_chunk(chunk).unwrap());
                // The last 20 seconds were only in the memory
                drop(saver);
                let recovered = recover_audio_from_checkpoints(dir.path().to_string_lossy().into(), RATE as u32).await.unwrap();
                assert_eq!((recovered.status.as_str(), recovered.chunk_count), ("success", 2));
                let path = dir.path().join("audio.mp4");
                // The checkpoints of an older version have one track
                assert_eq!(are_in(&path), is_apart);
                assert!((decode_audio_file(&path).unwrap().duration_seconds - 60.0).abs() < 0.3);
                if is_apart {
                    check(&decoded(&path), &[(5.0, true), (27.0, true), (31.0, false), (57.0, false)]);
                }
            }
        }

        #[tokio::test]
        async fn what_waits_for_the_disk_is_only_the_mix() {
            let (microphone, system) = call();
            let (dir, mut saver) = saver();
            let checkpoints = dir.path().join(".checkpoints");
            let all: Vec<AudioChunk> = chunks(&microphone, &system, true).collect();
            // The disk is full when the second checkpoint should be written, and has space again for the third one
            for (index, chunk) in all.into_iter().enumerate() {
                if index == 60 {
                    std::fs::rename(&checkpoints, dir.path().join("away")).unwrap();
                }
                let result = saver.add_chunk(chunk);
                assert_eq!(result.is_err(), index == 99, "{index}");
                if index == 99 {
                    assert!(saver.checkpoint_buffer.iter().all(|part| part.apart.is_none()));
                    std::fs::rename(dir.path().join("away"), &checkpoints).unwrap();
                }
            }
            let sounds = decoded(&saver.finalize().await.unwrap());
            check(&sounds, &[(5.0, true), (27.0, true), (62.0, true), (77.0, true)]);
            let second = 31 * RATE..58 * RATE;
            assert!(loudness(&sounds[0][second.clone()]) > 0.05);
            assert!(loudness(&sounds[2][second]) < 0.0001);
        }
    }

    #[tokio::test]
    async fn test_empty_recording() {
        let temp_dir = tempdir().unwrap();
        let meeting_folder = temp_dir.path().join("Empty_Test");
        std::fs::create_dir_all(&meeting_folder).unwrap();
        std::fs::create_dir_all(meeting_folder.join(".checkpoints")).unwrap();

        let mut saver = IncrementalAudioSaver::new(
            meeting_folder.clone(),
            48000
        ).unwrap();

        // Try to finalize without adding any chunks
        let result = saver.finalize().await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("No audio checkpoints"));
    }
}
