//! Whether the connections of Claude still lead to this app. The app has made neither of them: Claude Desktop has unpacked
//! its extension somewhere, and the user has run a command for Claude Code. So it can only tell when they lead nowhere, and
//! offer the way to connect again.
//!
//! A connection keeps the name that it was made with. What the user has allowed in Claude is bound to it, as in
//! `mcp__meetily__search_meetings`. Those from before the app was called Tandem are `meetily`.

use super::{extension, SERVER_FLAG};
use crate::moved::is_gone;
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

const NAME: &str = "tandem";
const OLD_NAME: &str = "meetily";

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Connections {
    /// Adds the server to Claude Code when run in a terminal, or puts an older connection right
    claude_code_command: String,
    /// What the server is called there. Usually one name or none
    claude_code_names: Vec<String>,
    /// The app is not any more where they lead to
    is_claude_code_lost: bool,
    is_claude_desktop_lost: bool,
}

impl Connections {
    /// `command` starts the server.
    pub fn look(data_dir: &Path, command: &[String]) -> Self {
        let servers = match settings_file().map(std::fs::read_to_string) {
            Some(Ok(text)) => servers(&text, data_dir),
            Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(Vec::new()),
        };
        Self { is_claude_desktop_lost: extension::program(data_dir).is_some_and(|program| is_gone(&program)), ..Self::of(servers, command) }
    }

