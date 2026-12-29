//! Projects whose agents show no card. Sessions are silent only until Meetily ends, see desk.rs.

use crate::settings_files;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "agents.json";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Choices {
    /// Their folders
    silent_projects: Vec<String>,
}

fn load(data_dir: &Path) -> Result<Choices> {
    settings_files::load(&data_dir.join(FILE))
}

pub fn projects(data_dir: &Path) -> Result<Vec<String>> {
    Ok(load(data_dir)?.silent_projects)
}

/// Not the folders in it: they can be projects of their own.
pub fn is_silent(data_dir: &Path, project: &str) -> bool {
    projects(data_dir).is_ok_and(|silent| silent.iter().any(|other| other == project))
}

pub fn set(data_dir: &Path, project: &str, is_silent: bool) -> Result<()> {
    let mut choices = load(data_dir)?;
    choices.silent_projects.retain(|other| other != project);
    if is_silent {
        choices.silent_projects.push(project.to_string());
    }
    settings_files::save(&data_dir.join(FILE), &choices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_silent_until_it_may_speak_again() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_silent(dir.path(), "/work"));
        set(dir.path(), "/work", true).unwrap();
        set(dir.path(), "/work", true).unwrap();
        assert_eq!(projects(dir.path()).unwrap(), ["/work"]);
        // Somebody who works in the home folder does not silence everything
        assert!(is_silent(dir.path(), "/work") && !is_silent(dir.path(), "/work/site"));
        set(dir.path(), "/work", false).unwrap();
        assert!(!is_silent(dir.path(), "/work"));
        // A damaged file is kept, and does not stand in the way
        std::fs::write(dir.path().join(FILE), "{").unwrap();
        assert!(!is_silent(dir.path(), "/work"));
        set(dir.path(), "/work", true).unwrap();
        assert!(is_silent(dir.path(), "/work") && dir.path().join(format!("{FILE}.damaged")).exists());
    }
}
