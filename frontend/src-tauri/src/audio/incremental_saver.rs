use std::path::{Path, PathBuf};
use anyhow::{Result, anyhow};
use log::{info, warn, error};
use super::checkpoints;
use super::encode::{encode_single_audio, encode_with_tracks};
use super::recording_state::AudioChunk;
use super::retranscription::find_audio_file;
use serde::{Serialize, Deserialize};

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
    /// Why the last seconds are not in the recording
    lost_end: Option<anyhow::Error>,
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
            lost_end: None,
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

        // Generate checkpoint filename. Until it is whole it has another one: after a crash a damaged checkpoint would keep all
        // others from being joined
        let checkpoint_path = self.checkpoints_dir.join(checkpoints::name(self.checkpoint_count));
        let unfinished = checkpoint_path.with_extension("mp4.part");

        // FFmpeg does not write over a file
        let _ = std::fs::remove_file(&unfinished);

        // Encode and save checkpoint
        let encoded = if self.has_tracks {
            encode_with_tracks(bytemuck::cast_slice(&audio_data), self.sample_rate, &unfinished)
        } else {
            encode_single_audio(
                bytemuck::cast_slice(&audio_data),
                self.sample_rate,
                1,  // mono
                &unfinished
            )
        };
        encoded.and_then(|_| Ok(checkpoints::give_name(&unfinished, &checkpoint_path)?)).inspect_err(|_| {
            let _ = std::fs::remove_file(&unfinished);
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

    /// Finalize the recording: save final checkpoint, merge all checkpoints, cleanup. Without the final checkpoint, for which
    /// there can be no room, the others are merged, see `lost_end`.
    ///
    /// Returns the path to the final merged audio.mp4 file. After an error the checkpoints are still there.
    pub async fn finalize(&mut self) -> Result<PathBuf> {
        info!("Finalizing incremental recording...");

        self.lost_end = self.save_rest().inspect_err(|e| error!("The end of the recording is lost: {:#}", e)).err();

        if self.checkpoint_count == 0 {
            return Err(anyhow!("No audio checkpoints to merge - recording may have failed"));
        }
        let count = checkpoints::parts(&self.meeting_folder)?.len();
        if count != self.checkpoint_count as usize {
            return Err(anyhow!("Checkpoint files missing: {} of {} are there", count, self.checkpoint_count));
        }

        // Without a call the second track would tell nothing
        if checkpoints::settle(&self.meeting_folder, self.heard == [true; 2])? && self.lost_end.is_none() {
            self.lost_end = Some(checkpoints::CutOff.into());
        }

        info!("Finalized recording");

        Ok(self.meeting_folder.join("audio.mp4"))
    }

    /// Why the end of the recording could not be saved. Known after `finalize`
    pub fn lost_end(&self) -> Option<&anyhow::Error> {
        self.lost_end.as_ref()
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
    pub status: String, // "success" | "partial" (without its end) | "failed" | "none"
    pub chunk_count: u32,
    pub estimated_duration_seconds: f64,
    pub audio_file_path: Option<String>,
    pub message: String,
}

/// Recover audio from checkpoint files, which stay until `cleanup_checkpoints`
/// This is called by the transcript recovery system to merge audio chunks after a crash
#[tauri::command]
pub async fn recover_audio_from_checkpoints(
    meeting_folder: String,
    _sample_rate: u32
) -> Result<AudioRecoveryStatus, String> {
    info!("Starting audio recovery");
    let folder = PathBuf::from(&meeting_folder);
    checkpoints::in_turn(move || Ok(recover(&folder))).await.map_err(|e| e.to_string())
}

fn recover(folder: &Path) -> AudioRecoveryStatus {
    let parts = checkpoints::parts(folder);
    let chunk_count = parts.as_ref().map_or(0, Vec::len) as u32;
    let recovered = |status: &str, file: Option<PathBuf>, message: String| AudioRecoveryStatus {
        status: status.to_string(),
        chunk_count,
        estimated_duration_seconds: chunk_count as f64 * 30.0, // 30 seconds per chunk
        audio_file_path: file.map(|file| file.to_string_lossy().into_owned()),
        message,
    };
    if chunk_count == 0 && parts.is_ok() {
        // Tandem can have ended after the end of the recording, but before the meeting was saved
        return match find_audio_file(folder) {
            Ok(file) => recovered("success", Some(file), "The recording is whole".to_string()),
            Err(_) => recovered("none", None, "No audio checkpoint files found".to_string()),
        };
    }
    // Both tracks, if there are two
    match parts.and_then(|_| checkpoints::join(folder, true)) {
        Ok(joined) if joined.lacks_end => recovered("partial", Some(joined.file), checkpoints::without_end(&checkpoints::CutOff.into())),
        Ok(checkpoints::Joined { file, .. }) => recovered("success", Some(file), format!("Successfully recovered {} audio chunks", chunk_count)),
        Err(e) => {
            error!("The sound of an interrupted recording was not recovered: {:#}", e);
            recovered("failed", None, checkpoints::not_joined("The sound of the recording", checkpoints::because(&e)))
        }
    }
}

/// Clean up checkpoint files after successful recovery
/// This command is called by the frontend after successful save. It refuses to delete the only sound.
#[tauri::command]
pub async fn cleanup_checkpoints(meeting_folder: String) -> Result<(), String> {
    info!("Cleaning up checkpoints");
    let folder = PathBuf::from(&meeting_folder);
    checkpoints::in_turn(move || checkpoints::remove(&folder)).await.map_err(|e| format!("Failed to remove checkpoints: {}", e))
}

/// Check if a meeting folder has audio checkpoint files
/// Returns true if .checkpoints/ directory exists and contains them
#[tauri::command]
pub async fn has_audio_checkpoints(meeting_folder: String) -> Result<bool, String> {
    let parts = checkpoints::parts(Path::new(&meeting_folder)).map_err(|e| format!("Failed to read checkpoints directory: {}", e))?;
    Ok(!parts.is_empty())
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

    /// What stays of a recording that could not be finished
    mod parts {
        use super::*;
        use crate::audio::checkpoints::made_up::{damage, part, record};
        use crate::audio::decoder::decode_audio_file;

        async fn recover(folder: &Path) -> AudioRecoveryStatus {
            recover_audio_from_checkpoints(folder.to_string_lossy().into(), 48000).await.unwrap()
        }

        fn sound_of(folder: &Path) -> f64 {
            decode_audio_file(&find_audio_file(folder).unwrap()).unwrap().duration_seconds
        }

        #[tokio::test]
        async fn a_damaged_part_deletes_nothing() {
            let dir = tempdir().unwrap();
            let folder = dir.path();
            let place = || folder.to_string_lossy().into_owned();
            record(folder, 3);
            // FFmpeg fails only without the first part. It leaves out the others, and calls that a success.
            for (number, length) in [(0, 0), (0, 20_000), (1, 0), (1, 20_000)] {
                let whole = std::fs::read(part(folder, number)).unwrap();
                std::fs::write(part(folder, number), if length == 0 { b"No sound" } else { &whole[..length] }).unwrap();
                let recovered = recover(folder).await;
                assert_eq!((recovered.status.as_str(), recovered.audio_file_path), ("failed", None), "{number} {length}");
                assert_eq!(recovered.message, "The sound of the recording could not be put together. Its parts are kept in the folder of the meeting, and Tandem tries again when the meeting is opened.");
                // Nothing that looks like the recording, and also a wrong wish does not delete the parts
                assert!(find_audio_file(folder).is_err());
                assert!(cleanup_checkpoints(place()).await.is_err());
                assert!((0..3).all(|number| part(folder, number).exists()) && has_audio_checkpoints(place()).await.unwrap());
                std::fs::write(part(folder, number), whole).unwrap();
            }
            assert_eq!(recover(folder).await.status, "success");
            assert!((sound_of(folder) - 9.0).abs() < 0.2, "{}", sound_of(folder));
            // Until the meeting is saved
            assert!(part(folder, 0).exists());
            cleanup_checkpoints(place()).await.unwrap();
            assert!(!folder.join(".checkpoints").exists() && !has_audio_checkpoints(place()).await.unwrap());
            // After a crash before it was saved
            assert_eq!(recover(folder).await.status, "success");
        }

        const NO_END: &str = "The end of the sound could not be saved. The rest is in the recording. What is left of the end is in the folder of the meeting.";

        #[tokio::test]
        async fn only_the_last_part_can_be_left_out() {
            // Empty, zeros, no sound, and cut off in the table or in the sound: after a power failure, or by an older version
            let ends: [fn(Vec<u8>) -> Vec<u8>; 5] = [
                |_| Vec::new(), |whole| vec![0; whole.len()], |_| b"No sound".to_vec(), |whole| whole[..300].to_vec(), |whole| whole[..whole.len() - 1].to_vec(),
            ];
            for (index, end) in ends.into_iter().enumerate() {
                let dir = tempdir().unwrap();
                let folder = dir.path();
                record(folder, 3);
                std::fs::write(part(folder, 2), end(std::fs::read(part(folder, 2)).unwrap())).unwrap();
                // Twice: Tandem can end before the meeting is saved
                for _ in 0..2 {
                    let recovered = recover(folder).await;
                    assert_eq!((recovered.status.as_str(), recovered.message.as_str()), ("partial", NO_END), "{index}");
                    assert!((sound_of(folder) - 6.0).abs() < 0.2 && part(folder, 2).exists(), "{index}");
                }
                cleanup_checkpoints(folder.to_string_lossy().into()).await.unwrap();
                assert!(!folder.join(".checkpoints").exists() && folder.join("audio.mp4").exists());
                assert!(folder.join("end-of-the-sound.mp4").exists() && !has_audio_checkpoints(folder.to_string_lossy().into()).await.unwrap());
            }
        }

        #[tokio::test]
        async fn the_only_part_is_never_left_out() {
            let dir = tempdir().unwrap();
            record(dir.path(), 1);
            damage(dir.path(), 0);
            assert_eq!(recover(dir.path()).await.status, "failed");
            assert!(cleanup_checkpoints(dir.path().to_string_lossy().into()).await.is_err() && part(dir.path(), 0).exists());
        }

        #[cfg(unix)]
        #[tokio::test]
        async fn a_last_part_that_cannot_be_read_now_is_not_a_damaged_one() {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempdir().unwrap();
            record(dir.path(), 2);
            let allow = |mode| std::fs::set_permissions(part(dir.path(), 1), PermissionsExt::from_mode(mode)).unwrap();
            allow(0o000);
            let recovered = recover(dir.path()).await;
            allow(0o600);
            assert_eq!(recovered.status, "failed");
            assert_eq!(recover(dir.path()).await.status, "success");
            assert!((sound_of(dir.path()) - 6.0).abs() < 0.2);
        }

        #[tokio::test]
        async fn at_the_end_of_a_recording_a_damaged_last_part_is_told() {
            let dir = tempdir().unwrap();
            let mut saver = recorder(dir.path());
            saver.save_rest().unwrap();
            damage(dir.path(), 2);
            assert!(saver.finalize().await.is_ok() && saver.lost_end().is_some());
            assert!((sound_of(dir.path()) - 60.0).abs() < 0.3);
        }

        #[cfg(unix)]
        #[tokio::test]
        async fn a_part_that_has_not_reached_the_disk_is_none() {
            use crate::audio::checkpoints::made_up::BROKEN_DISK;
            let dir = tempdir().unwrap();
            let mut saver = recorder(dir.path());
            // Ten seconds are in the memory, and after twenty more it is time for the next part
            let chunk = || AudioChunk { data: vec![0.5; 48000 * 10], sample_rate: 48000, timestamp: 0.0, chunk_id: 0, device_type: DeviceType::Microphone, source: None, apart: None };
            saver.add_chunk(chunk()).unwrap();
            BROKEN_DISK.set(Some(libc::EIO));
            assert!(saver.add_chunk(chunk()).is_err());
            BROKEN_DISK.set(None);
            assert_eq!(saver.checkpoint_count, 2);
            assert_eq!(checkpoints::parts(dir.path()).unwrap().len(), 2);
            assert!(!part(dir.path(), 2).with_extension("mp4.part").exists());
            assert!(saver.finalize().await.is_ok() && saver.lost_end().is_none());
            assert!((sound_of(dir.path()) - 90.0).abs() < 0.3, "{}", sound_of(dir.path()));
        }

        #[tokio::test]
        async fn a_leftover_does_not_keep_the_end_from_being_saved() {
            let dir = tempdir().unwrap();
            let mut saver = recorder(dir.path());
            std::fs::write(part(dir.path(), 2).with_extension("mp4.part"), "x").unwrap();
            assert!(saver.finalize().await.is_ok() && saver.lost_end().is_none());
            assert!((sound_of(dir.path()) - 70.0).abs() < 0.3);
        }

        #[tokio::test]
        async fn every_title_can_be_a_folder() {
            let dir = tempdir().unwrap();
            for title in ["Anna's plan", "C# and 100% of it", "Встреча 'А'"] {
                let folder = dir.path().join(title);
                record(&folder, 2);
                assert_eq!(recover(&folder).await.status, "success", "{title}");
                assert!((sound_of(&folder) - 6.0).abs() < 0.2, "{title}");
            }
        }

        /// A recorder that has saved two parts, and has ten seconds in the memory
        fn recorder(folder: &Path) -> IncrementalAudioSaver {
            std::fs::create_dir(folder.join(".checkpoints")).unwrap();
            let mut saver = IncrementalAudioSaver::new(folder.to_path_buf(), 48000).unwrap();
            for _ in 0..7 {
                let data = vec![0.5; 48000 * 10];
                saver.add_chunk(AudioChunk { data, sample_rate: 48000, timestamp: 0.0, chunk_id: 0, device_type: DeviceType::Microphone, source: None, apart: None }).unwrap();
            }
            saver
        }

        #[tokio::test]
        async fn at_the_end_the_parts_go_only_after_the_recording_is_whole() {
            let dir = tempdir().unwrap();
            let folder = dir.path();
            let mut saver = recorder(folder);
            let whole = damage(folder, 1);
            assert!(saver.finalize().await.is_err());
            assert!(find_audio_file(folder).is_err());
            assert!((0..3).all(|number| part(folder, number).exists()));
            std::fs::write(part(folder, 1), whole).unwrap();
            assert_eq!(recover(folder).await.status, "success");
            assert!((sound_of(folder) - 70.0).abs() < 0.3, "{}", sound_of(folder));
        }

        #[tokio::test]
        async fn without_its_end_the_rest_is_joined() {
            let dir = tempdir().unwrap();
            let folder = dir.path();
            let mut saver = recorder(folder);
            // Something is where the last part should be written
            std::fs::create_dir(part(folder, 2).with_extension("mp4.part")).unwrap();
            assert!(saver.finalize().await.is_ok() && saver.lost_end().is_some());
            assert!((sound_of(folder) - 60.0).abs() < 0.3, "{}", sound_of(folder));
            assert!(!folder.join(".checkpoints").exists());
        }

        #[tokio::test]
        async fn what_a_crash_has_cut_off_does_not_keep_the_rest_from_being_joined() {
            let dir = tempdir().unwrap();
            record(dir.path(), 2);
            std::fs::write(part(dir.path(), 2).with_extension("mp4.part"), "x").unwrap();
            let recovered = recover(dir.path()).await;
            assert_eq!((recovered.status.as_str(), recovered.chunk_count), ("success", 2));
            assert!((sound_of(dir.path()) - 6.0).abs() < 0.2);
            cleanup_checkpoints(dir.path().to_string_lossy().into()).await.unwrap();
            assert!(!dir.path().join(".checkpoints").exists());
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
