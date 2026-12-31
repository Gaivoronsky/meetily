//! The sound of a recording is saved in parts of half a minute, in `.checkpoints` of the folder of its meeting, and at the
//! end they are joined to `audio.mp4`. That needs the room of the whole recording once more, so a disk that is nearly full is
//! where it fails. The parts are the only sound until `audio.mp4` is whole, and nothing deletes them before. If they were not
//! joined, Tandem tries again when the meeting is opened, see `player`.

use super::ffmpeg::{failure, find_ffmpeg_path, is_disk_full};
use super::join::quiet;
use anyhow::{bail, Context, Error, Result};
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FOLDER: &str = ".checkpoints";
const RECORDING: &str = "audio.mp4";
/// The recording until it is whole. Nobody takes a file with such an ending for sound, also after a crash
const UNFINISHED: &str = ".audio.mp4.part";
const LIST: &str = "concat_list.txt";
/// How the names of files begin that are not in the recording, see `put_beside`
const END: &str = "end-of-the-sound";

/// For the user, if something needs the sound before it is one file
pub(crate) const IN_PARTS: &str = "The sound of this meeting is still in parts. If the disk was full, make room and open the meeting again. If that does not help, a part is damaged or missing.";

pub(super) fn because(why: &Error) -> &'static str {
    if is_disk_full(why) { " because the disk is full" } else { "" }
}

/// For the user, at the end of a recording and after a recovery. `because`: with a space before it, or empty
pub(super) fn not_joined(what: &str, because: &str) -> String {
    format!("{what} could not be put together{because}. Its parts are kept in the folder of the meeting, and Tandem tries again when the meeting is opened.")
}

/// Why the end is missing in a recording: its last part cannot be played as a whole
#[derive(thiserror::Error, Debug)]
#[error("The last part of the recording is damaged")]
pub(super) struct CutOff;

/// For the user, if all but the last seconds are in the recording
pub(super) fn without_end(why: &Error) -> String {
    let left = if why.is::<CutOff>() { " What is left of the end is in the folder of the meeting." } else { "" };
    format!("The end of the sound could not be saved{}. The rest is in the recording.{left}", because(why))
}

pub(super) fn name(number: u32) -> String {
    format!("audio_chunk_{number:03}.mp4")
}

/// In their order, which is not that of the names: after eight hours the numbers get longer
pub(super) fn parts(folder: &Path) -> Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(folder.join(FOLDER)) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?.collect::<std::io::Result<Vec<_>>>()?,
    };
    let number = |path: &Path| path.file_name()?.to_str()?.strip_prefix("audio_chunk_")?.strip_suffix(".mp4")?.parse::<u32>().ok();
    let mut parts: Vec<_> = entries.iter().filter_map(|entry| Some((number(&entry.path())?, entry.path()))).collect();
    parts.sort();
    Ok(parts.into_iter().map(|(_, path)| path).collect())
}

pub(crate) fn are_left(folder: &Path) -> bool {
    parts(folder).is_ok_and(|parts| !parts.is_empty())
}

/// Whether there is no recording yet that could be used. Older versions of Tandem could leave a half-written one.
pub(super) fn is_in_parts(folder: &Path) -> bool {
    are_left(folder) && seconds(&folder.join(RECORDING)).is_err()
}

/// The length of an MP4 file, or an error if something of the file is missing. FFmpeg leaves out what it cannot read, and
/// calls that a success.
fn seconds(path: &Path) -> Result<f64> {
    let mut file = File::open(path)?;
    let end = file.metadata()?.len();
    let (mut seconds, mut has_sound, mut at) = (None, false, 0);
    while at < end {
        let (kind, content, next) = part_of_file(&mut file, at, end)?;
        match &kind {
            b"moov" => seconds = Some(told_length(&mut file, content, next)?),
            b"mdat" => has_sound = true,
            _ => {}
        }
        at = next;
    }
    seconds.filter(|_| has_sound).context("The file has no sound")
}

