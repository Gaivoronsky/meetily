//! Pictures of the screen that belong to places in a dictation. In the text a mark stands for each: "[image 1]".

use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;
use tokio::sync::oneshot;

const PATIENCE: Duration = Duration::from_secs(4);

static MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\[image (\d{1,3})\]").expect("The pattern is valid"));

/// A picture as it comes from the screen, in a temporary file. Whatever happens to the dictation, a picture of the
/// screen does not stay there.
#[derive(Debug)]
pub struct Picture(pub PathBuf);

impl Drop for Picture {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.0) {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::warn!("A picture of the screen was not deleted: {}", e);
            }
        }
    }
}

/// Something was drawn. The picture of it is ready a moment later.
#[derive(Debug)]
pub struct Shot {
    /// Seconds from the start of the sound
    pub at: f64,
    pub picture: oneshot::Receiver<Picture>,
}

/// Waits for the pictures. One that never comes is left out.
pub async fn collect(shots: Vec<Shot>) -> Vec<(f64, Picture)> {
    let mut found = Vec::new();
    for shot in shots {
        match tokio::time::timeout(PATIENCE, shot.picture).await {
            Ok(Ok(picture)) => found.push((shot.at, picture)),
            _ => log::error!("A picture of the screen did not come"),
        }
    }
    found
}

#[derive(Debug, PartialEq)]
pub enum Part {
    Text(String),
    /// From 1
    Picture(usize),
}

pub fn mark(number: usize) -> String {
    format!("[image {number}]")
}

pub fn path(data_dir: &Path, id: &str, number: usize) -> PathBuf {
    data_dir.join("dictations").join(format!("{id}-{number}.png"))
}

/// Where the pictures belong, for when the dictation is processed again
fn times_path(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("dictations").join(format!("{id}-pictures.json"))
}

/// Copies the pictures to their dictation. Returns the seconds from its start.
pub fn keep(data_dir: &Path, id: &str, shots: &[(f64, Picture)]) -> anyhow::Result<Vec<f64>> {
    let mut times = Vec::new();
    for (at, picture) in shots {
        match std::fs::copy(&picture.0, path(data_dir, id, times.len() + 1)) {
            Ok(_) => times.push(*at),
            // The others still have their places
            Err(e) => log::error!("A picture of a dictation is lost: {}", e),
        }
    }
    if !times.is_empty() {
        std::fs::write(times_path(data_dir, id), serde_json::to_vec(&times)?)?;
    }
    Ok(times)
}

pub fn times(data_dir: &Path, id: &str) -> Vec<f64> {
    std::fs::read(times_path(data_dir, id)).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
}

/// Everything that `keep` has written, for a dictation that is deleted
pub fn all_files(data_dir: &Path, id: &str) -> Vec<PathBuf> {
    let mut files = of(data_dir, id);
    files.extend(Some(times_path(data_dir, id)).filter(|path| path.is_file()));
    files
}

pub fn without_marks(text: &str) -> String {
    parts(text, 0).into_iter().filter_map(|part| if let Part::Text(text) = part { Some(text) } else { None }).collect::<Vec<_>>().join(" ")
}

/// For programs that take no pictures but read files, such as Claude Code in a terminal
pub fn with_paths(text: &str, pictures: &[PathBuf]) -> String {
    let part = |part| match part {
        Part::Text(text) => text,
        Part::Picture(number) => pictures[number - 1].to_string_lossy().into_owned(),
    };
    parts(text, pictures.len()).into_iter().map(part).collect::<Vec<_>>().join(" ")
}

/// The files of a dictation, in their order
pub fn of(data_dir: &Path, id: &str) -> Vec<PathBuf> {
    (1..).map(|number| path(data_dir, id, number)).take_while(|path| path.is_file()).collect()
}

/// The text around its pictures. A language model can lose a mark or write one twice: every picture comes once.
pub fn parts(text: &str, count: usize) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut is_used = vec![false; count];
    let mut from = 0;
    let add = |parts: &mut Vec<Part>, text: &str| {
        if !text.trim().is_empty() {
            parts.push(Part::Text(text.trim().to_string()));
        }
    };
    for found in MARK.captures_iter(text) {
        let whole = found.get(0).expect("The whole match always exists");
        add(&mut parts, &text[from..whole.start()]);
        from = whole.end();
        let number: usize = found[1].parse().unwrap_or(0);
        if (1..=count).contains(&number) && !std::mem::replace(&mut is_used[number - 1], true) {
            parts.push(Part::Picture(number));
        }
    }
    add(&mut parts, &text[from..]);
    parts.extend((1..=count).filter(|number| !is_used[number - 1]).map(Part::Picture));
    parts
}

