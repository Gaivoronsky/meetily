//! Adds the hooks to the settings of an agent, and takes them away again. Nothing else in the file changes.
//! OpenCode and Pi have no such list. They load a small program from a file of its own, which is written here. DeepSeek
//! Harness has both: a program, and a file with the plugins of the user, which gets a row for it.

use super::Agent;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Seconds that the agent waits. The hook gives up shortly before.
const TIMEOUT: u32 = 30 * 60;

/// Instead of `Stop`, if an error has ended the turn
const FAILURE: &str = "StopFailure";
/// The end of the name of the copy
const COPY: &str = ".before-tandem";
/// The name of the app in the files of the agents. What it has installed as Meetily keeps that name until the agent is
/// switched off: the files, the row and the texts in them.
const NAME: &str = "tandem";
const OLD_NAME: &str = "meetily";
/// What DeepSeek Harness gets in its file. It finds the plugin next to this file:
/// <https://github.com/deepseek-ai/deepseek-harness/blob/master/packages/boot/app-boot/README.md#profiles>
const ROW: &str = include_str!("plugins/deepseek.yml");
/// The line of a plugin that gets the hook
const PLUGIN_COMMAND: &str = "const COMMAND = []";

fn events(agent: Agent) -> &'static [(&'static str, Option<&'static str>)] {
    match agent {
        Agent::ClaudeCode => &[("Stop", None), ("PermissionRequest", None), ("PreToolUse", Some("AskUserQuestion")), (FAILURE, None)],
        Agent::Codex => &[("Stop", None), ("PermissionRequest", None), ("PreToolUse", Some("request_user_input"))],
        // Only the first one has the last message. Grok reads this file too, and would run it after every tool.
        Agent::Cursor => &[("afterAgentResponse", Some("AgentResponse")), ("stop", None)],
        Agent::Grok => &[("Stop", None), (FAILURE, None), ("Notification", Some("permission_prompt")), ("PreToolUse", Some("ask_user_question"))],
        Agent::OpenCode | Agent::Pi | Agent::DeepSeek => &[],
    }
}

/// A text of plugins/ as it is installed under this name
fn named(text: &str, name: &str) -> String {
    if name == OLD_NAME { text.replace("Tandem", "Meetily").replace(NAME, OLD_NAME) } else { text.to_string() }
}

/// The plugin of an agent that has no list of hooks, for the program at this place
fn plugin(agent: Agent, program: &Path, data_dir: &Path, name: &str) -> Option<String> {
    let text = match agent {
        Agent::OpenCode => include_str!("plugins/opencode.js"),
        Agent::Pi => include_str!("plugins/pi.js"),
        Agent::DeepSeek => include_str!("plugins/deepseek.js"),
        _ => return None,
    };
    Some(named(text, name).replacen(PLUGIN_COMMAND, &plugin_command(agent, program, data_dir), 1))
}