/// What an MP4 file has at this place: the kind, and where its content and the next one begin
fn part_of_file(file: &mut File, at: u64, end: u64) -> Result<([u8; 4], u64, u64)> {
    let mut header = [0; 16];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut header[..8])?;
    let kind = header[4..8].try_into()?;
    let (size, content) = match u32::from_be_bytes(header[..4].try_into()?) {
        0 => (end - at, at + 8),
        1 => {
            file.read_exact(&mut header[8..])?;
            (u64::from_be_bytes(header[8..].try_into()?), at + 16)
        }
        size => (size as u64, at + 8),
    };
    match at.checked_add(size) {
        Some(next) if (content..=end).contains(&next) => Ok((kind, content, next)),
        _ => bail!("The end of the file is missing"),
    }
}

/// Of the longest track, from the header of the movie
fn told_length(file: &mut File, mut at: u64, end: u64) -> Result<f64> {
    while at < end {
        let (kind, content, next) = part_of_file(file, at, end)?;
        if &kind == b"mvhd" {
            // The version, two dates, the units of a second, and how many of them. In version 1 all but the units is longer
            let mut about = [0; 32];
            file.seek(SeekFrom::Start(content))?;
            file.read_exact(&mut about)?;
            let short = |at: usize| u32::from_be_bytes([about[at], about[at + 1], about[at + 2], about[at + 3]]);
            let (units, length) = match about[0] {
                1 => (short(20), (short(24) as u64) << 32 | short(28) as u64),
                _ => (short(12), short(16) as u64),
            };
            return Ok(length as f64 / units.max(1) as f64);
        }
        at = next;
    }
    bail!("The file does not tell its length")
}

/// What a recording can be made of
struct Playable {
    parts: Vec<PathBuf>,
    /// Seconds of all of them
    length: f64,
    /// The last part, if it is damaged
    cut_off: Option<PathBuf>,
}

impl Playable {
    /// A power failure can have cut off the last part, or a crash of an older version, which gave a part its name at once. The
    /// others are joined without it. Any other damaged part is an error: what was said after it would come too early.
    fn of(mut parts: Vec<PathBuf>) -> Result<Self> {
        let mut lengths: Vec<_> = parts.iter().map(|part| seconds(part)).collect();
        let cut_off = lengths.pop_if(|last| last.as_ref().is_err_and(is_damage)).and_then(|_| parts.pop());
        Ok(Self { parts, length: lengths.into_iter().sum::<Result<_>>()?, cut_off })
    }
}

/// And not a file that cannot be read at the moment
fn is_damage(error: &Error) -> bool {
    error.downcast_ref::<std::io::Error>().is_none_or(|error| error.kind() == ErrorKind::UnexpectedEof)
}

/// Whether the recording has all of this sound. More is a meeting that was continued while the parts of its beginning stayed.
fn has_all(recording: &Path, length: f64) -> bool {
    seconds(recording).is_ok_and(|seconds| seconds > length - 2.0)
}

/// A recording that was made of its parts
pub(super) struct Joined {
    pub file: PathBuf,
    /// The last part could not be played, and is not in it
    pub lacks_end: bool,
}

