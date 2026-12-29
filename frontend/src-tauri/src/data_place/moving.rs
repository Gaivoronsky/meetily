//! The change of the place itself. The data is whole in its old folder until the link leads to the new one, which happens
//! in one step. So whatever ends Meetily, the next start finds the data, and `conclude` tidies up. The old folder is
//! never deleted. It gets another name, and the user decides.

use super::database::{self, Alone};
use super::files::{self, Item, Kind as Is};
use super::note::{Kind, Note, State};
use super::{target, Usual, DATABASE};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What has just been done. The tests stop after each of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Begun,
    /// The new folder is there, with its mark
    Made,
    Copied { done: u64, all: u64 },
    Checked,
    /// The copy is on the disk, and has no mark any more
    Whole,
    /// The link leads to the new place
    Changed,
}

/// Does what the user wants, and writes down what became of it.
pub fn carry_out(usual: &Usual, wanted: Note, patience: Duration, report: &mut dyn FnMut(Step)) {
    let from = usual.link();
    let old = from.as_ref().unwrap_or(&usual.0);
    let kept = match wanted.kind {
        Kind::Copy => files::name_aside(old, files::OLD),
        // Its name can stay: the usual folder is a link, and the other data has its own folder
        _ if from.is_some() => old.clone(),
        _ => files::name_aside(old, files::OTHER),
    };
    let is_other = wanted.kind == Kind::Use && wanted.to != from;
    let name = wanted.to.as_deref().filter(|_| is_other).and_then(files::name_in_use);
    let was = name.as_ref().and(wanted.to.clone());
    let to = name.or_else(|| wanted.to.clone());
    let note = Note { state: State::Started, from, to, kept: Some(kept), was, problem: None, is_told: false, ..wanted };
    let result = note.save(usual).and_then(|()| {
        report(Step::Begun);
        run(usual, &note, patience, report)
    });
    conclude(usual, note, result.err().map(|e| format!("{e:#}")));
}

fn run(usual: &Usual, note: &Note, patience: Duration, report: &mut dyn FnMut(Step)) -> Result<()> {
    if note.from == note.to {
        bail!("The data is in this folder already.");
    }
    if !files::can_swap(usual.0.parent().context("The usual folder is in no other one")?) {
        bail!("The disk with your home folder cannot do this. It needs the format APFS.");
    }
    let from = note.from.as_ref().unwrap_or(&usual.0);
    // Until the change is made. A folder that is not there has no other users.
    let _alone = match note.kind {
        Kind::Copy => {
            let alone = Alone::take(from, patience)?;
            copy(usual, from, &new_folder(usual, note), &alone, report)?;
            Some(alone)
        }
        Kind::Use => {
            let to = note.to.as_ref().unwrap_or(&usual.0);
            database::read_known(note.was.as_ref().unwrap_or(to))?;
            let alone = Alone::take(from, patience)?;
            if let Some(was) = &note.was {
                files::rename(was, to)?;
            }
            Some(alone)
        }
        Kind::Empty => {
            files::make(&usual.beside(NEW))?;
            None
        }
    };
    change(usual, note)?;
    report(Step::Changed);
    Ok(())
}

/// What is made for the usual place lies beside it first, as a folder or as a link.
const NEW: &str = ".new";

fn new_folder(usual: &Usual, note: &Note) -> PathBuf {
    note.to.clone().unwrap_or_else(|| usual.beside(NEW))
}

fn copy(usual: &Usual, from: &Path, to: &Path, alone: &Alone, report: &mut dyn FnMut(Step)) -> Result<()> {
    let items = files::list(from)?;
    let all = items.iter().map(Item::size).sum();
    target::check_room(from, to.parent().context("The new folder is in no other one")?, all)?;
    if to.exists() {
        files::discard(to)?;
    }
    files::make(to)?;
    files::mark(to)?;
    report(Step::Made);

    let mut done = 0;
    for item in &items {
        let (old, new) = (from.join(&item.path), to.join(&item.path));
        let copied = match &item.kind {
            Is::Folder => std::fs::create_dir(&new),
            Is::Link(target) => std::os::unix::fs::symlink(still_there(&old, target, from, usual), &new),
            Is::File { .. } if item.path == Path::new(DATABASE) => files::copy(&alone.database, &new),
            Is::File { .. } => std::fs::File::open(&old).and_then(|file| files::copy(&file, &new)),
        };
        copied.with_context(|| format!("This was not copied: {}", item.path.display()))?;
        done += item.size();
        report(Step::Copied { done, all });
    }
    files::compare(&items, to)?;
    if from != usual.0 {
        redirect(to, from, &usual.0)?;
        // A link that the user has made himself can name it in another way
        redirect(to, &super::real(from), &usual.0)?;
    }
    if database::read(to)? != alone.rows {
        bail!("The copy of the database is not complete");
    }
    files::sync_all(to)?;
    report(Step::Checked);

    if !alone.is_sure() || files::list(from)? != items {
        bail!("Another program has changed the data while it was copied.");
    }
    files::unmark(to)?;
    report(Step::Whole);
    Ok(())
}

