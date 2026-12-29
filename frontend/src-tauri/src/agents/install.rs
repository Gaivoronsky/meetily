//! Adds the hooks to the settings of an agent, and takes them away again. Nothing else in the file changes.

use super::Agent;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Seconds that the agent waits. The hook gives up shortly before.
const TIMEOUT: u32 = 30 * 60;

/// Instead of `Stop`, if an error has ended the turn
const FAILURE: &str = "StopFailure";

fn events(agent: Agent) -> &'static [(&'static str, Option<&'static str>)] {
    match agent {
        Agent::ClaudeCode => &[("Stop", None), ("PermissionRequest", None), ("PreToolUse", Some("AskUserQuestion")), (FAILURE, None)],
        Agent::Codex => &[("Stop", None), ("PermissionRequest", None)],
        Agent::Cursor => &[("stop", None)],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installed {
    No,
    /// From a version of Meetily that did not know all of them yet
    Partly,
    Yes,
}

/// The file with the hooks, also where the user has moved it
pub fn settings_file(agent: Agent) -> Option<PathBuf> {
    let (variable, folder, file) = match agent {
        Agent::ClaudeCode => ("CLAUDE_CONFIG_DIR", ".claude", "settings.json"),
        Agent::Codex => ("CODEX_HOME", ".codex", "hooks.json"),
        Agent::Cursor => ("CURSOR_CONFIG_DIR", ".cursor", "hooks.json"),
    };
    let folder = std::env::var_os(variable).map(PathBuf::from).or_else(|| Some(dirs::home_dir()?.join(folder)))?;
    Some(folder.join(file))
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Silent if the app is gone
fn command(program: &Path, data_dir: &Path, agent: Agent) -> String {
    let program = quote(&program.to_string_lossy());
    format!("if [ -x {program} ]; then exec {program} {} {} {}; fi", super::HOOK_FLAG, quote(&data_dir.to_string_lossy()), agent.id())
}

fn read(file: &Path) -> Result<Value> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({})),
        Err(e) => return Err(e.into()),
    };
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let settings: Value = serde_json::from_str(&text).context("The settings of the agent are not valid JSON")?;
    if !settings.is_object() || settings.get("hooks").is_some_and(|hooks| !hooks.is_object()) {
        bail!("The settings of the agent have an unknown form");
    }
    Ok(settings)
}

fn write(file: &Path, settings: &Value) -> Result<()> {
    // The file can be a link into a folder with all the settings of the user
    let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let folder = file.parent().context("The settings of the agent have no folder")?;
    std::fs::create_dir_all(folder)?;
    let mut new = tempfile::NamedTempFile::new_in(folder)?;
    use std::io::Write;
    writeln!(new, "{}", serde_json::to_string_pretty(settings)?)?;
    if let Ok(old) = std::fs::metadata(&file) {
        new.as_file().set_permissions(old.permissions())?;
    }
    new.persist(&file)?;
    Ok(())
}

fn is_own(hook: &Value, data_dir: &Path) -> bool {
    let own = format!(" {} {}", super::HOOK_FLAG, quote(&data_dir.to_string_lossy()));
    hook["command"].as_str().is_some_and(|command| command.contains(&own))
}

/// Which hooks are there, for the program at this place
pub fn installed(agent: Agent, file: &Path, program: &Path, data_dir: &Path) -> Result<Installed> {
    let settings = read(file)?;
    let command = command(program, data_dir, agent);
    // The first version had only Claude Code and did not name it
    let old = (agent == Agent::ClaudeCode).then(|| command.replace(&format!(" {}; fi", agent.id()), "; fi"));
    let is_it = |hook: &Value| hook["command"].as_str().is_some_and(|own| own == command || Some(own) == old.as_deref());
    let is_there = |(event, _): &&(&str, Option<&str>)| {
        let groups = settings["hooks"][event].as_array();
        // Cursor has no groups
        groups.into_iter().flatten().any(|group| {
            is_it(group) || group["hooks"].as_array().into_iter().flatten().any(is_it)
        })
    };
    let count = events(agent).iter().filter(is_there).count();
    Ok(match count {
        0 => Installed::No,
        _ if count < events(agent).len() => Installed::Partly,
        _ => Installed::Yes,
    })
}

