//! Summaries by the user's own Claude Code (`claude -p`), with the account signed in there.
//!
//! Claude Code runs as installed, without tools, settings, extensions or a saved session. It gets
//! only the text of the request.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

pub const DEFAULT_MODEL: &str = "opus";

/// A long meeting takes minutes.
const TIMEOUT: Duration = Duration::from_secs(15 * 60);

const NOT_INSTALLED: &str = "Claude Code is not installed. Install it from claude.com/claude-code, sign in, and try again.";
const NOT_SIGNED_IN: &str = "Claude Code is not signed in. Run \"claude\" in a terminal, sign in, and try again.";
const OUTDATED: &str = "This version of Claude Code is too old. Run \"claude update\" in a terminal and try again.";

/// Claude Code attaches a file when the text has its path after "@". This invisible character
/// (word joiner) after every "@" keeps a transcript just text.
const AT_GUARD: char = '\u{2060}';

/// Apps do not get the PATH of the terminal, so the usual places come first.
pub fn find_program() -> Option<PathBuf> {
    let name = if cfg!(windows) { "claude.exe" } else { "claude" };
    let home = dirs::home_dir();
    let in_home = [".local/bin", ".claude/local"].iter().filter_map(|dir| Some(home.as_ref()?.join(dir)));
    let shared = ["/opt/homebrew/bin", "/usr/local/bin"].iter().map(PathBuf::from);
    in_home
        .chain(shared)
        .map(|dir| dir.join(name))
        .find(|program| program.is_file())
        .or_else(|| which::which("claude").ok())
}

fn command(program: &PathBuf) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command
}

/// Dropping the future stops Claude Code.
pub async fn generate(model: &str, system_prompt: &str, user_prompt: &str) -> Result<String, String> {
    let program = find_program().ok_or(NOT_INSTALLED)?;
    run(&program, model, system_prompt, user_prompt).await
}

async fn run(program: &PathBuf, model: &str, system_prompt: &str, user_prompt: &str) -> Result<String, String> {
    // Empty, so that there is nothing to read or to load instructions from
    let directory = tempfile::tempdir().map_err(|e| format!("Failed to prepare Claude Code: {}", e))?;
    let mut child = command(program)
        .args(["-p", "--output-format", "json", "--model", model, "--effort", "medium"])
        .args(["--tools", "", "--restricted", "--strict-mcp-config", "--setting-sources", ""])
        .args(["--disable-slash-commands", "--no-session-persistence", "--system-prompt", system_prompt])
        .current_dir(directory.path())
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to start Claude Code: {}", e))?;

    let mut stdin = child.stdin.take().ok_or("Claude Code does not take input")?;
    let input = user_prompt.replace('@', &format!("@{}", AT_GUARD));
    // At the same time as reading the answer: a full pipe would block both sides.
    let write = async move {
        let _ = stdin.write_all(input.as_bytes()).await;
    };
    let finished = tokio::time::timeout(TIMEOUT, async { tokio::join!(write, child.wait_with_output()).1 })
        .await
        .map_err(|_| format!("Claude Code did not answer in {} minutes", TIMEOUT.as_secs() / 60))?
        .map_err(|e| format!("Claude Code failed: {}", e))?;
    parse_answer(&finished.stdout, &finished.stderr)
}

#[derive(Deserialize)]
struct Answer {
    is_error: bool,
    result: Option<String>,
}

fn parse_answer(stdout: &[u8], stderr: &[u8]) -> Result<String, String> {
    let Ok(answer) = serde_json::from_slice::<Answer>(stdout) else {
        let error = String::from_utf8_lossy(stderr);
        return Err(if error.contains("unknown option") {
            OUTDATED.to_string()
        } else {
            let reason = error.lines().find(|line| !line.trim().is_empty()).unwrap_or("no answer");
            format!("Claude Code failed: {}", reason.trim())
        });
    };
    let text = answer.result.unwrap_or_default().replace(AT_GUARD, "").trim().to_string();
    if !answer.is_error {
        return Ok(text);
    }
    Err(if text.contains("/login") { NOT_SIGNED_IN.to_string() } else { format!("Claude Code: {}", text) })
}

#[derive(Serialize)]
pub struct ClaudeCodeStatus {
    installed: bool,
    signed_in: bool,
    /// For example "2.1.358"
    version: Option<String>,
}

