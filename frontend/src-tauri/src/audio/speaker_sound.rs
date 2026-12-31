//! The sound in which each speaker of a finished meeting is heard best, for the comparison of voices.
//!
//! In a call the microphone and the computer are apart, see `tracks`: the others are heard in the sound of the computer, the
//! user in what the microphone has without their echo. Everybody else is in the mix.

use super::checkpoints;
use super::decoder::decode_audio_file;
use super::retranscription::{find_audio_file, is_imported};
use super::tracks::Tracks;
use super::vad::SpeechSegment;
use crate::diarization::assign::{by_side, UNKNOWN};
use crate::diarization::user::Call;
use crate::diarization::{Cancelled, Turn};
use anyhow::{anyhow, Result};
use std::collections::BTreeSet;
use std::path::Path;

/// For the user
pub(crate) const NO_RECORDING: &str = "The recording of this meeting is not there any more.";

/// For the user, if there is no file with the sound of a meeting
pub(crate) fn why_no_sound(folder: &Path) -> &'static str {
    if checkpoints::are_left(folder) { checkpoints::IN_PARTS } else { NO_RECORDING }
}

/// At 16 kHz and with the times of the lines. An hour of one sound is 230 MB.
pub struct MeetingSound {
    /// And who is heard in each of them
    sounds: Vec<(BTreeSet<String>, Vec<f32>)>,
}

impl MeetingSound {
    /// `lines`: all of the meeting. Takes long and blocks. The error is `Cancelled` if somebody has cancelled it.
    pub fn read(folder: &Path, lines: Vec<Turn>, cancelled: &dyn Fn() -> bool) -> Result<Self> {
        let go_on = || if cancelled() { Err(Cancelled) } else { Ok(()) };
        go_on()?;
        // Not the error itself: it has the path, and with it the title of the meeting
        let file = find_audio_file(folder).map_err(|_| anyhow!(why_no_sound(folder)))?;
        let decoded = decode_audio_file(&file)?;
        go_on()?;
        let mix = decoded.to_whisper_format();
        drop(decoded);
        go_on()?;
        let tracks = read_tracks(folder, &file);
        go_on()?;
        let call = match tracks {
            Some(tracks) => find_call(&mix, tracks, cancelled)?,
            None => None,
        };
        go_on()?;
        let sounds = match call {
            Some(call) => {
                drop(mix);
                sides(call, lines)
            }
            None => vec![(speakers(&lines), mix)],
        };
        Ok(Self { sounds })
    }

    /// The sound in which this speaker is heard. Nothing if the lines have nobody with this key, or if there is no voice at
    /// the times of these lines.
    pub fn of(&self, key: &str) -> Option<&[f32]> {
        self.sounds.iter().find(|(speakers, _)| speakers.contains(key)).map(|(_, sound)| sound.as_slice())
    }

    /// Like `of`, if nobody else is listened to: that of the other side does not stay in memory.
    pub fn only_of(self, key: &str) -> Option<Vec<f32>> {
        self.sounds.into_iter().find(|(speakers, _)| speakers.contains(key)).map(|(_, sound)| sound)
    }
}

/// The microphone and the computer apart, if this file in the folder of a meeting has them. Without them everybody is heard in
/// the mix.
pub(super) fn read_tracks(folder: &Path, file: &Path) -> Option<Tracks> {
    if is_imported(folder) {
        return None;
    }
    Tracks::read(file).unwrap_or_else(|e| {
        log::warn!("The second track of the recording cannot be read: {}", e);
        None
    })
}

/// Both sides of a call in their own sounds, or nothing if it is none. The error is `Cancelled`.
pub(super) fn find_call(mix: &[f32], tracks: Tracks, cancelled: &dyn Fn() -> bool) -> Result<Option<Call>> {
    Call::find(mix, tracks, cancelled).or_else(|e| {
        if e.is::<Cancelled>() {
            return Err(e);
        }
        log::warn!("The mixed sound is used, because the sides of the call were not found: {}", e);
        Ok(None)
    })
}