/// `knows_failures`: an old version of the agent may refuse all its settings because of a hook that it does not know.
pub fn install(agent: Agent, file: &Path, program: &Path, data_dir: &Path, knows_failures: bool) -> Result<()> {
    // macOS runs an app that was never moved out of its download from a place that changes every time
    if program.to_string_lossy().contains("/AppTranslocation/") {
        bail!("Move Meetily to the Applications folder first");
    }
    let mut settings = read(file)?;
    remove(&mut settings, data_dir);
    if agent == Agent::Cursor && settings.get("version").is_none() {
        settings["version"] = json!(1);
    }
    for (event, matcher) in events(agent).iter().filter(|(event, _)| knows_failures || *event != FAILURE) {
        let command = command(program, data_dir, agent);
        let mut group = match agent {
            // Without a limit for answers one after another
            Agent::Cursor => json!({ "command": command, "timeout": TIMEOUT, "loop_limit": null }),
            _ => json!({ "hooks": [{ "type": "command", "command": command, "timeout": TIMEOUT }] }),
        };
        if let Some(matcher) = matcher {
            group["matcher"] = json!(matcher);
        }
        let groups = &mut settings["hooks"][event];
        match groups {
            Value::Null => *groups = json!([group]),
            Value::Array(groups) => groups.push(group),
            _ => bail!("The hooks of the agent have an unknown form"),
        }
    }
    write(file, &settings)
}

pub fn uninstall(file: &Path, data_dir: &Path) -> Result<()> {
    let mut settings = read(file)?;
    if remove(&mut settings, data_dir) {
        write(file, &settings)?;
    }
    Ok(())
}

