//! Dictation in a terminal: `meetily history`, `meetily record` and so on. See docs/DICTATION.md
//!
//! It reads the files of the app and works without it. What needs the microphone or changes the mode goes to the
//! app as a link, which it follows only if the user allows links.

use crate::claude::meetings::{self, Meeting, Period};
use crate::dictation::cli as dictation;
use crate::dictation::text::{one_line, printable};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// First argument that starts this instead of the app. The script from the settings adds it.
pub const FLAG: &str = "--cli";
const LONGEST_FILE: Duration = Duration::from_secs(60 * 60);

const HELP: &str = "\
Usage: meetily <command>

  history [count] [--json]     The last dictations, newest first
  search <words> [--json]      Dictations with these words
  last                         Only the text of the last dictation
  stats                        Words and speed
  modes                        The modes. The active one has a star
  words                        The vocabulary
  words add <word> [text]      Add a spelling, or what is written instead of a word
  words remove <word>
  meetings [count]             The last meetings, newest first
  meeting [number or id]       Summary and transcript of a meeting. 1 is the last one
  transcribe <file>            Write down a sound or a video in the active mode

These need “Let links control dictation” in the settings:
  record                       Start a dictation, or end it
  start, stop                  Only start, only end
  mode <name>                  Make a mode active";

pub fn run(args: &[String]) -> Result<()> {
    let (flags, words): (Vec<&str>, Vec<&str>) = args.iter().map(String::as_str).partition(|word| *word == "--json");
    let is_json = !flags.is_empty();
    let app = App::find()?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    match words.as_slice() {
        [] | ["help" | "--help" | "-h"] => println!("{HELP}"),
        ["history"] => print(runtime.block_on(dictation::list(&app.data_dir, "", 20))?, is_json)?,
        ["history", count] => print(runtime.block_on(dictation::list(&app.data_dir, "", count.parse().context("The count is not a number")?))?, is_json)?,
        ["search", words @ ..] if !words.is_empty() => print(runtime.block_on(dictation::list(&app.data_dir, &words.join(" "), 100))?, is_json)?,
        ["last"] => println!("{}", runtime.block_on(dictation::list(&app.data_dir, "", 1))?.first().context("There are no dictations")?.text()),
        ["stats"] => println!("{}", runtime.block_on(dictation::stats(&app.data_dir))?),
        ["modes"] => dictation::modes(&app.data_dir)?.iter().for_each(|(_, name, is_active)| println!("{} {name}", if *is_active { "*" } else { " " })),
        ["words"] => dictation::words(&app.data_dir)?.iter().for_each(|line| println!("{line}")),
        ["words", "add", word] => dictation::add_word(&app.data_dir, word, None)?,
        ["words", "add", word, text @ ..] => dictation::add_word(&app.data_dir, word, Some(text.join(" ")))?,
        ["words", "remove", word] => dictation::remove_word(&app.data_dir, word)?,
        ["meetings"] => runtime.block_on(meetings(&app.data_dir, 20))?,
        ["meetings", count] => runtime.block_on(meetings(&app.data_dir, count.parse().context("The count is not a number")?))?,
        ["meeting"] => println!("{}", runtime.block_on(meeting(&app.data_dir, "1"))?),
        ["meeting", which] => println!("{}", runtime.block_on(meeting(&app.data_dir, which))?),
        ["record"] => app.open("meetily://record".as_ref())?,
        ["start"] => app.open("meetily://record/start".as_ref())?,
        ["stop"] => app.open("meetily://record/stop".as_ref())?,
        ["mode", name @ ..] if !name.is_empty() => {
            let name = name.join(" ").to_lowercase();
            let modes = dictation::modes(&app.data_dir)?;
            let (id, ..) = modes.iter().find(|(id, mode, _)| *id == name || mode.to_lowercase() == name).context("There is no such mode")?;
            let link = tauri::Url::parse_with_params("meetily://mode", [("key", id)])?;
            app.open(link.as_str().as_ref())?;
        }
        ["transcribe", file] => println!("{}", transcribe(&app, file, &runtime)?),
        _ => bail!("Unknown command. See: meetily help"),
    }
    Ok(())
}

fn print(found: Vec<dictation::Line>, is_json: bool) -> Result<()> {
    if is_json {
        println!("{}", serde_json::to_string_pretty(&found)?);
        return Ok(());
    }
    for line in found {
        println!("{}  {}\n{}\n", line.time(), line.place(), line.text());
    }
    Ok(())
}

async fn meetings(data_dir: &Path, count: usize) -> Result<()> {
    let found = meetings::list(&mut meetings::open(data_dir).await?, Period::default()).await?;
    for (index, meeting) in found.iter().take(count).enumerate() {
        println!("{:>3}  {}", index + 1, one_line(&printable(&meeting.describe())));
    }
    Ok(())
}