/// The user and the others of a call, each with the sound of this side. Nothing of a side on which nobody is known.
fn sides(call: Call, lines: Vec<Turn>) -> Vec<(BTreeSet<String>, Vec<f32>)> {
    let times = |parts: &[SpeechSegment]| -> Vec<_> {
        parts.iter().map(|part| (part.start_timestamp_ms / 1000.0, part.end_timestamp_ms / 1000.0)).collect()
    };
    let Call { user: own, others: theirs, system } = call;
    let (of_user, of_others) = by_side(lines, &times(&own), &times(&theirs));
    // They are in the sound of the system too
    drop(theirs);
    let seconds = |lines: &[Turn], key: &str| -> f64 {
        lines.iter().filter(|line| line.key == key).map(|line| line.end_s - line.start_s).sum()
    };
    // A line at which only the other side says something is with that side, whoever speaks in it
    let (user, others): (BTreeSet<_>, BTreeSet<_>) =
        (&speakers(&of_user) | &speakers(&of_others)).into_iter().partition(|key| seconds(&of_user, key) > seconds(&of_others, key));
    let mut sounds = Vec::new();
    if !user.is_empty() {
        sounds.push((user, in_their_places(own, system.len())));
    }
    if !others.is_empty() {
        sounds.push((others, system));
    }
    sounds
}

fn speakers(lines: &[Turn]) -> BTreeSet<String> {
    lines.iter().filter(|line| line.key != UNKNOWN).map(|line| line.key.clone()).collect()
}