/// Also what an older place of the app has left. Returns whether there was something.
fn remove(settings: &mut Value, data_dir: &Path) -> bool {
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else { return false };
    let mut is_changed = false;
    let mut emptied = Vec::new();
    for (event, groups) in hooks.iter_mut() {
        let Some(groups) = groups.as_array_mut() else { continue };
        let mut is_touched = false;
        groups.retain_mut(|group| {
            if is_own(group, data_dir) {
                is_touched = true;
                return false;
            }
            let Some(list) = group.get_mut("hooks").and_then(Value::as_array_mut) else { return true };
            let before = list.len();
            list.retain(|hook| !is_own(hook, data_dir));
            let has_removed = list.len() < before;
            is_touched |= has_removed;
            !(has_removed && list.is_empty())
        });
        is_changed |= is_touched;
        if is_touched && groups.is_empty() {
            emptied.push(event.clone());
        }
    }
    for event in &emptied {
        hooks.shift_remove(event);
    }
    if !emptied.is_empty() && hooks.is_empty() {
        settings.as_object_mut().map(|settings| settings.shift_remove("hooks"));
    }
    is_changed
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAM: &str = "/Applications/It's mine.app/meetily";
    const DATA: &str = "/Users/me/Library/Application Support/x";

    fn check(before: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(&file, before).unwrap();
        (dir, file)
    }

    #[test]
    fn the_rest_of_the_settings_stays_as_it_was() {
        let before = r#"{
  "model": "opus",
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "say done"
          }
        ]
      }
    ]
  },
  "a": 1
}
"#;
        let (_dir, file) = check(before);
        let (program, data) = (Path::new(PROGRAM), Path::new(DATA));
        assert_eq!(installed(Agent::ClaudeCode, &file, program, data).unwrap(), Installed::No);
        install(Agent::ClaudeCode, &file, program, data, true).unwrap();
        // Twice is the same as once
        install(Agent::ClaudeCode, &file, program, data, true).unwrap();
        assert_eq!(installed(Agent::ClaudeCode, &file, program, data).unwrap(), Installed::Yes);
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(settings["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert_eq!(settings["hooks"]["PreToolUse"][0]["matcher"], "AskUserQuestion");
        let command = settings["hooks"]["Stop"][1]["hooks"][0]["command"].as_str().unwrap();
        let expected = r"if [ -x '/Applications/It'\''s mine.app/meetily' ]; then exec '/Applications/It'\''s mine.app/meetily' --agent-hook '/Users/me/Library/Application Support/x' claude-code; fi";
        assert_eq!(command, expected);
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text.replace(" claude-code; fi", "; fi")).unwrap();
        assert_eq!(installed(Agent::ClaudeCode, &file, program, data).unwrap(), Installed::Yes);
        // The app has moved
        assert_eq!(installed(Agent::ClaudeCode, &file, Path::new("/elsewhere"), data).unwrap(), Installed::No);
        uninstall(&file, data).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    }

    #[test]
    fn hooks_of_an_older_version_can_be_completed() {
        let (_dir, file) = check("{}\n");
        let (program, data) = (Path::new(PROGRAM), Path::new(DATA));
        // As before there was a hook for errors, and for a Claude Code that does not know it
        install(Agent::ClaudeCode, &file, program, data, false).unwrap();
        assert!(!std::fs::read_to_string(&file).unwrap().contains(FAILURE));
        assert_eq!(installed(Agent::ClaudeCode, &file, program, data).unwrap(), Installed::Partly);
        install(Agent::ClaudeCode, &file, program, data, true).unwrap();
        assert_eq!(installed(Agent::ClaudeCode, &file, program, data).unwrap(), Installed::Yes);
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(events(Agent::ClaudeCode).iter().all(|(event, _)| settings["hooks"][event].as_array().unwrap().len() == 1));
        uninstall(&file, data).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}\n");
    }

    #[test]
    fn a_new_file_is_made_and_a_damaged_one_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".claude/settings.json");
        install(Agent::ClaudeCode, &file, Path::new(PROGRAM), Path::new(DATA), true).unwrap();
        uninstall(&file, Path::new(DATA)).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}\n");
        for damaged in ["{ \"model\": ", "[]", "{ \"hooks\": 5 }"] {
            let (_dir, file) = check(damaged);
            assert!(install(Agent::ClaudeCode, &file, Path::new(PROGRAM), Path::new(DATA), true).is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), damaged);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_hook_without_its_app_is_silent() {
        let run = |program: &str| {
            let command = command(Path::new(program), Path::new("/it's"), Agent::Codex);
            std::process::Command::new("/bin/sh").args(["-c", &command]).output().unwrap()
        };
        let gone = run("/nowhere/meetily");
        assert!(gone.status.success() && gone.stdout.is_empty() && gone.stderr.is_empty());
        assert_eq!(String::from_utf8_lossy(&run("/bin/echo").stdout), "--agent-hook /it's codex\n");
        let moved = Path::new("/private/var/folders/x/AppTranslocation/1/d/Meetily.app/meetily");
        assert!(install(Agent::ClaudeCode, Path::new("/nowhere"), moved, Path::new("/x"), true).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link() {
        let (dir, file) = check("{}");
        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        install(Agent::ClaudeCode, &link, Path::new(PROGRAM), Path::new(DATA), true).unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(std::fs::read_to_string(&file).unwrap().contains("--agent-hook"));
    }

    #[test]
    fn every_agent_gets_its_own_form() {
        let (program, data) = (Path::new(PROGRAM), Path::new(DATA));
        for (agent, before) in [(Agent::Codex, "{}\n"), (Agent::Cursor, "{\n  \"version\": 1\n}\n")] {
            let (_dir, file) = check(before);
            install(agent, &file, program, data, false).unwrap();
            assert_eq!(installed(agent, &file, program, data).unwrap(), Installed::Yes);
            let settings: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            let command = if agent == Agent::Cursor { &settings["hooks"]["stop"][0] } else { &settings["hooks"]["Stop"][0]["hooks"][0] };
            assert!(command["command"].as_str().unwrap().ends_with(&format!("{}; fi", agent.id())));
            uninstall(&file, data).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        }
    }
}