    fn of(servers: Result<Vec<Server>>, command: &[String]) -> Self {
        let command = command.iter().map(|argument| quoted(argument)).collect::<Vec<_>>().join(" ");
        let add = |name: &str| format!("claude mcp add --scope user {} -- {command}", word(name));
        let remove = |name: &str| format!("claude mcp remove --scope user {}", word(name));
        let Ok(mut servers) = servers else {
            // Claude Code refuses a name that it has already, so nobody gets a second connection without knowing of the first
            return Self { claude_code_command: add(OLD_NAME), ..Self::default() };
        };
        // The one that works is kept
        servers.sort_by_key(|server| server.is_lost);
        let claude_code_command = match servers.as_slice() {
            [] => add(NAME),
            [Server { name, .. }] => format!("{} && {}", remove(name), add(name)),
            [_, more @ ..] => more.iter().map(|server| remove(&server.name)).collect::<Vec<_>>().join(" && "),
        };
        Self {
            claude_code_command,
            is_claude_code_lost: servers.first().is_some_and(|server| server.is_lost),
            claude_code_names: servers.into_iter().map(|server| server.name).collect(),
            is_claude_desktop_lost: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Server {
    name: String,
    is_lost: bool,
}

/// Where Claude Code has the servers for all projects <https://code.claude.com/docs/en/mcp-quickstart>
fn settings_file() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(dirs::home_dir).map(|folder| folder.join(".claude.json"))
}

/// Those that lead to an app with these data. Its folder has the name of the identifier.
fn servers(settings: &str, data_dir: &Path) -> Result<Vec<Server>> {
    let settings: Value = serde_json::from_str(settings).context("The settings of Claude Code are not valid JSON")?;
    let Some(all) = settings["mcpServers"].as_object() else { return Ok(Vec::new()) };
    let id = data_dir.file_name().unwrap_or_default().to_string_lossy();
    let found = all.iter().filter_map(|(name, server)| {
        let program = Path::new(server["command"].as_str()?);
        let arguments: Vec<&str> = server["args"].as_array()?.iter().filter_map(Value::as_str).collect();
        let is_own = match arguments.as_slice() {
            [flag, of] => *flag == SERVER_FLAG && Path::new(of) == data_dir,
            // The command in the terminal, see cli.rs
            ["mcp"] => program.file_name().is_some_and(|name| name == NAME || name == OLD_NAME) && crate::cli::other_app(program, &id).is_none(),
            _ => false,
        };
        // Only a whole path tells where it is
        is_own.then(|| Server { name: name.clone(), is_lost: program.is_absolute() && is_gone(program) })
    });
    Ok(found.collect())
}

/// A name comes from a file that anybody can write by hand, and the command goes into a terminal.
fn word(name: &str) -> String {
    let is_plain = name.chars().all(|letter| letter.is_ascii_alphanumeric() || "-_.".contains(letter));
    if is_plain { name.to_string() } else { quoted(name) }
}

fn quoted(argument: &str) -> String {
    if cfg!(windows) {
        format!("\"{}\"", argument)
    } else {
        format!("'{}'", argument.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DATA: &str = "/Users/me/Library/Application Support/x";

    fn command() -> Vec<String> {
        ["/Applications/It's mine.app/meetily", "--mcp", "/Application Support/x"].map(String::from).to_vec()
    }

    #[test]
    #[cfg(not(windows))]
    fn the_command_survives_spaces_and_quotes() {
        let new = Connections::of(Ok(Vec::new()), &command());
        assert_eq!(new.claude_code_command, r"claude mcp add --scope user tandem -- '/Applications/It'\''s mine.app/meetily' '--mcp' '/Application Support/x'");
        assert!(new.claude_code_names.is_empty() && !new.is_claude_code_lost);
        let odd = Server { name: "my app; it's".into(), is_lost: false };
        let two = Connections::of(Ok(vec![Server { name: "a.b-c_1".into(), is_lost: false }, odd.clone()]), &command());
        assert_eq!(two.claude_code_command, r"claude mcp remove --scope user 'my app; it'\''s'");
        assert!(Connections::of(Ok(vec![odd]), &command()).claude_code_command.contains(r" add --scope user 'my app; it'\''s' -- "));
    }

    #[test]
    fn a_connection_keeps_its_name_and_there_is_never_a_second_one() {
        let server = |name: &str, is_lost| Server { name: name.into(), is_lost };
        let of = |servers| Connections::of(servers, &command());
        for is_lost in [false, true] {
            let old = of(Ok(vec![server("meetily", is_lost)]));
            assert!(old.claude_code_command.starts_with("claude mcp remove --scope user meetily && claude mcp add --scope user meetily -- "), "{old:?}");
            assert_eq!((old.claude_code_names, old.is_claude_code_lost), (vec!["meetily".to_string()], is_lost));
        }
        // The one that leads nowhere goes
        let two = of(Ok(vec![server("meetily", true), server("tandem", false)]));
        assert_eq!((two.claude_code_command.as_str(), two.is_claude_code_lost), ("claude mcp remove --scope user meetily", false));
        // Nobody knows whether there is one, and Claude Code refuses the same name
        assert!(of(Err(anyhow::anyhow!("damaged"))).claude_code_command.starts_with("claude mcp add --scope user meetily -- "));
    }

    #[test]
    fn only_servers_of_this_app_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let there = dir.path().join("Tandem.app");
        std::fs::write(&there, "").unwrap();
        // The command of a second Tandem, which has other meetings
        let second = dir.path().join("tandem");
        let program = crate::moved::app_at(dir.path(), "Second.app", "com.example.old");
        std::fs::write(&second, format!("#!/bin/sh\n# Made by Tandem for com.example.old\nexec '{}' --cli \"$@\"\n", program.display())).unwrap();
        let server = |program: &str, args: &[&str]| json!({ "type": "stdio", "command": program, "args": args, "env": {} });
        let settings = json!({ "projects": { "/a": {} }, "mcpServers": {
            "meetily": server("/nowhere/Old.app/Contents/MacOS/meetily", &["--mcp", DATA]),
            "mine": server(there.to_str().unwrap(), &["--mcp", DATA]),
            "command": server("/nowhere/bin/tandem", &["mcp"]),
            "short": server("meetily", &["mcp"]),
            "other data": server(there.to_str().unwrap(), &["--mcp", "/other"]),
            "other": server("/usr/bin/other", &["mcp"]),
            "second": server(second.to_str().unwrap(), &["mcp"]),
            "far away": { "type": "http", "url": "https://example.com/mcp" },
        } });
        let mut found = servers(&settings.to_string(), Path::new(DATA)).unwrap();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        let found: Vec<_> = found.iter().map(|server| (server.name.as_str(), server.is_lost)).collect();
        assert_eq!(found, [("command", true), ("meetily", true), ("mine", false), ("short", false)]);
        assert_eq!(servers("{}", Path::new(DATA)).unwrap(), []);
        assert!(servers("{", Path::new(DATA)).is_err());
    }
}