/// Makes the recording of its parts, which stay. Nothing is done if that was interrupted before the parts were deleted.
/// Blocks. `with_tracks`: with the second one, if the parts have it, see `tracks`.
pub(super) fn join(folder: &Path, with_tracks: bool) -> Result<Joined> {
    let (all, file) = (parts(folder)?, folder.join(RECORDING));
    if all.is_empty() {
        bail!("There are no parts of a recording");
    }
    let has_gap = !all.iter().zip(0..).all(|(part, number)| part.ends_with(name(number)));
    let Playable { parts, length, cut_off } = Playable::of(all)?;
    let lacks_end = cut_off.is_some();
    // First, because Tandem can have ended while it deleted the parts of a whole recording. Any of them can be left then
    if has_all(&file, length) {
        return Ok(Joined { file, lacks_end });
    }
    if has_gap || parts.is_empty() {
        bail!("A part of the recording is missing, or its only one is damaged");
    }
    let unfinished = folder.join(UNFINISHED);
    // Not written over: the FFmpeg of a Tandem that has crashed can still be busy with it
    let _ = std::fs::remove_file(&unfinished);
    write(folder, &parts, with_tracks)
        .and_then(|()| if has_all(&unfinished, length) { Ok(()) } else { bail!("The joined sound is not whole") })
        .and_then(|()| Ok(give_name(&unfinished, &file)?))
        .inspect_err(|_| drop(std::fs::remove_file(&unfinished)))?;
    log::info!("{} parts of a recording were joined", parts.len());
    if lacks_end {
        log::warn!("The end of a recording is missing: {}", CutOff);
    }
    Ok(Joined { file, lacks_end })
}

/// A file that is whole gets its name when it has reached the disk: its sound is nowhere else after that.
pub(super) fn give_name(unfinished: &Path, name: &Path) -> std::io::Result<()> {
    flush(unfinished)?;
    std::fs::rename(unfinished, name)
}

/// From the memory of the computer to the disk. Not every file system can do all of that, for example in a network.
fn flush(path: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if let Some(error) = made_up::BROKEN_DISK.get() {
        return Err(std::io::Error::from_raw_os_error(error));
    }
    // Windows does it only for a file that can be written
    let file = File::options().write(true).open(path)?;
    // As in data_place/files.rs. On macOS `sync_all` asks for more, see `man fsync`
    #[cfg(unix)]
    let plain = || match unsafe { libc::fsync(std::os::fd::AsRawFd::as_raw_fd(&file)) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    };
    // There is no other way
    #[cfg(not(unix))]
    let plain = || file.sync_all();
    or_plainly(file.sync_all(), plain)
}

/// What a file system answers that does not know how to flush. Not by their `ErrorKind`, which other errors have too
#[cfg(unix)]
const UNKNOWN: [i32; 4] = [libc::ENOTSUP, libc::EOPNOTSUPP, libc::ENOTTY, libc::EINVAL];
/// ERROR_INVALID_FUNCTION and ERROR_NOT_SUPPORTED
#[cfg(not(unix))]
const UNKNOWN: [i32; 2] = [1, 50];

/// `plain` counts if the file system does not know the first way. If it knows neither, nothing has failed: no recording could
/// be saved there otherwise. Every other error means that the file is not on the disk.
fn or_plainly(result: std::io::Result<()>, plain: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
    let is_unknown = |result: &std::io::Result<()>| {
        let error = result.as_ref().err().and_then(std::io::Error::raw_os_error);
        error.is_some_and(|error| UNKNOWN.contains(&error))
    };
    if !is_unknown(&result) {
        return result;
    }
    let result = plain();
    if is_unknown(&result) { Ok(()) } else { result }
}

