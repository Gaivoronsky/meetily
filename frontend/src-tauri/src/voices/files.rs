//! The clips of the samples: `voices/<id>.wav` in the folder with the data. Their names say nothing about anybody.

use crate::audio::encode::{wav, wav_header};
use std::fs::{DirEntry, File};
use std::io::{Error, ErrorKind, Read, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const PREFIX: &str = "voice-";
/// Of `wav_header`
const HEADER: usize = 44;
/// The bytes of 8 seconds
const BEGINNING: u64 = 8 * 16_000 * 2;
/// Some file systems count only every other second, so a file can look so much older than it is.
const INEXACT: Duration = Duration::from_secs(2);

pub fn new_id() -> String {
    format!("{PREFIX}{}", uuid::Uuid::new_v4().simple())
}

/// An ID becomes the name of a file, so it must not be able to lead anywhere else.
pub fn is_id(text: &str) -> bool {
    let is_digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    text.strip_prefix(PREFIX).is_some_and(|number| number.len() == 32 && number.bytes().all(is_digit))
}

fn folder(dir: &Path) -> PathBuf {
    dir.join("voices")
}

/// Where the clip of a sample is, or an error if this is no ID
pub fn path(dir: &Path, id: &str) -> Result<PathBuf> {
    if !is_id(id) {
        return Err(Error::new(ErrorKind::InvalidInput, "This is not the ID of a sample"));
    }
    Ok(folder(dir).join(format!("{id}.wav")))
}

/// The sound has 16 kHz. Comes before the row, and whoever cannot save the row removes the clip. There is no temporary
/// file: if the app ends here, what is left has a name that `sweep` knows.
pub fn save(dir: &Path, id: &str, samples: &[f32]) -> Result<()> {
    let path = path(dir, id)?;
    // Only this folder, and not `dir`: that can be on a disk that is away
    std::fs::create_dir(folder(dir)).or_else(|e| if e.kind() == ErrorKind::AlreadyExists { Ok(()) } else { Err(e) })?;
    std::fs::write(&path, wav(samples)).inspect_err(|_| {
        // A full disk has taken only a part of it
        let _ = std::fs::remove_file(&path);
    })
}

/// All of a clip, as a WAV
pub fn whole(dir: &Path, id: &str) -> Result<Vec<u8>> {
    read(dir, id, u64::MAX)
}

/// So much of a clip that somebody can tell whose voice it is, as a WAV of its own
pub fn beginning(dir: &Path, id: &str) -> Result<Vec<u8>> {
    read(dir, id, HEADER as u64 + BEGINNING)
}

/// The sound of a clip, with 16 kHz. The decoder for recordings could read it too, but if it fails, FFmpeg writes a copy of
/// the sound into another file.
pub fn samples(dir: &Path, id: &str) -> Result<Vec<f32>> {
    let clip = whole(dir, id)?;
    Ok(clip[HEADER..].as_chunks::<2>().0.iter().map(|sample| i16::from_le_bytes(*sample) as f32 / 32768.0).collect())
}

/// So many bytes at most, with a header that fits them
fn read(dir: &Path, id: &str, most: u64) -> Result<Vec<u8>> {
    let mut clip = Vec::new();
    File::open(path(dir, id)?)?.take(most).read_to_end(&mut clip)?;
    let (header, samples) = clip.split_at(HEADER.min(clip.len()));
    let samples = samples.as_chunks::<2>().0.as_flattened();
    let own = wav_header(16_000, samples.len() as u32);
    // All but the two sizes. Anything else would be a loud noise
    let is_ours = [0..4, 8..HEADER - 4].into_iter().all(|fixed| header.get(fixed.clone()) == own.get(fixed));
    if !is_ours || samples.is_empty() {
        return Err(Error::new(ErrorKind::InvalidData, "This is not a clip"));
    }
    Ok([&own[..], samples].concat())
}

/// Not into the Trash. What cannot be removed now is found by `sweep` at the next start.
pub fn remove(dir: &Path, ids: &[String]) {
    for id in ids {
        match path(dir, id).and_then(std::fs::remove_file) {
            Err(e) if e.kind() != ErrorKind::NotFound => log::warn!("The clip of the sample {} is still there: {}", id, e),
            _ => {}
        }
    }
}

/// Removes the clips of samples that are not known, for example if the app has ended while it deleted or saved one.
/// `since` is a time before `known` was read: a clip that was written later can still get its row.
pub fn sweep(dir: &Path, known: &[String], since: SystemTime) {
    // Nothing was saved yet, or the disk is away
    let Ok(files) = std::fs::read_dir(folder(dir)) else { return };
    let written = |file: &DirEntry| file.metadata().and_then(|about| about.modified()).ok();
    let is_old = |file: &DirEntry| written(file).and_then(|written| since.duration_since(written).ok()).is_some_and(|age| age > INEXACT);
    let id_of = |file: DirEntry| Some(file.file_name().to_str()?.strip_suffix(".wav").filter(|id| is_id(id))?.to_string());
    let unknown: Vec<String> = files.flatten().filter(is_old).filter_map(id_of).filter(|id| !known.contains(id)).collect();
    remove(dir, &unknown);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "voice-0123456789abcdef0123456789abcdef";
    const OTHER: &str = "voice-ffffffffffffffffffffffffffffffff";

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(dir.join("voices")).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_clip_can_be_read_again_until_it_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let samples: Vec<f32> = (0..16_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        save(dir.path(), ONE, &samples).unwrap();
        save(dir.path(), OTHER, &samples).unwrap();
        // Nothing else is left there
        assert_eq!(names(dir.path()), [ONE, OTHER].map(|id| format!("{id}.wav")));
        let read = crate::audio::decoder::decode_audio_file(&path(dir.path(), ONE).unwrap()).unwrap();
        assert_eq!((read.sample_rate, read.channels), (16_000, 1));
        assert!(read.samples.len() == samples.len() && read.samples.iter().zip(&samples).all(|(a, b)| (a - b).abs() < 0.001));
        // The same numbers without the decoder
        assert!(super::samples(dir.path(), ONE).unwrap() == read.samples);
        // One that is not there is no reason to stop
        remove(dir.path(), &["voice-00000000000000000000000000000000", ONE].map(String::from));
        assert_eq!(names(dir.path()), [format!("{OTHER}.wav")]);
    }

    #[test]
    fn a_clip_or_its_beginning_is_a_whole_sound() {
        let dir = tempfile::tempdir().unwrap();
        let samples = |seconds: usize| (0..seconds * 16_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect::<Vec<f32>>();
        for (seconds, played) in [(3, 3), (8, 8), (30, 8)] {
            save(dir.path(), ONE, &samples(seconds)).unwrap();
            assert!(beginning(dir.path(), ONE).unwrap() == wav(&samples(played)), "{seconds}");
            assert!(whole(dir.path(), ONE).unwrap() == wav(&samples(seconds)), "{seconds}");
        }
        // Half a sample is missing at the end
        let clip = path(dir.path(), ONE).unwrap();
        let file = wav(&samples(3));
        std::fs::write(&clip, &file[..file.len() - 1]).unwrap();
        assert!(beginning(dir.path(), ONE).unwrap() == wav(&samples(3)[..3 * 16_000 - 1]));
        for damaged in [&b""[..], b"RIFF", &file[..44]] {
            std::fs::write(&clip, damaged).unwrap();
            assert!(beginning(dir.path(), ONE).is_err(), "{}", damaged.len());
        }
        // Not written by `save`
        let sound = &file[HEADER..];
        let other_rate = [&wav_header(8_000, sound.len() as u32)[..], sound].concat();
        let two_channels = [&file[..22], &[2], &file[23..]].concat();
        let no_wave = [&file[..8], b"AVI ", &file[12..]].concat();
        for (name, other) in [("another rate", other_rate), ("two channels", two_channels), ("no wave", no_wave), ("only sound", sound.to_vec()), ("zeros", vec![0; 1000])] {
            std::fs::write(&clip, other).unwrap();
            assert!(beginning(dir.path(), ONE).is_err() && whole(dir.path(), ONE).is_err() && super::samples(dir.path(), ONE).is_err(), "{name}");
        }
        // How long it is says the file itself
        std::fs::write(&clip, [&file[..4], &[0; 4], &file[8..40], &[0; 4], sound].concat()).unwrap();
        assert!(beginning(dir.path(), ONE).unwrap() == file);
        assert_eq!(beginning(dir.path(), OTHER).unwrap_err().kind(), ErrorKind::NotFound);
        assert_eq!(beginning(dir.path(), "../x").unwrap_err().kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn only_an_id_becomes_a_name_of_a_file() {
        let (id, other) = (new_id(), new_id());
        assert!(is_id(&id) && is_id(ONE) && id != other);
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("voices")).unwrap();
        let outside = dir.path().join("x.wav");
        std::fs::write(&outside, "x").unwrap();
        let long = format!("{ONE}0");
        for wrong in ["", "voice-", "../x", "voice-../x", "voice-0123456789ABCDEF0123456789ABCDEF", "person-0123456789abcdef0123456789abcdef", &long, &ONE[1..]] {
            assert!(!is_id(wrong) && path(dir.path(), wrong).is_err() && save(dir.path(), wrong, &[0.1]).is_err(), "{wrong}");
        }
        remove(dir.path(), &["../x".to_string()]);
        assert!(outside.is_file() && names(dir.path()).is_empty());
    }

    #[test]
    fn a_clip_that_was_not_saved_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        // The disk is away
        let away = dir.path().join("away");
        assert!(save(&away, ONE, &[0.1]).is_err());
        assert!(!away.exists());
        // No file can take this name
        std::fs::create_dir_all(dir.path().join(format!("voices/{ONE}.wav"))).unwrap();
        assert!(save(dir.path(), ONE, &[0.1]).is_err());
        save(dir.path(), OTHER, &[0.1]).unwrap();
        assert_eq!(names(dir.path()).len(), 2);
    }

    #[test]
    fn a_clip_whose_row_can_still_come_is_not_swept_away() {
        let since = SystemTime::now();
        let second = Duration::from_secs(1);
        // Some file systems count only every other second, so it can look a little older than it is
        for (written, stays) in [(since + second * 5, true), (since, true), (since - second, true), (since - second * 10, false)] {
            let dir = tempfile::tempdir().unwrap();
            save(dir.path(), ONE, &[0.1]).unwrap();
            let clip = path(dir.path(), ONE).unwrap();
            std::fs::File::options().write(true).open(&clip).unwrap().set_modified(written).unwrap();
            sweep(dir.path(), &[], since);
            assert_eq!(clip.is_file(), stays, "{written:?} {since:?}");
        }
    }

    #[test]
    fn only_clips_without_a_row_are_swept_away() {
        let dir = tempfile::tempdir().unwrap();
        // Without the folder there is nothing to do, and it is not made
        let later = SystemTime::now() + Duration::from_secs(60);
        sweep(dir.path(), &[], later);
        assert!(!dir.path().join("voices").exists());
        save(dir.path(), ONE, &[0.1]).unwrap();
        // The app has ended while it wrote this one
        std::fs::write(path(dir.path(), OTHER).unwrap(), "RIFF").unwrap();
        for file in ["notes.txt", "voice-.wav", "voice-mine.wav", "0123456789abcdef0123456789abcdef.wav", "voice-0123456789abcdef0123456789abcdef.mp4"] {
            std::fs::write(dir.path().join("voices").join(file), "x").unwrap();
        }
        let before = names(dir.path());
        sweep(dir.path(), &[ONE, "voice-00000000000000000000000000000000"].map(String::from), later);
        let gone = format!("{OTHER}.wav");
        assert_eq!(names(dir.path()), before.into_iter().filter(|name| *name != gone).collect::<Vec<_>>());
    }
}
