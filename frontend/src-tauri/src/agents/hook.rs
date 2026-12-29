//! The program that an agent runs and waits for.

use super::request::{Input, Request};
use super::Agent;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

/// Shorter than the limit of the hook in install.rs, so that it ends by itself
const PATIENCE: Duration = Duration::from_secs(29 * 60);
const LONGEST_INPUT: u64 = 16 * 1024 * 1024;

pub fn run(data_dir: &Path, agent: Agent) {
    // Errors are of no use to the agent or to the user of the terminal
    if let Some(answer) = ask(data_dir, agent) {
        println!("{answer}");
    }
}

fn ask(data_dir: &Path, agent: Agent) -> Option<String> {
    // Nobody sits in front of `claude -p` and of the programs that use it
    if std::env::var("CLAUDE_CODE_SESSION_ATTENDED").is_ok_and(|attended| attended == "0") {
        return None;
    }
    let mut stdin = String::new();
    std::io::stdin().take(LONGEST_INPUT).read_to_string(&mut stdin).ok()?;
    let input = Input::read(&stdin)?;
    let (cwd, session, turn) = (input.folder(), input.session(), input.generation_id.clone().unwrap_or_default());
    // The agent can work in another folder than the one of its project, and only these two tell both
    let tells_both = matches!(agent, Agent::ClaudeCode | Agent::Grok);
    let own = std::env::var("CLAUDE_PROJECT_DIR").ok().filter(|project| tells_both && !project.is_empty());
    let project = own.unwrap_or_else(|| cwd.clone());
    let page = input.page == true;
    let matter = input.matter(agent)?;
    // Before the list of processes, which takes longer: usually the app is not open
    let mut app = UnixStream::connect(super::socket_path(data_dir)).ok()?;
    if !is_meetily(&app) {
        return None;
    }
    let processes = processes()?;
    let ancestors = ancestors(&processes, std::process::id() as i32);
    if ancestors.iter().any(|(_, command)| is_unattended(command)) {
        return None;
    }
    let request = Request { agent, cwd, ancestors: ancestors.into_iter().map(|(pid, _)| pid).collect(), matter, session, project, turn, page };
    writeln!(app, "{}", serde_json::to_string(&request).ok()?).ok()?;
    // The agent takes no answer to an error, for example, so it must not wait for one
    if !request.stays() {
        return None;
    }
    app.set_read_timeout(Some(PATIENCE)).ok()?;
    let mut answer = String::new();
    BufReader::new(app).read_line(&mut answer).ok()?;
    let answer = answer.trim();
    (!answer.is_empty()).then(|| answer.to_string())
}

/// Another program of the same user could wait at the same place and allow everything.
#[cfg(target_os = "macos")]
fn is_meetily(app: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut pid: libc::pid_t = 0;
    let mut size = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    let status = unsafe { libc::getsockopt(app.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&mut pid as *mut i32).cast(), &mut size) };
    if status != 0 {
        return false;
    }
    let mut buffer = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let length = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    if length <= 0 {
        return false;
    }
    use std::os::unix::ffi::OsStrExt;
    let other = Path::new(std::ffi::OsStr::from_bytes(&buffer[..length as usize]));
    let own = std::env::current_exe().and_then(std::fs::canonicalize);
    own.is_ok_and(|own| std::fs::canonicalize(other).is_ok_and(|other| own == other))
}

#[cfg(not(target_os = "macos"))]
fn is_meetily(_app: &UnixStream) -> bool {
    true
}

struct Process {
    pid: i32,
    parent: i32,
    command: String,
}

fn processes() -> Option<Vec<Process>> {
    let output = std::process::Command::new("/bin/ps").args(["-axo", "pid=,ppid=,command="]).output().ok()?;
    Some(String::from_utf8_lossy(&output.stdout).lines().filter_map(parse).collect())
}

fn parse(line: &str) -> Option<Process> {
    let (pid, rest) = line.trim_start().split_once(char::is_whitespace)?;
    let (parent, command) = rest.trim_start().split_once(char::is_whitespace)?;
    Some(Process { pid: pid.parse().ok()?, parent: parent.parse().ok()?, command: command.trim().to_string() })
}

/// From the parent of `pid` up to, but without, the first process of the system
fn ancestors(processes: &[Process], pid: i32) -> Vec<(i32, String)> {
    let mut found: Vec<(i32, String)> = Vec::new();
    let mut current = pid;
    while let Some(process) = processes.iter().find(|process| process.pid == current) {
        if current != pid {
            found.push((process.pid, process.command.clone()));
        }
        if process.parent <= 1 || found.len() > 50 {
            break;
        }
        current = process.parent;
    }
    found
}

/// `claude -p` or `codex exec`, whatever else stands there. The plugins know it themselves.
fn is_unattended(command: &str) -> bool {
    let mut words = command.split_whitespace();
    match words.next().and_then(|program| program.rsplit('/').next()) {
        Some("claude" | "cursor-agent") => words.any(|word| word == "-p" || word == "--print"),
        Some("codex") => words.any(|word| word == "exec" || word == "e" || word == "review"),
        Some("grok") => words.any(|word| matches!(word.split('=').next(), Some("-p" | "--single" | "--prompt-json" | "--prompt-file"))),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn only_the_same_program_is_believed() {
        // Both ends belong to this test
        let (own, _other) = UnixStream::pair().unwrap();
        assert!(is_meetily(&own));
    }

    #[test]
    fn the_way_up_to_the_terminal() {
        let lines = "    1     0 /sbin/launchd\n  500     1 /Applications/Terminal.app/Contents/MacOS/Terminal\n\
                     \x20 600   500 -zsh\n  700   600 claude --model opus\n  800   700 /bin/sh -c hook\n  900   800 meetily --agent-hook";
        let processes: Vec<Process> = lines.lines().filter_map(parse).collect();
        assert_eq!(processes.len(), 6);
        let pids: Vec<i32> = ancestors(&processes, 900).into_iter().map(|(pid, _)| pid).collect();
        assert_eq!(pids, [800, 700, 600, 500]);
        assert!(ancestors(&processes, 12345).is_empty());
    }

    #[test]
    fn programs_that_use_claude_are_not_disturbed() {
        assert!(is_unattended("claude -p --model haiku"));
        assert!(is_unattended("/Users/me/.local/bin/claude --output-format json --print"));
        assert!(!is_unattended("claude --model opus"));
        assert!(!is_unattended("cp -p a b"));
        assert!(is_unattended("/opt/bin/codex exec fix") && !is_unattended("codex --model x") && is_unattended("cursor-agent -p fix"));
        assert!(!is_unattended("vim claude -p"));
        assert!(is_unattended("grok -p hello") && is_unattended("/opt/bin/grok --prompt-file=a") && !is_unattended("grok --yolo"));
    }
}