/// In Markdown
async fn meeting(data_dir: &Path, which: &str) -> Result<String> {
    let mut db = meetings::open(data_dir).await?;
    let found = meetings::list(&mut db, Period::default()).await?;
    let is_wanted = |index: usize, meeting: &Meeting| meeting.id == which || which.parse() == Ok(index + 1);
    let (_, meeting) = found.iter().enumerate().find(|(index, meeting)| is_wanted(*index, meeting)).context("There is no such meeting")?;
    let mut text = format!("# {}\n\n{}\n", one_line(&meeting.title), meeting.describe());
    if let Some(summary) = meetings::summary(&mut db, &meeting.id).await? {
        text += &format!("\n## Summary\n\n{summary}\n");
    }
    text += "\n## Transcript\n";
    for line in meetings::lines(&mut db, &meeting.id).await? {
        text += &format!("\n{}\n", meeting.format_line(&line));
    }
    Ok(printable(text.trim_end()))
}

/// The app writes it, so that there is only one model in the memory.
fn transcribe(app: &App, file: &str, runtime: &tokio::runtime::Runtime) -> Result<String> {
    let path = std::fs::canonicalize(file).with_context(|| format!("There is no file {file}"))?;
    let name = path.file_name().context("This is not a file")?.to_string_lossy().into_owned();
    let is_known = path.extension().is_some_and(|extension| crate::links::is_sound(&extension.to_string_lossy()));
    if !is_known {
        bail!("Meetily does not know this kind of file");
    }
    let started = chrono::Utc::now().to_rfc3339();
    app.open(path.as_os_str())?;
    let end = Instant::now() + LONGEST_FILE;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_secs(1));
        if let Some(done) = runtime.block_on(dictation::finished_file(&app.data_dir, &name, &started))? {
            return done.map_err(anyhow::Error::msg);
        }
    }
    bail!("This takes too long. The text will be in the dictations.")
}

struct App {
    id: String,
    data_dir: PathBuf,
}

impl App {
    /// The app around this program, by the name in its bundle
    fn find() -> Result<Self> {
        let program = std::fs::canonicalize(std::env::current_exe()?)?;
        let about = program.ancestors().nth(2).context("The program is not in an app")?.join("Info.plist");
        let id = identifier(&about).context("The app does not say its name")?;
        let data_dir = dirs::data_dir().context("There is no home folder")?.join(&id);
        Ok(Self { id, data_dir })
    }

    /// In the background: the program in front keeps its cursor
    fn open(&self, what: &std::ffi::OsStr) -> Result<()> {
        let status = Command::new("/usr/bin/open").args(["-g", "-b", &self.id]).arg(what).status()?;
        if status.success() { Ok(()) } else { bail!("The app did not open") }
    }
}

fn identifier(about: &Path) -> Option<String> {
    let text = std::fs::read_to_string(about).ok()?;
    let (_, rest) = text.split_once("<key>CFBundleIdentifier</key>")?;
    let (_, rest) = rest.split_once("<string>")?;
    Some(rest.split_once("</string>")?.0.to_string())
}

/// Where the command is: a small script, because the app can only be started at its own place
fn script_path() -> Result<PathBuf> {
    Ok(dirs::home_dir().context("There is no home folder")?.join(".local/bin/meetily"))
}

fn script() -> Result<String> {
    let program = std::fs::canonicalize(std::env::current_exe()?)?;
    let program = program.to_string_lossy().replace('\'', r"'\''");
    Ok(format!("#!/bin/sh\n# Made by Meetily\nexec '{program}' {FLAG} \"$@\"\n"))
}

/// Whether the command starts this app, and where it is
#[tauri::command]
pub async fn get_command_line_tool() -> Result<(bool, String), String> {
    let read = || anyhow::Ok((std::fs::read_to_string(script_path()?).is_ok_and(|text| script().is_ok_and(|own| own == text)), script_path()?));
    read().map(|(is_there, path)| (is_there, path.to_string_lossy().into_owned())).map_err(|e| e.to_string())
}

/// Only its own file is replaced or deleted.
#[tauri::command]
pub async fn set_command_line_tool(installed: bool) -> Result<(), String> {
    let change = || {
        let path = script_path()?;
        match std::fs::read_to_string(&path) {
            Ok(text) if !text.contains("# Made by Meetily") => bail!("There is another program at {}", path.display()),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => bail!("There is another program at {}", path.display()),
            _ => {}
        }
        if !installed {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            };
        }
        std::fs::create_dir_all(path.parent().context("The command has no folder")?)?;
        std::fs::write(&path, script()?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    };
    change().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_meeting_is_found_by_its_place_and_its_id() {
        let dir = meetings::tests::sample().await;
        let last = meeting(dir.path(), "1").await.unwrap();
        assert_eq!(last, meeting(dir.path(), "new").await.unwrap());
        let first = meeting(dir.path(), "2").await.unwrap();
        assert!(first.starts_with("# Планирование релиза\n") && first.contains("\n[01:05] Speaker 2: Я думаю"), "{first}");
        assert!(meeting(dir.path(), "3").await.is_err() && meeting(dir.path(), "0").await.is_err());
    }

    #[test]
    fn the_app_knows_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let about = dir.path().join("Info.plist");
        std::fs::write(&about, "<dict><key>CFBundleName</key><string>X</string>\n <key>CFBundleIdentifier</key>\n <string>org.example.app</string></dict>").unwrap();
        assert_eq!(identifier(&about).as_deref(), Some("org.example.app"));
        std::fs::write(&about, "<dict/>").unwrap();
        assert_eq!(identifier(&about), None);
    }
}
