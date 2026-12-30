//! The microphone and the sound of the computer apart, in the file of a meeting.
//!
//! The first track of the file is what everybody hears: both sounds mixed into one channel, as it always was. The
//! second track has the microphone on the left and the computer on the right. Players leave it alone, because it is
//! not enabled. Here it tells the user from the others and has the words of both, see `diarization::user`.
//!
//! Both tracks are encoded from the same samples and in pieces of the same length, so a moment has the same place in
//! both. A file has the second track only if both sounds were heard. Where it is silent although the mix is not,
//! nothing is known: that is the part of a joined meeting that had only the mix.

use super::decoder::decode_channel;
use super::ffmpeg::find_ffmpeg_path;
use super::join::quiet;
use anyhow::Result;
use std::path::Path;

/// The name of the second track. Other programs also write files with several tracks, with something else in them.
const NAME: &str = "Microphone and system";

/// For FFmpeg, after the options of the mix. Coded together, the two channels would leak into each other.
pub const OPTIONS: [&str; 12] = [
    "-b:a:1", "64k", "-aac_ms:a:1", "0", "-aac_is:a:1", "0", "-disposition:a:0", "default", "-disposition:a:1", "0",
    "-metadata:s:a:1", "handler_name=Microphone and system",
];

/// Both at 16 kHz and as long as the mix
#[derive(Debug, Clone)]
pub struct Tracks {
    pub microphone: Vec<f32>,
    pub system: Vec<f32>,
}

impl Tracks {
    /// `None` if the file has only the mix, for example because it is older or was imported
    pub fn read(path: &Path) -> Result<Option<Self>> {
        if !are_in(path) {
            return Ok(None);
        }
        // One after the other: a long meeting at the rate of the file takes much memory
        let channel = |index| decode_channel(path, 1, index).map(|audio| audio.to_whisper_format());
        Ok(Some(Self { microphone: channel(0)?, system: channel(1)? }))
    }
}

pub fn are_in(path: &Path) -> bool {
    let Some(ffmpeg) = find_ffmpeg_path() else { return false };
    let about = quiet(&ffmpeg).args(["-hide_banner", "-nostdin", "-i"]).arg(path).output();
    about.is_ok_and(|about| are_told(&String::from_utf8_lossy(&about.stderr)))
}

fn are_told(about: &str) -> bool {
    about.split("Stream #").skip(1).filter(|stream| stream.contains("Audio:")).nth(1).is_some_and(|stream| stream.contains(NAME))
}

/// Sounds for the tests of everything that writes or reads such files
#[cfg(test)]
pub(super) mod made_up {
    use super::*;

    pub const RATE: usize = 48_000;

    /// Something like speech: gliding tones with overtones, each `voice` with other ones, and short pauses
    pub fn speech(seconds: f64, voice: u32) -> Vec<f32> {
        let mut random = voice.wrapping_mul(2_654_435_761).max(1);
        let mut next = move || {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random as f32 / u32::MAX as f32
        };
        let count = (seconds * RATE as f64).round() as usize;
        let (mut samples, mut phase) = (Vec::with_capacity(count), 0.0f32);
        while samples.len() < count {
            let (length, loudness) = ((0.08 + 0.2 * next()) * RATE as f32, if next() < 0.15 { 0.0 } else { 0.1 + 0.2 * next() });
            let (from, to) = (150.0 + 250.0 * next(), 150.0 + 250.0 * next());
            for i in 0..length as usize {
                let part = i as f32 / length;
                phase = (phase + std::f32::consts::TAU * (from + (to - from) * part) / RATE as f32) % std::f32::consts::TAU;
                let sound: f32 = [1.0, 2.0, 3.0, 5.0].iter().map(|overtone| (phase * overtone).sin() / overtone).sum();
                samples.push(loudness * (part * std::f32::consts::PI).sin() * sound);
            }
        }
        samples.truncate(count);
        samples
    }

    pub fn silence(seconds: f64) -> Vec<f32> {
        vec![0.0; (seconds * RATE as f64).round() as usize]
    }

    /// As the pipeline does it
    pub fn mix(microphone: &[f32], system: &[f32]) -> Vec<f32> {
        microphone.iter().zip(system).map(|(a, b)| (a + b).clamp(-1.0, 1.0)).collect()
    }