/// A link in the data to another folder must lead there from its new place too.
fn still_there(link: &Path, target: &Path, from: &Path, usual: &Usual) -> PathBuf {
    if let Ok(inside) = target.strip_prefix(from) {
        return usual.0.join(inside);
    }
    let (whole, from) = (std::fs::canonicalize(link), std::fs::canonicalize(from));
    match (whole, from) {
        (Ok(whole), Ok(from)) if target.is_relative() && !whole.starts_with(&from) => whole,
        _ => target.to_path_buf(),
    }
}

/// The user can have chosen a folder in the data for the recordings. Those paths go over the usual folder from now on,
/// because the old one gets another name.
fn redirect(copy: &Path, from: &Path, usual: &Path) -> Result<()> {
    database::redirect(copy, from, usual)?;
    let file = copy.join("recording_preferences.json");
    // A damaged file is told when the app reads it
    let Ok(Some(mut settings)) = crate::dictation::store::load::<serde_json::Value>(&file) else { return Ok(()) };
    let Some(folder) = settings.pointer_mut("/preferences/save_folder") else { return Ok(()) };
    let Some(inside) = folder.as_str().and_then(|path| Path::new(path).strip_prefix(from).ok()) else { return Ok(()) };
    *folder = usual.join(inside).to_string_lossy().into();
    crate::dictation::store::save(&file, &settings)
}

/// The one step that counts
fn change(usual: &Usual, note: &Note) -> Result<()> {
    if usual.link() != note.from {
        bail!("The folder of the data has changed meanwhile.");
    }
    let (new, kept) = (usual.beside(NEW), note.kept.as_ref().context("The old folder has no new name")?);
    match (&note.from, &note.to) {
        // The old folder gets its new name with it
        (None, Some(to)) => {
            std::os::unix::fs::symlink(to, kept)?;
            files::swap(kept, &usual.0)?;
        }
        (Some(_), Some(to)) => {
            std::os::unix::fs::symlink(to, &new)?;
            std::fs::rename(&new, &usual.0)?;
        }
        (_, None) => files::swap(&new, &usual.0)?,
    }
    // It is done. What fails now is told by the link, not by an error.
    let _ = usual.0.parent().map(files::sync_folder);
    Ok(())
}

fn has_changed(usual: &Usual, note: &Note) -> bool {
    note.from != note.to && usual.link() == note.to && (note.to.is_some() || usual.0.is_dir()) || is_cleaned_up(usual, note)
}

/// Another program can delete the link before the note says that the change is done, see `relink`. The old folder has its
/// new name only after the change: before it that is the name of a link.
fn is_cleaned_up(usual: &Usual, note: &Note) -> bool {
    let is_folder = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|about| about.is_dir());
    note.from.is_none() && std::fs::symlink_metadata(&usual.0).is_err() && note.kept.as_deref().is_some_and(is_folder)
}

/// After a change, also one that was interrupted. Doing it again does no harm.
pub fn conclude(usual: &Usual, mut note: Note, problem: Option<String>) {
    // Never the data: see `change` for what gets this name
    remove_link(&usual.beside(NEW));
    if has_changed(usual, &note) {
        note.kept = Some(put_aside(&note));
        note.before = None;
        note.state = State::Done;
    } else {
        let problem = problem.unwrap_or_else(|| "Meetily ended before it was ready.".into());
        note.problem = Some(match tidy_up(usual, &note) {
            Some(rest) => format!("{}. The folder {} stays, and Meetily does not use it.", problem.trim_end_matches('.'), rest.display()),
            None => problem,
        });
        note.kept = None;
        note.state = State::Failed;
    }
    if let Err(e) = note.save(usual) {
        eprintln!("The change of the data folder cannot be written down: {e:#}");
    }
}

/// The folder that the user had chosen before gets its new name after the change. Returns where the old data is.
fn put_aside(note: &Note) -> PathBuf {
    let kept = note.kept.clone().unwrap_or_default();
    match &note.from {
        Some(from) if *from != kept && !kept.exists() => match files::rename(from, &kept) {
            Ok(()) => kept,
            Err(_) => from.clone(),
        },
        _ => kept,
    }
}

/// Deletes what was made for a change that has not happened. Returns the folder that the user should know about: a copy that
/// was whole, or something else that was there before.
fn tidy_up(usual: &Usual, note: &Note) -> Option<PathBuf> {
    if let Some(kept) = note.kept.as_ref().filter(|_| note.from.is_none()) {
        remove_link(kept);
    }
    if let (Some(was), Some(to)) = (&note.was, &note.to) {
        // Only its name has changed
        if !was.exists() {
            let _ = files::rename(to, was);
        }
    }
    let new = new_folder(usual, note);
    if note.to.is_none() && new.is_dir() {
        // Also a whole copy: what has this name has never been the data
        let _ = files::mark(&new);
    }
    let is_left = note.kind != Kind::Use && new.exists() && files::discard(&new).is_err();
    is_left.then_some(new)
}

fn remove_link(path: &Path) {
    if std::fs::symlink_metadata(path).is_ok_and(|about| about.is_symlink()) {
        let _ = std::fs::remove_file(path);
    }
}