/// Cuts the sound where something was drawn, at the quietest moment nearby, so that no word is cut.
pub fn cut(samples: &[f32], rate: usize, times: &[f64]) -> Vec<Vec<f32>> {
    const WINDOW: usize = 50;
    let window = rate / WINDOW;
    let mut from = 0;
    let mut pieces = Vec::new();
    for time in times {
        let wanted = ((time.max(0.0) * rate as f64) as usize).clamp(from, samples.len());
        // Up to 0.8 seconds before or after
        let first = wanted.saturating_sub(rate * 4 / 5).max(from) / window;
        let last = (wanted + rate * 4 / 5).min(samples.len()) / window;
        let energy = |index: usize| samples[index * window..((index + 1) * window).min(samples.len())].iter().map(|s| s * s).sum::<f32>();
        let quietest = (first..last).filter(|index| index * window >= from).min_by(|a, b| energy(*a).total_cmp(&energy(*b)));
        let at = quietest.map_or(wanted, |index| (index * window + window / 2).min(samples.len()));
        pieces.push(samples[from..at].to_vec());
        from = at;
    }
    pieces.push(samples[from..].to_vec());
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_comes_once() {
        use Part::{Picture, Text};
        let text = |text: &str| Text(text.to_string());
        assert_eq!(parts("This [image 1] is wrong. [Image 2]", 2), [text("This"), Picture(1), text("is wrong."), Picture(2)]);
        // Lost, twice, and one that never was
        assert_eq!(parts("See [image 2][image 2] and [image 9].", 2), [text("See"), Picture(2), text("and"), text("."), Picture(1)]);
        assert_eq!(parts("No pictures", 0), [text("No pictures")]);
        assert_eq!(parts("", 1), [Picture(1)]);
    }

    #[test]
    fn the_sound_is_cut_in_a_pause() {
        let rate = 16_000;
        let mut samples = vec![0.5f32; 4 * rate];
        // A pause at 2.3 seconds
        samples[2 * rate + rate / 4..2 * rate + rate * 7 / 20].fill(0.0);
        let pieces = cut(&samples, rate, &[2.0]);
        assert_eq!(pieces.iter().map(Vec::len).sum::<usize>(), samples.len());
        let at = pieces[0].len() as f64 / rate as f64;
        assert!((2.25..2.35).contains(&at), "{at}");
        // Out of order, and outside
        let pieces = cut(&samples, rate, &[3.0, 1.0, 99.0]);
        assert_eq!((pieces.len(), pieces.iter().map(Vec::len).sum::<usize>()), (4, samples.len()));
        assert_eq!(cut(&[], rate, &[1.0]).len(), 2);
    }

    #[tokio::test]
    async fn a_dictation_waits_for_its_pictures() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, "x").unwrap();
            path
        };
        let (send, picture) = oneshot::channel();
        let (never, missing) = oneshot::channel::<Picture>();
        drop(never);
        let path = file("late.png");
        let late = Picture(path.clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            send.send(late).unwrap();
        });
        let found = collect(vec![Shot { at: 1.0, picture: missing }, Shot { at: 2.0, picture }]).await;
        assert_eq!((found.len(), found[0].0), (1, 2.0));
        assert!(path.exists());
        drop(found);
        assert!(!path.exists());
        // A dictation that was cancelled, before and after the picture came
        for is_early in [true, false] {
            let (send, picture) = oneshot::channel();
            let shot = Shot { at: 0.0, picture };
            let path = file("cancelled.png");
            if is_early {
                drop(shot);
                assert!(send.send(Picture(path.clone())).is_err());
            } else {
                send.send(Picture(path.clone())).unwrap();
                drop(shot);
            }
            assert!(!path.exists());
        }
    }

    #[test]
    fn pictures_are_found_again() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("dictations")).unwrap();
        for number in [1, 2, 4] {
            std::fs::write(path(dir.path(), "id", number), "x").unwrap();
        }
        assert_eq!(of(dir.path(), "id"), [path(dir.path(), "id", 1), path(dir.path(), "id", 2)]);
    }

    #[test]
    fn pictures_move_to_their_dictation() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("dictations")).unwrap();
        let (lost, file) = (dir.path().join("lost.png"), dir.path().join("shot.png"));
        std::fs::write(&file, "x").unwrap();
        let shots = [(1.0, Picture(lost)), (1.5, Picture(file.clone()))];
        assert_eq!(keep(dir.path(), "id", &shots).unwrap(), [1.5]);
        drop(shots);
        assert!(!file.exists());
        assert_eq!(times(dir.path(), "id"), [1.5]);
        assert_eq!(all_files(dir.path(), "id").len(), 2);
        assert!(times(dir.path(), "other").is_empty() && all_files(dir.path(), "other").is_empty());
        assert_eq!(with_paths("See [image 1] here", &["/a b.png".into()]), "See /a b.png here");
        assert_eq!(without_marks("See [image 1] here"), "See here");
    }
}
