//! What the user wants with the folder of the data, and what became of it. It lies beside the usual folder, because the
//! data itself can be on a disk that is not there.

use super::files::sync_folder;
use super::Usual;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// For the next start
    Wanted,
    /// Meetily is at it, or was when it ended
    Started,
    Done,
    /// Everything is as before
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// The data goes to the other place
    Copy,
    /// There are other data of Meetily, which are used from now on
    Use,
    /// Begin again in the usual folder, because the other place is not there
    Empty,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub state: State,
    pub kind: Kind,
    /// Nothing means the usual folder, here and below
    pub from: Option<PathBuf>,
    pub to: Option<PathBuf>,
    /// Where the data from before is afterwards
    pub kept: Option<PathBuf>,
    /// The name of `to` before the change, if it gets another one
    pub was: Option<PathBuf>,
    pub problem: Option<String>,
    /// The user has read what became of it
    pub is_told: bool,
    /// The last change that was made, as long as this one is not. The settings show its old folder.
    pub before: Option<Box<Note>>,
}

impl Note {
    pub fn wanted(usual: &Usual, kind: Kind, to: Option<PathBuf>) -> Self {
        let before = Self::last_made(usual).map(Box::new);
        Self { state: State::Wanted, kind, from: usual.link(), to, kept: None, was: None, problem: None, is_told: false, before }
    }

    /// The last change that was made, also if another one is wanted or has failed since
    pub fn last_made(usual: &Usual) -> Option<Self> {
        let note = Self::load(usual)?;
        if note.state == State::Done { Some(note) } else { note.before.map(|before| *before) }
    }

    /// The link says where the data is, so a note that is not readable loses nothing.
    pub fn load(usual: &Usual) -> Option<Self> {
        crate::dictation::store::load(&usual.beside(NOTE)).unwrap_or_else(|e| {
            eprintln!("The note about the folder of the data is not readable: {e:#}");
            None
        })
    }

    /// It is on the disk when this returns, also if the power fails then
    pub fn save(&self, usual: &Usual) -> Result<()> {
        let path = usual.beside(NOTE);
        let folder = path.parent().context("The usual folder is in no other one")?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.as_file().sync_all()?;
        file.persist(&path)?;
        Ok(sync_folder(folder)?)
    }

    pub fn is_news(&self) -> bool {
        matches!(self.state, State::Done | State::Failed) && !self.is_told
    }

    /// Where the data was when this was written
    pub fn place(&self) -> Option<&PathBuf> {
        if self.state == State::Done { self.to.as_ref() } else { self.from.as_ref() }
    }
}

const NOTE: &str = ".place.json";