    /// How many samples `late` is behind `sound`, and how much they are alike then: 1 is the same, 0 is something
    /// else. Half a second in the middle has to be enough.
    pub fn delay(sound: &[f32], late: &[f32]) -> (i32, f32) {
        const MOST: i32 = 2000;
        let middle = sound.len().min(late.len()) / 2;
        let (from, to) = (middle - RATE / 4, middle + RATE / 4);
        let energy = |samples: &[f32]| samples.iter().map(|sample| (sample * sample) as f64).sum::<f64>();
        let own = energy(&sound[from..to]);
        let likeness = |shift: i32| {
            let late = &late[(from as i32 + shift) as usize..(to as i32 + shift) as usize];
            let (same, other) = sound[from..to].iter().zip(late).fold((0.0, 0.0), |sum, (a, b)| (sum.0 + (a * b) as f64, sum.1 + (b * b) as f64));
            (same / (own * other).sqrt().max(1e-9)) as f32
        };
        (-MOST..=MOST).map(|shift| (shift, likeness(shift))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
    }

    /// The mix, the microphone and the system as they are in the file, at its rate
    pub fn decoded(path: &Path) -> [Vec<f32>; 3] {
        let mix = crate::audio::decoder::decode_audio_file(path).unwrap();
        assert_eq!((mix.channels, mix.sample_rate), (1, RATE as u32));
        [mix.samples, decode_channel(path, 1, 0).unwrap().samples, decode_channel(path, 1, 1).unwrap().samples]
    }

    /// What FFmpeg takes without any wish, as most players do: the track that is enabled
    pub fn played(path: &Path) -> Vec<u8> {
        let output = quiet(&find_ffmpeg_path().unwrap()).args(["-v", "error", "-nostdin", "-i"]).arg(path).args(["-f", "f32le", "-"]).output().unwrap();
        assert!(output.status.success());
        output.stdout
    }

    pub fn loudness(samples: &[f32]) -> f32 {
        crate::audio::sources::level(samples)
    }
}

#[cfg(test)]
mod tests {
    use super::made_up::*;
    use super::*;
    use std::path::PathBuf;

    fn file(folder: &Path, microphone: &[f32], system: &[f32]) -> PathBuf {
        let path = folder.join("audio.mp4");
        let data: Vec<f32> = mix(microphone, system).iter().zip(microphone.iter().zip(system)).flat_map(|(mix, (a, b))| [*mix, *a, *b]).collect();
        crate::audio::encode::encode_with_tracks(bytemuck::cast_slice(&data), RATE as u32, &path).unwrap();
        path
    }

    #[test]
    fn both_sounds_are_found_again_next_to_the_mix() {
        let dir = tempfile::tempdir().unwrap();
        // One after the other, and then together
        let microphone = [speech(4.0, 1), silence(4.0), speech(4.0, 2)].concat();
        let system = [silence(4.0), speech(4.0, 3), speech(4.0, 4)].concat();
        let path = file(dir.path(), &microphone, &system);
        let [mixed, left, right] = decoded(&path);
        assert_eq!((left.len(), right.len()), (mixed.len(), mixed.len()));
        let (first, second) = (RATE / 2..RATE * 7 / 2, RATE * 9 / 2..RATE * 15 / 2);
        // Nothing of one side is in the other one
        assert!(loudness(&left[first.clone()]) > 0.05 && loudness(&right[first.clone()]) < 0.0001);
        assert!(loudness(&right[second.clone()]) > 0.05 && loudness(&left[second.clone()]) < 0.0001);
        for (mixed, side) in [(&mixed[first.clone()], &left[first]), (&mixed[second.clone()], &right[second])] {
            let (samples, likeness) = delay(mixed, side);
            assert_eq!(samples, 0);
            assert!(likeness > 0.95, "{likeness}");
        }
        let tracks = Tracks::read(&path).unwrap().unwrap();
        let mix = crate::audio::decoder::decode_audio_file(&path).unwrap().to_whisper_format();
        assert_eq!((tracks.microphone.len(), tracks.system.len()), (mix.len(), mix.len()));
    }

    #[test]
    fn everybody_else_hears_the_mix_as_before() {
        let dir = tempfile::tempdir().unwrap();
        let (microphone, system) = (speech(5.0, 5), speech(5.0, 6));
        let path = file(dir.path(), &microphone, &system);
        let old = dir.path().join("old.mp4");
        crate::audio::encode::encode_single_audio(bytemuck::cast_slice(&mix(&microphone, &system)), RATE as u32, 1, &old).unwrap();
        assert!(played(&path) == played(&old), "It sounds different");
        assert!(crate::audio::decoder::decode_audio_file(&path).unwrap().samples == crate::audio::decoder::decode_audio_file(&old).unwrap().samples);
        assert!(!are_in(&old) && Tracks::read(&old).unwrap().is_none());
        // Both speak all the time here. In a call they take turns, see the tests of `incremental_saver`.
        let size = |path: &Path| std::fs::metadata(path).unwrap().len() as f64;
        assert!(size(&path) < 1.7 * size(&old), "{} {}", size(&path), size(&old));
    }

    #[test]
    fn tracks_of_other_programs_are_something_else() {
        let stream = |number: u32, kind: &str, name: &str| format!("  Stream #0:{number}(und): {kind}: x\n    Metadata:\n      handler_name    : {name}\n");
        let about = |streams: [String; 2]| streams.concat();
        assert!(are_told(&about([stream(0, "Audio", "SoundHandler"), stream(1, "Audio", NAME)])));
        assert!(!are_told(&about([stream(0, "Audio", "SoundHandler"), stream(1, "Audio", "Desktop")])));
        assert!(!are_told(&about([stream(0, "Video", "VideoHandler"), stream(1, "Audio", NAME)])));
        assert!(!are_told("No such file"));
        assert!(OPTIONS[11].ends_with(NAME));
    }
}