/// The sound is copied as it is. All names are relative to the folder of the parts: that of the meeting has its title, which
/// can have any sign, and does not belong into a log.
fn write(folder: &Path, parts: &[PathBuf], with_tracks: bool) -> Result<()> {
    let names = parts.iter().filter_map(|part| part.file_name()?.to_str());
    std::fs::write(folder.join(FOLDER).join(LIST), names.map(|name| format!("file '{name}'\n")).collect::<String>())?;
    let ffmpeg = find_ffmpeg_path().context("FFmpeg was not found")?;
    let output = quiet(&ffmpeg)
        .current_dir(folder.join(FOLDER))
        .args(["-hide_banner", "-v", "error", "-nostdin", "-f", "concat", "-safe", "0", "-i", LIST])
        .args(["-map", if with_tracks { "0:a" } else { "0:a:0" }, "-c", "copy", "-y", "-f", "mp4"])
        .arg(Path::new("..").join(UNFINISHED))
        .output()?;
    if !output.stderr.is_empty() {
        log::error!("FFmpeg about the parts of a recording: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    if output.status.success() { Ok(()) } else { Err(failure(&output)) }
}

/// Deletes the parts, but never the only sound. A last part that is damaged goes out of their folder first, or all stay.
pub(super) fn remove(folder: &Path) -> Result<()> {
    let parts = parts(folder)?;
    if !parts.is_empty() {
        let Playable { length, cut_off, .. } = Playable::of(parts)?;
        if !has_all(&folder.join(RECORDING), length) {
            bail!("The recording has not the sound of all parts");
        }
        if let Some(part) = cut_off {
            put_beside(&part, folder)?;
        }
    }
    match std::fs::remove_dir_all(folder.join(FOLDER)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// What is left of the end can still have some seconds that another program plays. So it stays in the folder of the meeting,
/// under a name that nothing has yet.
fn put_beside(end: &Path, folder: &Path) -> std::io::Result<()> {
    let mut place = folder.join(format!("{END}.mp4"));
    let mut number = 2;
    while place.symlink_metadata().is_ok() {
        place = folder.join(format!("{END} {number}.mp4"));
        number += 1;
    }
    std::fs::rename(end, place)
}

/// Whether this file is one of them, and so no recording
pub(super) fn is_end(file: &Path) -> bool {
    file.file_name().is_some_and(|name| name.to_string_lossy().starts_with(END))
}

/// The folder of a recording is not needed any more, but what is left of its end is
pub(super) fn move_ends(from: &Path, to: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(from)?.collect::<std::io::Result<Vec<_>>>()? {
        if is_end(&entry.path()) {
            put_beside(&entry.path(), to)?;
        }
    }
    Ok(())
}

/// Joins the parts and deletes them, and tells whether the end is missing in the recording. There is nothing to do for one
/// that has no parts. Blocks.
pub(super) fn settle(folder: &Path, with_tracks: bool) -> Result<bool> {
    if !are_left(folder) {
        return Ok(false);
    }
    let Joined { lacks_end, .. } = join(folder, with_tracks)?;
    if let Err(e) = remove(folder) {
        log::warn!("The parts of a recording are not needed any more, but stay: {}", e);
    }
    Ok(lacks_end)
}

/// For recordings that have ended before: one after the other, because each needs much room, and two must not write the same
/// file. A recording that ends now waits for nobody. It is no meeting yet, so nobody else has its folder.
pub(super) async fn in_turn<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    static TURN: Mutex<()> = Mutex::new(());
    let work = move || {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        work()
    };
    tokio::task::spawn_blocking(work).await?
}

/// Recordings that could not be finished, for the tests of everything that finds one
#[cfg(test)]
pub(crate) mod made_up {
    use super::*;

    thread_local! {
        /// With this error it does not take what was written, in the thread of the test
        pub static BROKEN_DISK: std::cell::Cell<Option<i32>> = const { std::cell::Cell::new(None) };
    }

    /// The parts of an interrupted recording, three seconds each
    pub fn record(folder: &Path, parts: u32) {
        std::fs::create_dir_all(folder.join(FOLDER)).unwrap();
        let sound: Vec<f32> = (0..48_000 * 3).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        for number in 0..parts {
            crate::audio::encode::encode_single_audio(bytemuck::cast_slice(&sound), 48_000, 1, &part(folder, number)).unwrap();
        }
    }

    pub fn part(folder: &Path, number: u32) -> PathBuf {
        folder.join(FOLDER).join(name(number))
    }

    /// Cuts off its end, and gives what it was before
    pub fn damage(folder: &Path, number: u32) -> Vec<u8> {
        let whole = std::fs::read(part(folder, number)).unwrap();
        std::fs::write(part(folder, number), &whole[..whole.len() / 2]).unwrap();
        whole
    }
}

#[cfg(test)]
mod tests {
    use super::made_up::{damage, part, record};
    use super::*;

    #[test]
    fn the_parts_are_joined_in_the_order_of_their_numbers() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!are_left(dir.path()) && parts(dir.path()).unwrap().is_empty());
        std::fs::create_dir(dir.path().join(FOLDER)).unwrap();
        // Also what macOS puts beside a file on some disks, and a part that was not written to its end
        for name in ["audio_chunk_1000.mp4", "audio_chunk_100.mp4", "audio_chunk_999.mp4", "audio_chunk_002.mp4", "._audio_chunk_002.mp4", "audio_chunk_1001.mp4.part", LIST] {
            std::fs::write(dir.path().join(FOLDER).join(name), "").unwrap();
        }
        let names: Vec<_> = parts(dir.path()).unwrap().iter().map(|part| part.file_name().unwrap().to_str().unwrap().to_string()).collect();
        assert_eq!(names, [2, 100, 999, 1000].map(name));
    }

    #[test]
    fn a_file_tells_its_length_only_if_it_is_whole() {
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), 1);
        let file = part(dir.path(), 0);
        assert!((seconds(&file).unwrap() - 3.0).abs() < 0.1);
        let whole = std::fs::read(&file).unwrap();
        for length in [0, 5, 12, 100, whole.len() / 2, whole.len() - 1] {
            std::fs::write(&file, &whole[..length]).unwrap();
            assert!(seconds(&file).is_err(), "{length} of {}", whole.len());
        }
        std::fs::write(&file, "This is no sound at all").unwrap();
        assert!(seconds(&file).is_err());
        assert!(seconds(&dir.path().join("gone.mp4")).is_err());
        // As in files of more than 4 GB, and of more than 136 years
        let long = |kind: &[u8; 4], content: &[u8]| [&1u32.to_be_bytes()[..], kind, &(content.len() as u64 + 16).to_be_bytes(), content].concat();
        let about = [&[1, 0, 0, 0][..], &[0; 16], &1000u32.to_be_bytes(), &90_500u64.to_be_bytes(), &[0; 80]].concat();
        std::fs::write(&file, [long(b"mdat", b"sound"), long(b"moov", &long(b"mvhd", &about))].concat()).unwrap();
        assert_eq!(seconds(&file).unwrap(), 90.5);
    }

    #[test]
    fn a_half_written_recording_is_made_again() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, recording) = (dir.path(), dir.path().join(RECORDING));
        record(folder, 2);
        // The end of an MP4 file says where the sound is. An older version has left this on a full disk
        std::fs::write(&recording, &std::fs::read(part(folder, 0)).unwrap()[..9000]).unwrap();
        // And this one was interrupted by a crash
        std::fs::write(folder.join(UNFINISHED), "x").unwrap();
        assert!(is_in_parts(folder));
        assert!(remove(folder).is_err() && part(folder, 1).exists());
        settle(folder, true).unwrap();
        assert!((seconds(&recording).unwrap() - 6.0).abs() < 0.1);
        let names: Vec<_> = std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert_eq!(names, [RECORDING]);
        // Nothing to do any more
        settle(folder, true).unwrap();
        assert!(!is_in_parts(folder));
    }

    #[test]
    fn a_recording_that_has_more_than_the_parts_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, recording) = (dir.path(), dir.path().join(RECORDING));
        record(folder, 3);
        // Tandem was ended before the parts were deleted
        join(folder, true).unwrap();
        // As after another part of the meeting, which is only in the recording
        std::fs::remove_file(part(folder, 2)).unwrap();
        let before = std::fs::read(&recording).unwrap();
        assert!(!is_in_parts(folder));
        settle(folder, true).unwrap();
        assert!(!folder.join(FOLDER).exists());
        assert!(std::fs::read(&recording).unwrap() == before);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_takes_nothing_keeps_its_parts() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), 2);
        let allow = |mode| std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(mode)).unwrap();
        allow(0o500);
        let result = settle(dir.path(), true);
        allow(0o700);
        // It is not said that the disk is full if that is not known
        assert_eq!(because(&result.unwrap_err()), "");
        assert!((0..2).all(|number| part(dir.path(), number).exists()));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_damaged_part_is_found_before_anything_is_written() {
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), 2);
        let whole = damage(dir.path(), 0);
        assert!(join(dir.path(), true).is_err() && !dir.path().join(FOLDER).join(LIST).exists());
        std::fs::write(part(dir.path(), 0), whole).unwrap();
        join(dir.path(), true).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_parts_stay_if_the_disk_does_not_take_the_recording() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, recording) = (dir.path(), dir.path().join(RECORDING));
        record(folder, 2);
        // The disk is broken, its quota is used up, it is gone, or it is full
        for error in [libc::EIO, libc::EDQUOT, libc::ENOTCONN, libc::ESTALE, libc::ENOSPC] {
            made_up::BROKEN_DISK.set(Some(error));
            let result = settle(folder, true);
            made_up::BROKEN_DISK.set(None);
            assert_eq!(because(&result.unwrap_err()).is_empty(), error != libc::ENOSPC, "{error}");
            assert!((0..2).all(|number| part(folder, number).exists()) && !recording.exists() && !folder.join(UNFINISHED).exists(), "{error}");
        }
        settle(folder, true).unwrap();
        assert!(recording.exists());
    }

    #[test]
    fn only_a_file_system_that_cannot_flush_is_excused() {
        let error = |number| Err(std::io::Error::from_raw_os_error(number));
        let number = |result: std::io::Result<()>| result.err().map(|error| error.raw_os_error().unwrap());
        for unknown in UNKNOWN {
            assert_eq!(number(or_plainly(error(unknown), || Ok(()))), None);
            assert_eq!(number(or_plainly(error(unknown), || error(5))), Some(5));
            assert_eq!(number(or_plainly(error(unknown), || error(unknown))), None);
        }
        // A broken and a full disk on Unix, the same on Windows, and a lost connection
        for result in [None, Some(5), Some(28), Some(1117), Some(112), Some(59)] {
            assert_eq!(number(or_plainly(result.map_or(Ok(()), error), || panic!("{result:?} is an answer"))), result);
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sound"), "x").unwrap();
        assert!(flush(&dir.path().join("sound")).is_ok() && flush(&dir.path().join("gone")).is_err());
    }

    fn end_of(folder: &Path, name: &str) -> Option<Vec<u8>> {
        std::fs::read(folder.join(name)).ok()
    }

    #[test]
    fn what_is_left_of_the_end_stays_beside_the_recording() {
        use crate::audio::retranscription::find_audio_file;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        record(folder, 3);
        let whole = damage(folder, 2);
        std::fs::write(folder.join("end-of-the-sound.mp4"), "something else").unwrap();
        assert!(settle(folder, true).unwrap() && !folder.join(FOLDER).exists());
        assert!(end_of(folder, "end-of-the-sound 2.mp4").unwrap() == whole[..whole.len() / 2]);
        assert_eq!(end_of(folder, "end-of-the-sound.mp4").unwrap(), b"something else");
        // It is no recording and no part, also if the recording is gone
        assert_eq!(find_audio_file(folder).unwrap(), folder.join(RECORDING));
        std::fs::remove_file(folder.join(RECORDING)).unwrap();
        assert!(find_audio_file(folder).is_err() && !are_left(folder) && !settle(folder, true).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn an_end_that_cannot_be_moved_keeps_the_folder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), 2);
        damage(dir.path(), 1);
        join(dir.path(), true).unwrap();
        let allow = |mode| std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(mode)).unwrap();
        allow(0o500);
        let result = settle(dir.path(), true);
        allow(0o700);
        assert!(result.unwrap() && (0..2).all(|number| part(dir.path(), number).exists()));
        assert!(settle(dir.path(), true).unwrap() && end_of(dir.path(), "end-of-the-sound.mp4").is_some());
    }

    #[test]
    fn a_damaged_part_that_is_left_alone_does_not_block_a_whole_recording() {
        let dir = tempfile::tempdir().unwrap();
        for last in [0, 2] {
            let folder = dir.path().join(last.to_string());
            record(&folder, last + 1);
            join(&folder, true).unwrap();
            damage(&folder, last);
            // Tandem was ended while it deleted the folder
            (0..last).for_each(|number| std::fs::remove_file(part(&folder, number)).unwrap());
            let recording = std::fs::read(folder.join(RECORDING)).unwrap();
            // Without the recording it is the only sound
            std::fs::remove_file(folder.join(RECORDING)).unwrap();
            assert!(settle(&folder, true).is_err() && remove(&folder).is_err() && part(&folder, last).exists(), "{last}");
            std::fs::write(folder.join(RECORDING), &recording).unwrap();
            assert!(settle(&folder, true).unwrap() && !folder.join(FOLDER).exists(), "{last}");
            assert!(std::fs::read(folder.join(RECORDING)).unwrap() == recording && end_of(&folder, "end-of-the-sound.mp4").is_some(), "{last}");
        }
    }

    #[test]
    fn a_missing_part_is_no_reason_to_move_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        for missing in [0, 2] {
            record(folder, 4);
            let whole = std::fs::read(part(folder, missing)).unwrap();
            std::fs::remove_file(part(folder, missing)).unwrap();
            assert!(settle(folder, true).is_err(), "{missing}");
            assert!(!folder.join(RECORDING).exists() && part(folder, 3).exists(), "{missing}");
            std::fs::write(part(folder, missing), whole).unwrap();
            // Tandem was ended while it deleted the parts of a recording that is whole
            join(folder, true).unwrap();
            std::fs::remove_file(part(folder, missing)).unwrap();
            settle(folder, true).unwrap();
            assert!(!folder.join(FOLDER).exists());
            assert!((seconds(&folder.join(RECORDING)).unwrap() - 12.0).abs() < 0.1);
            std::fs::remove_file(folder.join(RECORDING)).unwrap();
        }
    }

    #[test]
    fn only_a_full_disk_is_called_so() {
        let full = Error::from(std::io::Error::from(ErrorKind::StorageFull)).context("The list was not written");
        assert_eq!(not_joined("The sound", because(&full)), "The sound could not be put together because the disk is full. Its parts are kept in the folder of the meeting, and Tandem tries again when the meeting is opened.");
        assert!(not_joined("The sound", because(&anyhow::anyhow!("Something else"))).starts_with("The sound could not be put together. "));
    }

    #[cfg(unix)]
    #[test]
    fn ffmpeg_tells_why_it_could_not_write() {
        use std::os::unix::process::ExitStatusExt;
        // What it says at the end of a file, with the text of the system for each reason
        for (reason, is_full) in [(libc::ENOSPC, true), (libc::EFBIG, false)] {
            let reason = std::io::Error::from_raw_os_error(reason).to_string();
            let told = format!("[out#0/mp4 @ 0x7800c5c000] Error writing trailer: {}\n", reason.split(" (os error").next().unwrap());
            let output = std::process::Output { status: ExitStatusExt::from_raw(229 << 8), stdout: Vec::new(), stderr: told.into_bytes() };
            assert_eq!(is_disk_full(&failure(&output)), is_full, "{reason}");
        }
    }

    #[tokio::test]
    async fn recordings_are_joined_one_after_the_other() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static BUSY: AtomicUsize = AtomicUsize::new(0);
        let work = || {
            assert_eq!(BUSY.fetch_add(1, Ordering::SeqCst), 0);
            std::thread::sleep(std::time::Duration::from_millis(5));
            BUSY.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        };
        for result in futures_util::future::join_all((0..5).map(|_| in_turn(work))).await {
            result.unwrap();
        }
    }
}