fn plugin_command(agent: Agent, program: &Path, data_dir: &Path) -> String {
    let words = [&*program.to_string_lossy(), super::HOOK_FLAG, &*data_dir.to_string_lossy(), agent.id()];
    format!("const COMMAND = {}", json!(words))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installed {
    No,
    /// From a version of Tandem that did not know all of them yet
    Partly,
    Yes,
}

/// The folder with everything of the agent, also where the user has moved it
pub fn folder(agent: Agent) -> Option<PathBuf> {
    let (variable, folder) = match agent {
        Agent::ClaudeCode => ("CLAUDE_CONFIG_DIR", ".claude"),
        Agent::Codex => ("CODEX_HOME", ".codex"),
        Agent::Cursor => ("CURSOR_CONFIG_DIR", ".cursor"),
        Agent::Grok => ("GROK_HOME", ".grok"),
        Agent::OpenCode => ("OPENCODE_CONFIG_DIR", ".config/opencode"),
        Agent::Pi => ("PI_CODING_AGENT_DIR", ".pi/agent"),
        Agent::DeepSeek => ("DSH_HOME", ".dsh"),
    };
    std::env::var_os(variable).map(PathBuf::from).or_else(|| Some(dirs::home_dir()?.join(folder)))
}

/// The file with the hooks. Those of Grok, OpenCode and Pi belong to Tandem alone.
pub fn settings_file(agent: Agent, data_dir: &Path) -> Option<PathBuf> {
    Some(file_in(&folder(agent)?, agent, data_dir))
}

fn file_in(folder: &Path, agent: Agent, data_dir: &Path) -> PathBuf {
    let old = folder.join(file_name(agent, OLD_NAME));
    if is_installed_at(&old, data_dir) { old } else { folder.join(file_name(agent, NAME)) }
}

fn file_name(agent: Agent, name: &str) -> String {
    match agent {
        Agent::ClaudeCode => "settings.json".into(),
        Agent::Codex | Agent::Cursor => "hooks.json".into(),
        Agent::Grok => format!("hooks/{name}.json"),
        Agent::OpenCode => format!("plugins/{name}/tui.js"),
        Agent::Pi => format!("extensions/{name}.js"),
        // For all profiles
        Agent::DeepSeek => "cordis.patch.yml".into(),
    }
}

/// Whether the app with these data has written this file. One that cannot be read counts, so that the user hears of it.
fn is_installed_at(file: &Path, data_dir: &Path) -> bool {
    match std::fs::read(file) {
        Ok(text) => {
            let (text, data_dir) = (String::from_utf8_lossy(&text), data_dir.to_string_lossy());
            // In a command, which is in quotes for the shell and then in JSON, or in the list of a plugin
            let command = json!(format!("{} {}", super::HOOK_FLAG, quote(&data_dir))).to_string();
            text.contains(command.trim_matches('"')) || text.contains(&own_words(&data_dir))
        }
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

/// A part of the list with the command in a plugin
fn own_words(data_dir: &str) -> String {
    json!([super::HOOK_FLAG, data_dir]).to_string().trim_matches(['[', ']']).to_string()
}

/// The name under which it is installed, or will be
fn name(agent: Agent, file: &Path, data_dir: &Path) -> &'static str {
    let is_old = match agent {
        Agent::DeepSeek => {
            let plugin = plugin_file(agent, file, OLD_NAME);
            // Or somebody has deleted it, and its row leads nowhere
            is_installed_at(&plugin, data_dir) || !plugin.exists() && read_text(file).is_ok_and(|text| is_listed(&text, OLD_NAME))
        }
        _ => file.ends_with(file_name(agent, OLD_NAME)),
    };
    if is_old { OLD_NAME } else { NAME }
}

/// Where the plugin is. Only DeepSeek Harness has it not in the file of the settings.
fn plugin_file(agent: Agent, file: &Path, name: &str) -> PathBuf {
    if agent == Agent::DeepSeek { file.with_file_name(name).join("plugin.mjs") } else { file.to_path_buf() }
}

fn is_comment(line: &str) -> bool {
    line.trim().is_empty() || line.trim_start().starts_with('#')
}

/// Also after somebody has formatted the file
fn is_listed(text: &str, name: &str) -> bool {
    let plugin = format!("./{name}/plugin.mjs");
    text.lines().any(|line| !is_comment(line) && line.contains(&plugin))
}

/// With the row of Tandem before everything else. A mistake in this file, and DeepSeek Harness does not start: so only a
/// list whose rows begin at the edge is changed, or the empty one, which is written as `[]`.
fn list(text: &str, name: &str) -> Result<String> {
    let rest = match text.lines().find(|line| !is_comment(line)) {
        None => text.to_string(),
        Some(line) if line == "-" || line.starts_with("- ") => text.to_string(),
        Some(line) if line.trim_end() == "[]" => {
            text.split_inclusive('\n').filter(|line| line.trim_end() != "[]").collect()
        }
        Some(_) => bail!("The settings of the agent have an unknown form"),
    };
    Ok(format!("{}{rest}", named(ROW, name)))
}

fn unlist(text: &str, name: &str) -> Result<String> {
    let mut rest = text.replacen(&named(ROW, name), "", 1);
    if is_listed(&rest, name) {
        bail!("The lines of Tandem in this file were changed, so take them out there");
    }
    // DeepSeek Harness does not start with a file that has only comments
    if rest.lines().all(is_comment) {
        if !rest.is_empty() && !rest.ends_with('\n') {
            rest.push('\n');
        }
        rest.push_str("[]\n");
    }
    Ok(rest)
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Silent if the app is gone
fn command(program: &Path, data_dir: &Path, agent: Agent) -> String {
    let program = quote(&program.to_string_lossy());
    format!("if [ -x {program} ]; then exec {program} {} {} {}; fi", super::HOOK_FLAG, quote(&data_dir.to_string_lossy()), agent.id())
}

/// Empty if there is no file
fn read_text(file: &Path) -> Result<String> {
    match std::fs::read_to_string(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        text => Ok(text?),
    }
}

fn read(file: &Path) -> Result<Value> {
    let text = read_text(file)?;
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
    write_text(file, &format!("{}\n", serde_json::to_string_pretty(settings)?))
}

fn write_text(file: &Path, text: &str) -> Result<()> {
    // The file can be a link into a folder with all the settings of the user
    let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let folder = file.parent().context("The settings of the agent have no folder")?;
    std::fs::create_dir_all(folder)?;
    let mut new = tempfile::NamedTempFile::new_in(folder)?;
    use std::io::Write;
    new.write_all(text.as_bytes())?;
    if let Ok(old) = std::fs::metadata(&file) {
        new.as_file().set_permissions(old.permissions())?;
    }
    new.persist(&file)?;
    Ok(())
}

/// The file as it was before the hooks came, next to it
fn keep_copy(file: &Path) -> Result<()> {
    let mut name = file.file_name().context("The settings of the agent have no name")?.to_os_string();
    name.push(COPY);
    let copy = file.with_file_name(name);
    // The one from the last time can be read-only, as the file was
    let _ = std::fs::remove_file(&copy);
    std::fs::copy(file, copy).context("The settings of the agent cannot be copied")?;
    Ok(())
}

fn is_own(hook: &Value, data_dir: &Path) -> bool {
    let own = format!(" {} {}", super::HOOK_FLAG, quote(&data_dir.to_string_lossy()));
    hook["command"].as_str().is_some_and(|command| command.contains(&own))
}

/// Which hooks are there, for the program at this place
pub fn installed(agent: Agent, file: &Path, program: &Path, data_dir: &Path) -> Result<Installed> {
    let name = name(agent, file, data_dir);
    if let Some(plugin) = plugin(agent, program, data_dir, name) {
        let found = read_text(&plugin_file(agent, file, name))?;
        let is_loaded = agent != Agent::DeepSeek || is_listed(&read_text(file)?, name);
        return Ok(match is_loaded && found.contains(&plugin_command(agent, program, data_dir)) {
            true if found == plugin => Installed::Yes,
            // As another version has written it
            true => Installed::Partly,
            false => Installed::No,
        });
    }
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

/// A hook as it stands in the list of its event
fn group(agent: Agent, matcher: Option<&str>, command: &str) -> Value {
    let mut group = match agent {
        // Without a limit for answers one after another
        Agent::Cursor => json!({ "command": command, "timeout": TIMEOUT, "loop_limit": null }),
        _ => json!({ "hooks": [{ "type": "command", "command": command, "timeout": TIMEOUT }] }),
    };
    if let Some(matcher) = matcher {
        group["matcher"] = json!(matcher);
    }
    group
}

/// `knows_failures`: an old version of the agent may refuse all its settings because of a hook that it does not know.
pub fn install(agent: Agent, file: &Path, program: &Path, data_dir: &Path, knows_failures: bool) -> Result<()> {
    // macOS runs an app that was never moved out of its download from a place that changes every time
    if program.to_string_lossy().contains("/AppTranslocation/") {
        bail!("Move Tandem to the Applications folder first");
    }
    let name = name(agent, file, data_dir);
    if let Some(plugin) = plugin(agent, program, data_dir, name) {
        let place = plugin_file(agent, file, name);
        let found = read_text(&place)?;
        if !found.is_empty() && !found.contains(super::HOOK_FLAG) {
            bail!("There is another file in the place of the plugin");
        }
        if let Some(other) = other_app(&found, program, data_dir) {
            bail!("Another app is connected here: {}. Switch it off there first.", other.display());
        }
        if agent != Agent::DeepSeek {
            return write_text(&place, &plugin);
        }
        let text = read_text(file)?;
        let listed = if is_listed(&text, name) { None } else { Some(list(&text, name)?) };
        // Before its row, which would lead nowhere
        write_text(&place, &plugin)?;
        let Some(listed) = listed else { return Ok(()) };
        if file.exists() {
            keep_copy(file)?;
        }
        return write_text(file, &listed);
    }
    let mut settings = read(file)?;
    let command = command(program, data_dir, agent);
    let known = events(agent).iter().filter(|(event, _)| knows_failures || *event != FAILURE);
    let wanted: Vec<(&str, Value)> = known.map(|(event, matcher)| (*event, group(agent, *matcher, &command))).collect();
    let had_hooks = remove(&mut settings, data_dir, &wanted);
    if !had_hooks && file.exists() {
        keep_copy(file)?;
    }
    if agent == Agent::Cursor && settings.get("version").is_none() {
        settings["version"] = json!(1);
    }
    for (event, group) in wanted {
        let groups = &mut settings["hooks"][event];
        match groups {
            Value::Null => *groups = json!([group]),
            Value::Array(groups) if groups.contains(&group) => {}
            Value::Array(groups) => groups.push(group),
            _ => bail!("The hooks of the agent have an unknown form"),
        }
    }
    write(file, &settings)
}

pub fn uninstall(agent: Agent, file: &Path, data_dir: &Path) -> Result<()> {
    if matches!(agent, Agent::OpenCode | Agent::Pi | Agent::DeepSeek) {
        // Written by the app with these data, wherever it was then
        let name = name(agent, file, data_dir);
        let place = plugin_file(agent, file, name);
        if read_text(&place)?.contains(&own_words(&data_dir.to_string_lossy())) {
            // The row before the plugin, so that it never leads nowhere
            let text = if agent == Agent::DeepSeek { read_text(file)? } else { String::new() };
            if is_listed(&text, name) {
                write_text(file, &unlist(&text, name)?)?;
            }
            std::fs::remove_file(&place)?;
            // The folder of the plugin, if nothing else is in it
            if let Some(folder) = place.parent().filter(|_| agent != Agent::Pi) {
                let _ = std::fs::remove_dir(folder);
            }
        }
        return Ok(());
    }
    let mut settings = read(file)?;
    if remove(&mut settings, data_dir, &[]) {
        // Only this file was not there before the hooks
        if agent == Agent::Grok && settings == json!({}) {
            std::fs::remove_file(file)?;
        } else {
            write(file, &settings)?;
        }
    }
    Ok(())
}

/// After the app was moved or renamed its hooks lead to `program` again. Returns whether something was changed: only
/// commands that are exactly as this app has written them for its data, and only if their program is gone. The rest of the
/// file stays as it is, letter by letter.
pub fn repair(agent: Agent, file: &Path, program: &Path, data_dir: &Path) -> Result<bool> {
    let place = plugin_file(agent, file, name(agent, file, data_dir));
    let text = read_text(&place)?;
    let new = if plugin(agent, program, data_dir, NAME).is_some() {
        repaired_plugin(agent, &text, program, data_dir)
    } else {
        repaired_hooks(agent, &text, &read(&place)?, program, data_dir)?
    };
    // Somebody has locked it on purpose
    if new == text || std::fs::metadata(&place)?.permissions().readonly() {
        return Ok(false);
    }
    write_text(&place, &new)?;
    Ok(true)
}

/// The words of the command in a plugin
fn words(line: &str) -> Option<Vec<String>> {
    serde_json::from_str(line.strip_prefix("const COMMAND = ")?).ok()
}

/// The app of a plugin, if that is a Tandem with other data that is still there. The agent has one place for all of them.
fn other_app(plugin: &str, program: &Path, data_dir: &Path) -> Option<PathBuf> {
    let words = plugin.lines().find_map(words)?;
    let (other, other_data) = (PathBuf::from(words.first()?), Path::new(words.get(2)?));
    let is_other = other != program && other_data != data_dir && other.exists();
    is_other.then(|| crate::moved::bundle(&other).unwrap_or(&other).to_path_buf())
}

fn repaired_plugin(agent: Agent, text: &str, program: &Path, data_dir: &Path) -> String {
    let own = plugin_command(agent, program, data_dir);
    let lost = text.lines().find(|line| {
        words(line).and_then(|words| words.into_iter().next()).is_some_and(|old| {
            plugin_command(agent, old.as_ref(), data_dir) == **line && crate::moved::is_gone(old.as_ref())
        })
    });
    lost.map_or_else(|| text.to_string(), |lost| text.replacen(lost, &own, 1))
}

fn repaired_hooks(agent: Agent, text: &str, settings: &Value, program: &Path, data_dir: &Path) -> Result<String> {
    let mut wanted = settings.clone();
    let mut new = text.to_string();
    for hook in hooks_in(&mut wanted) {
        let Some(old) = hook["command"].as_str().and_then(|own| old_program(agent, own, data_dir)).filter(|old| crate::moved::is_gone(old)) else { continue };
        // Its first version did not name the agent, and stays like that
        let command = hook["command"].as_str().unwrap_or_default().replace(&quote(&old.to_string_lossy()), &quote(&program.to_string_lossy()));
        new = new.replace(&hook["command"].to_string(), &json!(command).to_string());
        hook["command"] = json!(command);
    }
    if serde_json::from_str::<Value>(&new).ok().is_none_or(|new| new != wanted) && new != text {
        bail!("The hooks are written in another way");
    }
    Ok(new)
}

/// All of them, in groups or without
fn hooks_in(settings: &mut Value) -> Vec<&mut Value> {
    let groups = settings.get_mut("hooks").and_then(Value::as_object_mut).into_iter().flat_map(|hooks| hooks.values_mut());
    let groups = groups.filter_map(Value::as_array_mut).flatten();
    groups.flat_map(|group| match group.get("hooks").is_some_and(Value::is_array) {
        true => group["hooks"].as_array_mut().into_iter().flatten().collect::<Vec<_>>(),
        false => vec![group],
    }).collect()
}

/// The program in a command that this app has written for its data
fn old_program(agent: Agent, own: &str, data_dir: &Path) -> Option<PathBuf> {
    let quoted = own.strip_prefix("if [ -x ")?.split_once(" ]; then exec ")?.0;
    let old = PathBuf::from(quoted.strip_prefix('\'')?.strip_suffix('\'')?.replace(r"'\''", "'"));
    let command = command(&old, data_dir, agent);
    let is_first = || agent == Agent::ClaudeCode && command.replace(&format!(" {}; fi", agent.id()), "; fi") == own;
    (command == own || is_first()).then_some(old)
}

/// Also what an older place of the app has left. Returns whether there was something.
/// `wanted` stays where it is: Codex trusts a hook by its place in the list, so a hook of the user that moves up is
/// skipped until the user trusts it again (`hook_key` in <https://github.com/openai/codex/blob/main/codex-rs/hooks/src/lib.rs>).
fn remove(settings: &mut Value, data_dir: &Path, wanted: &[(&str, Value)]) -> bool {
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else { return false };
    let mut is_found = false;
    let mut emptied = Vec::new();
    for (event, groups) in hooks.iter_mut() {
        let Some(groups) = groups.as_array_mut() else { continue };
        let mut is_touched = false;
        groups.retain_mut(|group| {
            if wanted.iter().any(|(name, wanted)| name == event && wanted == group) {
                is_found = true;
                return true;
            }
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
        is_found |= is_touched;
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
    is_found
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
        uninstall(Agent::ClaudeCode, &file, data).unwrap();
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
        uninstall(Agent::ClaudeCode, &file, data).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}\n");
    }

    #[test]
    fn a_new_file_is_made_and_a_damaged_one_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".claude/settings.json");
        install(Agent::ClaudeCode, &file, Path::new(PROGRAM), Path::new(DATA), true).unwrap();
        uninstall(Agent::ClaudeCode, &file, Path::new(DATA)).unwrap();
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
        let moved = Path::new("/private/var/folders/x/AppTranslocation/1/d/Tandem.app/meetily");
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
            // Nothing that the agent does without asking needs an answer
            let hooks = settings["hooks"].as_object().unwrap();
            assert!(hooks.keys().all(|event| !event.starts_with("before") && event != "preToolUse"));
            assert!(hooks.get("PreToolUse").is_none_or(|groups| groups.as_array().unwrap().iter().all(|group| group["matcher"] == "request_user_input")));
            uninstall(agent, &file, data).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        }
    }

    #[test]
    fn the_file_is_copied_before_the_first_change() {
        let before = "{ \"env\": { \"A\": \"b\" } }";
        let (dir, file) = check(before);
        let copy = dir.path().join("settings.json.before-tandem");
        let (program, data) = (Path::new(PROGRAM), Path::new(DATA));
        install(Agent::ClaudeCode, &file, program, data, false).unwrap();
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), before);
        // The hooks are there already, so this is not the file of the user alone
        install(Agent::ClaudeCode, &file, program, data, true).unwrap();
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), before);
        // Another beginning has another copy
        uninstall(Agent::ClaudeCode, &file, data).unwrap();
        std::fs::write(&file, "{}").unwrap();
        install(Agent::ClaudeCode, &file, program, data, true).unwrap();
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "{}");
        // Nothing to copy, and nothing to change
        let new = dir.path().join("hooks.json");
        install(Agent::Codex, &new, program, data, true).unwrap();
        assert!(!dir.path().join("hooks.json.before-tandem").exists());
    }

    #[test]
    fn an_older_codex_and_cursor_are_offered_the_new_hooks() {
        let (program, data) = (Path::new(PROGRAM), Path::new(DATA));
        for (agent, new) in [(Agent::Codex, "PreToolUse"), (Agent::Cursor, "afterAgentResponse")] {
            let (_dir, file) = check("{}");
            install(agent, &file, program, data, true).unwrap();
            let mut settings = read(&file).unwrap();
            let first = settings["hooks"].clone();
            settings["hooks"].as_object_mut().unwrap().shift_remove(new);
            write(&file, &settings).unwrap();
            assert_eq!(installed(agent, &file, program, data).unwrap(), Installed::Partly);
            install(agent, &file, program, data, true).unwrap();
            assert_eq!(read(&file).unwrap()["hooks"], first);
        }
    }

    #[test]
    fn a_new_hook_moves_none_that_is_there() {
        let (_dir, file) = check("{}");
        let (program, data) = (Path::new(PROGRAM), Path::new(DATA));
        install(Agent::Codex, &file, program, data, true).unwrap();
        // The user has added one behind it, before there was a hook for questions
        let mut settings = read(&file).unwrap();
        settings["hooks"]["Stop"].as_array_mut().unwrap().push(json!({ "hooks": [{ "type": "command", "command": "say done" }] }));
        settings["hooks"].as_object_mut().unwrap().shift_remove("PreToolUse");
        write(&file, &settings).unwrap();
        install(Agent::Codex, &file, program, data, true).unwrap();
        let hooks = &read(&file).unwrap()["hooks"];
        assert_eq!(hooks["Stop"], settings["hooks"]["Stop"]);
        assert_eq!((hooks["PermissionRequest"].as_array().unwrap().len(), hooks["PreToolUse"].as_array().unwrap().len()), (1, 1));
        // Another place of the app is another hook
        install(Agent::Codex, &file, Path::new("/elsewhere"), data, true).unwrap();
        let hooks = &read(&file).unwrap()["hooks"];
        assert_eq!((hooks["Stop"].as_array().unwrap().len(), hooks["PreToolUse"].as_array().unwrap().len()), (2, 1));
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_is_read_only_can_be_copied_again() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, file) = check("{}");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
        let (program, data) = (Path::new(PROGRAM), Path::new(DATA));
        for _ in 0..2 {
            install(Agent::ClaudeCode, &file, program, data, true).unwrap();
            uninstall(Agent::ClaudeCode, &file, data).unwrap();
        }
        let copy = std::fs::metadata(dir.path().join("settings.json.before-tandem")).unwrap();
        assert_eq!(copy.permissions().mode() & 0o777, 0o444);
    }

    #[test]
    fn a_file_of_its_own_comes_and_goes() {
        let (program, data) = (Path::new(PROGRAM), Path::new(DATA));
        let own = [(Agent::Grok, "hooks/tandem.json"), (Agent::OpenCode, "plugins/tandem/tui.js"), (Agent::Pi, "extensions/tandem.js")];
        // From before the app got its name
        let old = [(Agent::Grok, "hooks/meetily.json"), (Agent::OpenCode, "plugins/meetily/tui.js"), (Agent::Pi, "extensions/meetily.js")];
        for (agent, name) in own.into_iter().chain(old) {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join(name);
            assert_eq!(file_in(dir.path(), agent, data), dir.path().join(file_name(agent, NAME)));
            assert_eq!(installed(agent, &file, program, data).unwrap(), Installed::No);
            install(agent, &file, program, data, true).unwrap();
            install(agent, &file, program, data, true).unwrap();
            assert_eq!(installed(agent, &file, program, data).unwrap(), Installed::Yes);
            assert_eq!(installed(agent, &file, Path::new("/elsewhere"), data).unwrap(), Installed::No);
            assert_eq!(file_in(dir.path(), agent, data), file);
            // An app with other data gets a file of its own
            assert_eq!(file_in(dir.path(), agent, Path::new("/other")), dir.path().join(file_name(agent, NAME)));
            let is_old = name.contains(OLD_NAME);
            assert!(agent == Agent::Grok || std::fs::read_to_string(&file).unwrap().starts_with(if is_old { "// Made by Meetily for" } else { "// Made by Tandem for" }));
            if agent == Agent::Grok {
                // Grok would run them without a matcher for every notice and before every tool
                let hooks = &read(&file).unwrap()["hooks"];
                assert_eq!((&hooks["Notification"][0]["matcher"], &hooks["PreToolUse"][0]["matcher"]), (&json!("permission_prompt"), &json!("ask_user_question")));
                assert_eq!(hooks.as_object().unwrap().len(), 4);
            }
            // An app with other data leaves it alone
            uninstall(agent, &file, Path::new("/other")).unwrap();
            assert!(file.exists());
            uninstall(agent, &file, data).unwrap();
            uninstall(agent, &file, data).unwrap();
            assert!(!file.exists() && file.parent().unwrap().exists() != (agent == Agent::OpenCode));
        }
    }

    #[test]
    fn the_plugin_of_a_second_tandem_is_not_replaced() {
        let (program, data) = (Path::new(PROGRAM), Path::new(DATA));
        for agent in [Agent::OpenCode, Agent::Pi, Agent::DeepSeek] {
            let dir = tempfile::tempdir().unwrap();
            let (file, other) = (dir.path().join(file_name(agent, NAME)), dir.path().join("Second.app"));
            std::fs::write(&other, "").unwrap();
            install(agent, &file, &other, Path::new("/other"), true).unwrap();
            let place = plugin_file(agent, &file, NAME);
            let before = std::fs::read_to_string(&place).unwrap();
            let refusal = install(agent, &file, program, data, true).unwrap_err().to_string();
            assert!(refusal.contains("Second.app"), "{refusal}");
            assert!(!repair(agent, &file, program, data).unwrap());
            assert_eq!(std::fs::read_to_string(&place).unwrap(), before);
            // This app is in its place now, with data of its own
            install(agent, &file, &other, data, true).unwrap();
            assert_eq!(installed(agent, &file, &other, data).unwrap(), Installed::Yes);
            // Or it is gone
            install(agent, &file, &other, Path::new("/other"), true).unwrap();
            std::fs::remove_file(&other).unwrap();
            install(agent, &file, program, data, true).unwrap();
            assert_eq!(installed(agent, &file, program, data).unwrap(), Installed::Yes);
        }
    }

    #[test]
    fn deepseek_harness_gets_a_plugin_and_a_row_for_it() {
        let (program, data, agent) = (Path::new(PROGRAM), Path::new(DATA), Agent::DeepSeek);
        let mine = "- id: tool-session-control\n  disabled: false\n";
        let cases = [
            // (the file before, what stands behind the row, the file after that)
            (None, "", "[]\n"),
            (Some("[]\n"), "", "[]\n"),
            (Some(mine), mine, mine),
            (Some("# Mine\n\n[]\n"), "# Mine\n\n", "# Mine\n\n[]\n"),
            (Some("# Mine\n-\n  id: a"), "# Mine\n-\n  id: a", "# Mine\n-\n  id: a"),
            // Broken already: DeepSeek Harness does not start with only a comment
            (Some("# Mine"), "# Mine", "# Mine\n[]\n"),
        ];
        for (before, behind, after) in cases {
            let dir = tempfile::tempdir().unwrap();
            let (file, plugin) = (dir.path().join("cordis.patch.yml"), dir.path().join("tandem/plugin.mjs"));
            if let Some(before) = before {
                std::fs::write(&file, before).unwrap();
            }
            let state = |program: &Path| installed(agent, &file, program, data).unwrap();
            assert_eq!(state(program), Installed::No);
            install(agent, &file, program, data, true).unwrap();
            install(agent, &file, program, data, true).unwrap();
            assert_eq!((state(program), state(Path::new("/elsewhere"))), (Installed::Yes, Installed::No));
            assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{ROW}{behind}"));
            let copy = std::fs::read_to_string(dir.path().join("cordis.patch.yml.before-tandem")).ok();
            assert_eq!(copy.as_deref(), before);
            // From an older version
            let text = std::fs::read_to_string(&plugin).unwrap();
            std::fs::write(&plugin, plugin_command(agent, program, data)).unwrap();
            assert_eq!(state(program), Installed::Partly);
            install(agent, &file, program, data, true).unwrap();
            assert_eq!(std::fs::read_to_string(&plugin).unwrap(), text);
            // An app with other data leaves it alone
            uninstall(agent, &file, Path::new("/other")).unwrap();
            assert_eq!(state(program), Installed::Yes);
            uninstall(agent, &file, data).unwrap();
            uninstall(agent, &file, data).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
            assert!(!plugin.parent().unwrap().exists() && state(program) == Installed::No);
        }
    }

    #[test]
    fn a_file_of_deepseek_harness_in_another_form_is_left_alone() {
        let (program, data, agent) = (Path::new(PROGRAM), Path::new(DATA), Agent::DeepSeek);
        // One wrong line, and it would not start any more
        for unknown in ["  - id: a\n", "---\n- id: a\n", "[{ id: a }]\n", "a: 1\n", "\u{feff}- id: a\n", "\u{feff}# Mine\n- id: a\n"] {
            let (dir, file) = check(unknown);
            assert!(install(agent, &file, program, data, true).is_err(), "{unknown}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), unknown);
            assert!(!dir.path().join("tandem").exists());
        }
        // Somebody has formatted the row: it works, and nobody knows what else belongs to it now
        let (dir, file) = check("[]\n");
        install(agent, &file, program, data, true).unwrap();
        let formatted = "- insert:\n  - {id: tandem, name: ./tandem/plugin.mjs}\n";
        std::fs::write(&file, formatted).unwrap();
        install(agent, &file, program, data, true).unwrap();
        assert_eq!(installed(agent, &file, program, data).unwrap(), Installed::Yes);
        assert!(uninstall(agent, &file, data).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), formatted);
        assert!(dir.path().join("tandem/plugin.mjs").exists());
        // Switched off by hand
        std::fs::write(&file, ROW.replace("- insert", "# - insert").replace("    ", "#   ")).unwrap();
        assert_eq!(installed(agent, &file, program, data).unwrap(), Installed::No);
    }

    #[test]
    fn a_plugin_replaces_only_a_plugin_of_the_app() {
        let (program, data) = (Path::new(PROGRAM), Path::new(DATA));
        for agent in [Agent::OpenCode, Agent::Pi] {
            let (_dir, file) = check("export default () => {}");
            assert!(install(agent, &file, program, data, true).is_err());
            uninstall(agent, &file, data).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "export default () => {}");
            std::fs::remove_file(&file).unwrap();
            install(agent, &file, program, data, true).unwrap();
            let text = std::fs::read_to_string(&file).unwrap();
            let command = format!(r#"const COMMAND = ["{PROGRAM}","--agent-hook","{DATA}","{}"]"#, agent.id());
            assert!(text.contains(&command) && !text.contains(PLUGIN_COMMAND), "{text}");
            // From an older version
            std::fs::write(&file, format!("{command}\n")).unwrap();
            assert_eq!(installed(agent, &file, program, data).unwrap(), Installed::Partly);
            install(agent, &file, program, data, true).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        }
    }

    /// The file with the settings of DeepSeek Harness, as the app has left it when it was called Meetily
    const OLD_ROW: &str = "# Made by Meetily for \"Answer coding agents by voice\". Its settings remove these lines, so do not change them.\n- insert:\n    - id: meetily\n      name: './meetily/plugin.mjs'\n";

    #[test]
    fn the_old_row_of_deepseek_harness_is_known_and_goes() {
        let (program, data, agent) = (Path::new(PROGRAM), Path::new(DATA), Agent::DeepSeek);
        let (dir, _) = check("");
        let (file, old) = (dir.path().join("cordis.patch.yml"), dir.path().join("meetily/plugin.mjs"));
        let write = |rows: &str, plugin: &str| {
            std::fs::create_dir_all(old.parent().unwrap()).unwrap();
            std::fs::write(&file, rows).unwrap();
            std::fs::write(&old, plugin).unwrap();
        };
        let mine = format!("{OLD_ROW}- id: mine\n");
        write(&mine, &plugin(agent, program, data, OLD_NAME).unwrap());
        assert_eq!(installed(agent, &file, program, data).unwrap(), Installed::Yes);
        // An update stays where it is, and there is no second row
        write(&mine, &plugin_command(agent, program, data));
        assert_eq!(installed(agent, &file, program, data).unwrap(), Installed::Partly);
        install(agent, &file, program, data, true).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), mine);
        // Without its plugin the row leads nowhere
        std::fs::remove_file(&old).unwrap();
        assert_eq!(installed(agent, &file, program, data).unwrap(), Installed::No);
        install(agent, &file, program, data, true).unwrap();
        assert_eq!((std::fs::read_to_string(&file).unwrap(), old.exists()), (mine, true));
        uninstall(agent, &file, data).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "- id: mine\n");
        assert!(!old.parent().unwrap().exists());
        // The next time it has the name of today
        install(agent, &file, program, data, true).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{ROW}- id: mine\n"));
        assert!(dir.path().join("tandem/plugin.mjs").exists() && !old.exists());
    }

    /// A program that is there, and one beside it that is not
    fn moved(dir: &Path) -> (PathBuf, PathBuf) {
        let new = dir.join("It's Tandem.app");
        std::fs::write(&new, "").unwrap();
        (dir.join("It's \"old\".app"), new)
    }

    #[test]
    fn hooks_follow_the_app_to_its_new_place() {
        let data = Path::new(DATA);
        for agent in Agent::ALL {
            for name in [NAME, OLD_NAME] {
                let dir = tempfile::tempdir().unwrap();
                let (old, new) = moved(dir.path());
                let file = dir.path().join(file_name(agent, name));
                // Nothing is installed, and nothing is made
                assert!(!repair(agent, &file, &new, data).unwrap() && !file.exists());
                if agent == Agent::DeepSeek && name == OLD_NAME {
                    std::fs::write(&file, OLD_ROW).unwrap();
                }
                install(agent, &file, &old, data, true).unwrap();
                let place = plugin_file(agent, &file, name);
                // Written by hand in another way, and hooks of somebody else
                let before = std::fs::read_to_string(&place).unwrap().replacen("\"hooks\": {", "\"mine\":[1,  2],\n\"hooks\": {", 1);
                std::fs::write(&place, &before).unwrap();
                assert_eq!(installed(agent, &file, &new, data).unwrap(), Installed::No, "{agent:?}");
                // An app with other data
                assert!(!repair(agent, &file, &new, Path::new("/other")).unwrap());
                assert_eq!(std::fs::read_to_string(&place).unwrap(), before);
                assert!(repair(agent, &file, &new, data).unwrap(), "{agent:?} {name}");
                assert_eq!(installed(agent, &file, &new, data).unwrap(), Installed::Yes, "{agent:?} {name}");
                let after = std::fs::read_to_string(&place).unwrap();
                let in_file = |program: &Path| {
                    let quoted = json!(if after.contains("const COMMAND") { program.to_string_lossy().into_owned() } else { quote(&program.to_string_lossy()) }).to_string();
                    quoted.trim_matches('"').to_string()
                };
                assert_eq!(after, before.replace(&in_file(&old), &in_file(&new)), "{agent:?}: nothing else has changed");
                assert!(!repair(agent, &file, &new, data).unwrap());
            }
        }
    }

    #[test]
    fn only_lost_hooks_of_the_app_are_repaired() {
        let (data, agent) = (Path::new(DATA), Agent::ClaudeCode);
        let (dir, file) = check("{}");
        let (old, new) = moved(dir.path());
        let text = |file: &Path| std::fs::read_to_string(file).unwrap();
        install(agent, &file, &old, data, true).unwrap();
        // The first version did not name the agent
        std::fs::write(&file, text(&file).replace(" claude-code; fi", "; fi")).unwrap();
        assert!(repair(agent, &file, &new, data).unwrap());
        assert!(installed(agent, &file, &new, data).unwrap() == Installed::Yes && text(&file).contains("/x'; fi"));

        install(agent, &file, &old, data, true).unwrap();
        let lost = text(&file);
        // Its program is still there
        std::fs::write(&old, "").unwrap();
        assert!(!repair(agent, &file, &new, data).unwrap());
        std::fs::remove_file(&old).unwrap();
        // Changed by hand, damaged, or locked
        for other in [lost.replace("; fi", "; fi; say done"), lost.replace("then exec", "then nice"), format!("{lost}}}")] {
            std::fs::write(&file, &other).unwrap();
            assert!(!repair(agent, &file, &new, data).unwrap_or(false));
            assert_eq!(text(&file), other);
        }
        std::fs::write(&file, &lost).unwrap();
        let mut rights = std::fs::metadata(&file).unwrap().permissions();
        rights.set_readonly(true);
        std::fs::set_permissions(&file, rights).unwrap();
        assert!(!repair(agent, &file, &new, data).unwrap());
        assert_eq!(text(&file), lost);
    }
}