/// Silence of this length with the parts in it, so that a second of the meeting is the same second here
fn in_their_places(parts: Vec<SpeechSegment>, length: usize) -> Vec<f32> {
    let mut sound = vec![0.0; length];
    for part in parts {
        let start = ((part.start_timestamp_ms * 16.0).round() as usize).min(length);
        let end = (start + part.samples.len()).min(length);
        sound[start..end].copy_from_slice(&part.samples[..end - start]);
    }
    sound
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::encode::{encode_single_audio, encode_with_tracks};
    use crate::audio::ffmpeg::find_ffmpeg_path;
    use crate::audio::join::quiet;
    use crate::audio::tracks::made_up::{loudness, mix, silence, speech, RATE};
    use crate::diarization::user::tests::voice;

    fn lines(lines: &[(&str, f64, f64)]) -> Vec<Turn> {
        lines.iter().map(|&(key, start_s, end_s)| Turn { start_s, end_s, key: key.to_string() }).collect()
    }

    /// The seconds of a sound at 16 kHz
    fn part(sound: &[f32], start: f64, end: f64) -> &[f32] {
        &sound[(start * 16_000.0) as usize..(end * 16_000.0) as usize]
    }

    /// A file as the recorder writes it, with both sounds next to the mix
    fn with_tracks(folder: &Path, microphone: &[f32], system: &[f32]) {
        let mixed = mix(microphone, system);
        let data: Vec<f32> = mixed.iter().zip(microphone.iter().zip(system)).flat_map(|(mix, (a, b))| [*mix, *a, *b]).collect();
        encode_with_tracks(bytemuck::cast_slice(&data), RATE as u32, &folder.join("audio.mp4")).unwrap();
    }

    /// The recording of a call at its own rate. The microphone also hears the others from loudspeakers.
    fn record_a_call(folder: &Path) {
        let recorded = |sound: Vec<f32>| sound.into_iter().flat_map(|sample| [sample; 3]).collect::<Vec<_>>();
        let system = recorded(voice(12, 205.0, 0.05, &[(3.5, 5.5), (6.5, 8.0)]));
        let user = recorded(voice(12, 120.0, 0.05, &[(0.5, 2.5), (9.0, 11.0)]));
        let echo = |i: usize| i.checked_sub(RATE / 10).map_or(0.0, |i| 0.3 * system[i]);
        let microphone: Vec<f32> = user.iter().enumerate().map(|(i, sample)| sample + echo(i)).collect();
        with_tracks(folder, &microphone, &system);
    }

    /// The user is spk_1
    fn lines_of_the_call() -> Vec<Turn> {
        lines(&[("spk_1", 0.5, 2.5), ("spk_0", 3.5, 5.5), ("spk_2", 6.5, 8.0), ("spk_1", 9.0, 11.0), (UNKNOWN, 11.2, 11.8)])
    }

    #[test]
    fn the_user_is_heard_without_the_others() {
        let dir = tempfile::tempdir().unwrap();
        record_a_call(dir.path());
        let sound = MeetingSound::read(dir.path(), lines_of_the_call(), &|| false).unwrap();
        let user = sound.of("spk_1").unwrap();
        assert!(part(user, 4.0, 8.0).iter().all(|sample| *sample == 0.0));
        // And the times stay true
        assert!(loudness(part(user, 0.8, 2.2)) > 0.01 && loudness(part(user, 9.3, 10.7)) > 0.01);

        let others = sound.of("spk_0").unwrap();
        assert!(std::ptr::eq(others, sound.of("spk_2").unwrap()));
        assert!(loudness(part(others, 0.8, 2.2)) < 0.0005 && loudness(part(others, 9.3, 10.7)) < 0.0005);
        assert!(loudness(part(others, 3.8, 5.2)) > 0.01 && loudness(part(others, 6.8, 7.7)) > 0.01);
        assert_eq!(user.len(), others.len());
        assert!(sound.of(UNKNOWN).is_none() && sound.of("spk_3").is_none());

        for key in ["spk_0", "spk_1", "spk_2"] {
            let sound = MeetingSound { sounds: sound.sounds.clone() };
            let heard = sound.of(key).unwrap().to_vec();
            assert!(sound.only_of(key).unwrap() == heard, "{key}");
        }
        assert!(sound.only_of(UNKNOWN).is_none());
    }

    #[test]
    fn a_side_without_a_speaker_has_no_sound() {
        let part = |start: usize, end: usize| SpeechSegment {
            samples: vec![0.5; (end - start) * 16_000],
            start_timestamp_ms: start as f64 * 1000.0,
            end_timestamp_ms: end as f64 * 1000.0,
            confidence: 0.9,
        };
        let sounds = |spoken: &[(&str, f64, f64)]| -> Vec<(Vec<String>, usize)> {
            let call = Call { user: vec![part(1, 3)], others: vec![part(4, 8)], system: vec![0.1; 10 * 16_000] };
            sides(call, lines(spoken)).into_iter().map(|(speakers, sound)| (speakers.into_iter().collect(), sound.len())).collect()
        };
        let all = 10 * 16_000;
        assert_eq!(sounds(&[("spk_0", 1.0, 3.0), ("spk_1", 4.0, 8.0)]), [(vec!["spk_0".into()], all), (vec!["spk_1".into()], all)]);
        // One line of a speaker can be at the time of the other side
        assert_eq!(sounds(&[("spk_0", 1.5, 2.0), ("spk_0", 4.0, 8.0)]), [(vec!["spk_0".into()], all)]);
        assert_eq!(sounds(&[("spk_0", 1.0, 3.0), ("spk_1", 8.5, 9.0)]), [(vec!["spk_0".into()], all)]);
        assert!(sounds(&[(UNKNOWN, 1.0, 8.0)]).is_empty());
    }

    /// Whether all of them are heard in the same sound, that of the whole file
    fn has_only_the_mix(sound: &MeetingSound, seconds: f64) -> bool {
        let (one, other) = (sound.of("spk_0").unwrap(), sound.of("spk_1").unwrap());
        std::ptr::eq(one, other) && (one.len() as f64 / 16_000.0 - seconds).abs() < 0.1 && sound.of(UNKNOWN).is_none()
    }

    #[test]
    fn a_meeting_without_tracks_has_one_sound() {
        let dir = tempfile::tempdir().unwrap();
        let sound = [speech(4.0, 1), silence(1.0), speech(4.0, 2)].concat();
        encode_single_audio(bytemuck::cast_slice(&sound), RATE as u32, 1, &dir.path().join("audio.mp4")).unwrap();
        let meeting = lines(&[("spk_0", 0.0, 4.0), (UNKNOWN, 4.0, 5.0), ("spk_1", 5.0, 9.0)]);
        let sound = MeetingSound::read(dir.path(), meeting, &|| false).unwrap();
        assert!(has_only_the_mix(&sound, 9.0));
        let everybody = sound.of("spk_0").unwrap();
        assert!(loudness(part(everybody, 0.5, 3.5)) > 0.05 && loudness(part(everybody, 5.5, 8.5)) > 0.05);
    }

    #[test]
    fn an_imported_file_has_one_sound() {
        let dir = tempfile::tempdir().unwrap();
        record_a_call(dir.path());
        // Somebody has sent it, so its microphone is not that of the user
        std::fs::write(dir.path().join("metadata.json"), r#"{"source": "import"}"#).unwrap();
        let sound = MeetingSound::read(dir.path(), lines_of_the_call(), &|| false).unwrap();
        assert!(has_only_the_mix(&sound, 12.0));
    }

    #[test]
    fn a_second_track_that_cannot_be_read_leaves_the_mix() {
        let dir = tempfile::tempdir().unwrap();
        // Symphonia does not know Opus
        let output = quiet(&find_ffmpeg_path().unwrap())
            .args(["-f", "lavfi", "-i", "sine=duration=3:sample_rate=48000", "-map", "0:a", "-map", "0:a"])
            .args(["-c:a:0", "aac", "-c:a:1", "opus", "-strict", "-2", "-metadata:s:a:1", "handler_name=Microphone and system"])
            .arg(dir.path().join("audio.mp4"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert!(Tracks::read(&dir.path().join("audio.mp4")).is_err());
        let sound = MeetingSound::read(dir.path(), lines(&[("spk_0", 0.0, 1.0), ("spk_1", 1.0, 3.0)]), &|| false).unwrap();
        assert!(has_only_the_mix(&sound, 3.0));
    }

    #[test]
    fn it_can_be_cancelled_between_all_steps() {
        let dir = tempfile::tempdir().unwrap();
        encode_single_audio(bytemuck::cast_slice(&speech(1.0, 3)), RATE as u32, 1, &dir.path().join("audio.mp4")).unwrap();
        let read = |after: usize| {
            let asked = std::cell::Cell::new(0);
            MeetingSound::read(dir.path(), lines(&[("spk_0", 0.0, 1.0)]), &|| asked.replace(asked.get() + 1) >= after)
        };
        // Before anything is read, after the file, the mix, the tracks, and the sides of a call
        for after in 0..5 {
            assert!(read(after).is_err_and(|e| e.is::<Cancelled>()), "{after}");
        }
        assert!(read(5).is_ok());
        // It is not taken for a meeting without a call
        let silent = vec![0.0; 16_000];
        let tracks = || Tracks { microphone: silent.clone(), system: silent.clone() };
        let find = |is_cancelled: bool| find_call(&silent, tracks(), &|| is_cancelled);
        assert!(find(true).is_err_and(|e| e.is::<Cancelled>()));
        assert!(find(false).is_ok_and(|call| call.is_none()));
    }

    #[test]
    fn nobody_is_told_where_the_recording_was() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Talk with Anna");
        let error = MeetingSound::read(&folder, Vec::new(), &|| false).err().unwrap();
        assert_eq!(error.to_string(), "The recording of this meeting is not there any more.");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("audio.mp4"), "No sound at all").unwrap();
        let error = MeetingSound::read(&folder, Vec::new(), &|| false).err().unwrap();
        assert!(!format!("{error:?}").contains("Anna"), "{error:?}");
    }
}