/// Whether summaries by Claude Code can work. Nothing about the account is read except that
/// somebody is signed in.
#[tauri::command]
pub async fn get_claude_code_status() -> ClaudeCodeStatus {
    let Some(program) = find_program() else {
        return ClaudeCodeStatus { installed: false, signed_in: false, version: None };
    };
    let read = |arguments: &'static [&'static str]| {
        let output = command(&program).args(arguments).output();
        async move { tokio::time::timeout(Duration::from_secs(20), output).await.ok()?.ok().map(|output| output.stdout) }
    };
    let (version, account) = tokio::join!(read(&["--version"]), read(&["auth", "status"]));
    ClaudeCodeStatus {
        installed: true,
        signed_in: account.is_some_and(|account| is_signed_in(&account)),
        version: version
            .and_then(|version| String::from_utf8_lossy(&version).split_whitespace().next().map(str::to_string)),
    }
}

fn is_signed_in(account: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(account).is_ok_and(|account| account["loggedIn"] == true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_and_errors_are_told_apart() {
        let parse = |stdout: &str, stderr: &str| parse_answer(stdout.as_bytes(), stderr.as_bytes());
        assert_eq!(
            parse("{\"type\":\"result\",\"is_error\":false,\"result\":\" # Итоги\\nanna@\u{2060}mail.ru \"}", "").unwrap(),
            "# Итоги\nanna@mail.ru"
        );
        let signed_out = r#"{"subtype":"success","is_error":true,"result":"Not logged in · Please run /login in Claude Code"}"#;
        assert_eq!(parse(signed_out, "").unwrap_err(), NOT_SIGNED_IN);
        let limit = r#"{"subtype":"success","is_error":true,"result":"You've hit your session limit"}"#;
        assert_eq!(parse(limit, "").unwrap_err(), "Claude Code: You've hit your session limit");
        assert_eq!(parse("", "error: unknown option '--restricted'").unwrap_err(), OUTDATED);
        assert_eq!(parse("", "\n  Killed\nmore").unwrap_err(), "Claude Code failed: Killed");
    }

    #[test]
    fn only_a_sign_in_is_read_from_the_account() {
        assert!(is_signed_in(br#"{"loggedIn":true,"email":"x"}"#));
        assert!(!is_signed_in(br#"{"loggedIn":false}"#));
        assert!(!is_signed_in(b"error"));
    }

    /// A program that answers with its own arguments and input.
    #[cfg(unix)]
    fn echo(directory: &std::path::Path, script: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let program = directory.join("claude");
        std::fs::write(&program, format!("#!/bin/sh\n{}", script)).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        program
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_request_is_isolated_and_goes_through_stdin() {
        let directory = tempfile::tempdir().unwrap();
        let seen = directory.path().join("seen");
        let program = echo(
            directory.path(),
            &format!(
                "{{ printf '[%s]' \"$@\"; echo; ls -A | wc -l | tr -d ' '; cat; }} > '{}'\necho '{{\"is_error\":false,\"result\":\"done\"}}'",
                seen.display()
            ),
        );
        // Larger than a pipe buffer
        let text = format!("look at @/etc/passwd {}", "слово ".repeat(100_000));
        assert_eq!(run(&program, "opus", "Be brief", &text).await.unwrap(), "done");
        let seen = std::fs::read_to_string(seen).unwrap();
        let (arguments, rest) = seen.split_once('\n').unwrap();
        for expected in ["[-p]", "[--model][opus]", "[--tools][]", "[--restricted]", "[--setting-sources][]", "[--no-session-persistence]", "[--system-prompt][Be brief]"] {
            assert!(arguments.contains(expected), "{} in {}", expected, arguments);
        }
        assert!(!arguments.contains("passwd"));
        let (files, input) = rest.split_once('\n').unwrap();
        assert_eq!(files, "0");
        assert!(!input.contains("@/") && input.contains("@\u{2060}/etc/passwd"));
        assert_eq!(input.matches("слово").count(), 100_000);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancelling_stops_the_program() {
        let directory = tempfile::tempdir().unwrap();
        let mark = directory.path().join("finished");
        let program = echo(directory.path(), &format!("sleep 1\ntouch '{}'", mark.display()));
        let request = run(&program, "opus", "", "text");
        assert!(tokio::time::timeout(Duration::from_millis(200), request).await.is_err());
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(!mark.exists());
    }
}
