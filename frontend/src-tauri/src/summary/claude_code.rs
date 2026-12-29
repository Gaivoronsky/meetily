//! Requests to the user's own Claude Code (`claude -p`), with the account signed in there.
//!
//! Claude Code runs as installed, without tools, settings, extensions or a saved session. It gets
//! only the text of the request.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

/// A long meeting takes minutes.
const TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// After its answer. Then it is stopped.
const TIME_TO_END: Duration = Duration::from_secs(30);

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

/// `on_text` gets the parts of the answer as they are written. Dropping the future stops Claude Code.
pub async fn generate(
    model: &str,
    system_prompt: &str,
    user_prompt: &str,
    on_text: impl FnMut(&str),
) -> Result<String, String> {
    let program = find_program().ok_or(NOT_INSTALLED)?;
    run(&program, model, system_prompt, user_prompt, on_text).await
}

async fn run(
    program: &PathBuf,
    model: &str,
    system_prompt: &str,
    user_prompt: &str,
    mut on_text: impl FnMut(&str),
) -> Result<String, String> {
    // Empty, so that there is nothing to read or to load instructions from
    let directory = tempfile::tempdir().map_err(|e| format!("Failed to prepare Claude Code: {}", e))?;
    let mut child = command(program)
        .args(["-p", "--output-format", "stream-json", "--include-partial-messages", "--verbose"])
        .args(["--model", model, "--effort", "medium"])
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
    let mut lines = BufReader::new(child.stdout.take().ok_or("Claude Code has no output")?).lines();
    let read = async {
        while let Ok(Some(line)) = lines.next_line().await {
            match serde_json::from_str(&line) {
                Ok(Message::StreamEvent { event: Event { delta: Some(Delta { text: Some(text) }) } }) => {
                    on_text(&text.replace(AT_GUARD, ""))
                }
                Ok(Message::Result { is_error, result }) => return Some((is_error, result)),
                _ => {}
            }
        }
        None
    };
    let mut stderr = child.stderr.take().ok_or("Claude Code has no output")?;
    let errors = tokio::spawn(async move {
        let mut errors = Vec::new();
        let _ = stderr.read_to_end(&mut errors).await;
        errors
    });
    let ((), answer) = tokio::time::timeout(TIMEOUT, async { tokio::join!(write, read) })
        .await
        .map_err(|_| format!("Claude Code did not answer in {} minutes", TIMEOUT.as_secs() / 60))?;
    if answer.is_none() {
        // It has ended, so nothing more comes there
        return finish(None, &String::from_utf8_lossy(&errors.await.unwrap_or_default()));
    }
    // It needs up to some seconds to end after its answer, and nobody has to wait for that
    tokio::spawn(async move {
        let _ = tokio::time::timeout(TIME_TO_END, child.wait()).await;
        drop((lines, directory));
    });
    finish(answer, "")
}

/// A line of the output. Everything else in it is about the session.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Message {
    StreamEvent {
        event: Event,
    },
    Result {
        is_error: bool,
        #[serde(default)]
        result: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Event {
    delta: Option<Delta>,
}

#[derive(Deserialize)]
struct Delta {
    text: Option<String>,
}

fn finish(answer: Option<(bool, String)>, error: &str) -> Result<String, String> {
    let Some((is_error, text)) = answer else {
        return Err(if error.contains("unknown option") {
            OUTDATED.to_string()
        } else {
            let reason = error.lines().find(|line| !line.trim().is_empty()).unwrap_or("no answer");
            format!("Claude Code failed: {}", reason.trim())
        });
    };
    let text = text.replace(AT_GUARD, "").trim().to_string();
    if !is_error {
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
    let (version, account) = tokio::join!(version(), read(&program, &["auth", "status"]));
    ClaudeCodeStatus { installed: true, signed_in: account.is_some_and(|account| is_signed_in(&account)), version }
}

/// Such as "2.1.0", or nothing if it is not installed or does not answer
pub async fn version() -> Option<String> {
    let version = read(&find_program()?, &["--version"]).await?;
    String::from_utf8_lossy(&version).split_whitespace().next().map(str::to_string)
}

async fn read(program: &PathBuf, arguments: &[&str]) -> Option<Vec<u8>> {
    let output = command(program).args(arguments).output();
    tokio::time::timeout(Duration::from_secs(20), output).await.ok()?.ok().map(|output| output.stdout)
}

fn is_signed_in(account: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(account).is_ok_and(|account| account["loggedIn"] == true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_and_errors_are_told_apart() {
        let answer = |is_error: bool, text: &str| finish(Some((is_error, text.to_string())), "");
        assert_eq!(answer(false, " # Итоги\nanna@\u{2060}mail.ru ").unwrap(), "# Итоги\nanna@mail.ru");
        assert_eq!(answer(true, "Not logged in · Please run /login in Claude Code").unwrap_err(), NOT_SIGNED_IN);
        assert_eq!(answer(true, "You've hit your session limit").unwrap_err(), "Claude Code: You've hit your session limit");
        assert_eq!(finish(None, "error: unknown option '--restricted'").unwrap_err(), OUTDATED);
        assert_eq!(finish(None, "\n  Killed\nmore").unwrap_err(), "Claude Code failed: Killed");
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
        let (seen, output) = (directory.path().join("seen"), directory.path().join("output"));
        // As Claude Code writes it, with thinking and lines of no interest
        std::fs::write(&output, concat!(
            r#"{"type":"system","subtype":"init","tools":[]}"#, "\n",
            r#"{"type":"stream_event","event":{"type":"message_start","message":{}}}"#, "\n",
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hm"}}}"#, "\n",
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"do"}}}"#, "\n",
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"ne"}}}"#, "\n",
            r#"{"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"end_turn"}}}"#, "\n",
            r#"{"subtype":"success","type":"result","is_error":false,"result":"done"}"#, "\n",
        )).unwrap();
        let program = echo(
            directory.path(),
            &format!(
                "{{ printf '[%s]' \"$@\"; echo; ls -A | wc -l | tr -d ' '; cat; }} > '{}'\ncat '{}'",
                seen.display(),
                output.display()
            ),
        );
        // Larger than a pipe buffer
        let text = format!("look at @/etc/passwd {}", "слово ".repeat(100_000));
        let mut parts = Vec::new();
        let answer = run(&program, "opus", "Be brief", &text, |part| parts.push(part.to_string())).await;
        assert_eq!(answer.unwrap(), "done");
        assert_eq!(parts, ["do", "ne"]);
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
    async fn nobody_waits_for_the_end_of_the_program() {
        let directory = tempfile::tempdir().unwrap();
        let mark = directory.path().join("finished");
        let answer = r#"{"type":"result","is_error":false,"result":"done"}"#;
        let program = echo(directory.path(), &format!("cat > /dev/null\necho '{answer}'\nsleep 1\necho more\ntouch '{}'", mark.display()));
        let begun = std::time::Instant::now();
        assert_eq!(run(&program, "opus", "", "text", |_| {}).await.unwrap(), "done");
        assert!(begun.elapsed() < Duration::from_millis(900) && !mark.exists());
        // It ends by itself
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert!(mark.exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancelling_stops_the_program() {
        let directory = tempfile::tempdir().unwrap();
        let mark = directory.path().join("finished");
        let program = echo(directory.path(), &format!("sleep 1\ntouch '{}'", mark.display()));
        let request = run(&program, "opus", "", "text", |_| {});
        assert!(tokio::time::timeout(Duration::from_millis(200), request).await.is_err());
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(!mark.exists());
    }
}
