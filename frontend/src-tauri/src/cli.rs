//! Dictation in a terminal: `tandem history`, `tandem record` and so on. See docs/DICTATION.md
//!
//! It reads the files of the app and works without it. What needs the microphone or changes the mode goes to the
//! app as a link, which it follows only if the user allows links.

use crate::claude::access::Access;
use crate::claude::meetings::{self, Line, Meeting, Period};
use crate::claude::search::{in_words, search, Query};
use crate::dictation::cli as dictation;
use crate::dictation::settings::Links;
use crate::dictation::text::{one_line, printable};
use crate::export::file_name;
use anyhow::{bail, Context, Result};
use serde_json::json;
use sqlx::sqlite::SqliteConnection;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// First argument that starts this instead of the app. The script from the settings adds it.
pub const FLAG: &str = "--cli";
const LONGEST_FILE: Duration = Duration::from_secs(60 * 60);

const HELP: &str = "\
Usage: tandem <command>

  history [count] [--json]     The last dictations, newest first
  search <words> [--json]      Dictations with these words
  read <number or id> [--json] The text of a dictation. 1 is the last one
  last                         Only the text of the last dictation
  stats                        Words and speed
  modes [--json]               The modes. The active one has a star
  words                        The vocabulary
  words add <word> [text]      Add a spelling, or what is written instead of a word
  words remove <word>
  meetings [count]             The last meetings, newest first
  meetings search <words>      What was said, in all meetings
  meeting [number or id]       Summary and transcript of a meeting. 1 is the last one
  transcribe <file>            Write down a sound or a video in the active mode
  export dictations <folder>   A Markdown file for each day, into a new folder
  export meetings <folder>     A Markdown file for each meeting
  export dictations --json     A line of JSON for each. The same with meetings
  settings                     Open the settings of the app
  doctor                       Where the data is, and what is switched on
  mcp                          The server for Claude and other agents. It obeys Settings > Claude

These need “Let links control dictation” in the settings. The first one asks for it in the app:
  record                       Start a dictation, or end it
  start, stop                  Only start, only end
  mode <name>                  Make a mode active. The beginning of its name is enough
  again <number or id> [mode]  Write the sound of a dictation once more, in the active mode or in this one.
                               The new text replaces the old one";

pub fn run(args: &[String]) -> Result<()> {
    let (flags, words): (Vec<&str>, Vec<&str>) = args.iter().map(String::as_str).partition(|word| *word == "--json");
    let is_json = !flags.is_empty();
    let app = App::find()?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    if !matches!(words.as_slice(), [] | ["help" | "--help" | "-h" | "doctor" | "settings" | "mcp"]) {
        crate::data_place::check(&app.data_dir)?;
    }
    match words.as_slice() {
        [] | ["help" | "--help" | "-h"] => println!("{HELP}"),
        ["history"] => print(runtime.block_on(dictation::list(&app.data_dir, "", 20))?, is_json)?,
        ["history", count] => print(runtime.block_on(dictation::list(&app.data_dir, "", count.parse().context("The count is not a number")?))?, is_json)?,
        ["search", words @ ..] if !words.is_empty() => print(runtime.block_on(dictation::list(&app.data_dir, &words.join(" "), 100))?, is_json)?,
        ["read", which] => {
            let found = runtime.block_on(dictation::get(&app.data_dir, which))?;
            println!("{}", if is_json { serde_json::to_string_pretty(&found)? } else { found.text() });
        }
        ["last"] => println!("{}", runtime.block_on(dictation::list(&app.data_dir, "", 1))?.first().context("There are no dictations")?.text()),
        ["stats"] => println!("{}", runtime.block_on(dictation::stats(&app.data_dir))?),
        ["modes"] if is_json => println!("{}", serde_json::to_string_pretty(&modes_as_json(&dictation::modes(&app.data_dir)?))?),
        ["modes"] => dictation::modes(&app.data_dir)?.iter().for_each(|(_, name, is_active)| println!("{} {name}", if *is_active { "*" } else { " " })),
        ["words"] => dictation::words(&app.data_dir)?.iter().for_each(|line| println!("{line}")),
        ["words", "add", word] => drop(dictation::add_word(&app.data_dir, word, None)?),
        ["words", "add", word, text @ ..] => drop(dictation::add_word(&app.data_dir, word, Some(text.join(" ")))?),
        ["words", "remove", word] => dictation::remove_word(&app.data_dir, word)?,
        ["meetings"] => print!("{}", runtime.block_on(meetings(&app.data_dir, 20))?),
        ["meetings", "search", words @ ..] if !words.is_empty() => println!("{}", runtime.block_on(search_meetings(&app.data_dir, &words.join(" ")))?),
        ["meetings", count] => print!("{}", runtime.block_on(meetings(&app.data_dir, count.parse().context("The count is not a number")?))?),
        ["meeting"] => println!("{}", runtime.block_on(meeting(&app.data_dir, "1"))?),
        ["meeting", which] => println!("{}", runtime.block_on(meeting(&app.data_dir, which))?),
        ["export", "dictations"] if is_json => runtime.block_on(export_dictations(&app.data_dir, &mut std::io::stdout().lock()))?,
        ["export", "meetings"] if is_json => runtime.block_on(export_meetings(&app.data_dir, &mut std::io::stdout().lock()))?,
        ["export", "dictations", folder] if !is_json => println!("{}", many(runtime.block_on(write_dictations(&app.data_dir, folder.as_ref()))? as i64, "file")),
        ["export", "meetings", folder] if !is_json => println!("{}", many(runtime.block_on(write_meetings(&app.data_dir, folder.as_ref()))? as i64, "file")),
        ["doctor"] => print!("{}", runtime.block_on(doctor(&app.data_dir, crate::agents::commands::states(&app.data_dir)))),
        ["mcp"] => crate::claude::serve(&app.data_dir)?,
        ["settings"] => app.open("tandem://settings".as_ref())?,
        ["record"] => app.control("tandem://record", "")?,
        ["start"] => app.control("tandem://record/start", "")?,
        ["stop"] => app.control("tandem://record/stop", "")?,
        ["mode", name @ ..] if !name.is_empty() => {
            let (id, name) = find_mode(&dictation::modes(&app.data_dir)?, &name.join(" "))?;
            app.control(tauri::Url::parse_with_params("tandem://mode", [("key", id)])?.as_str(), &name)?;
        }
        ["again", which, mode @ ..] => {
            let id = runtime.block_on(dictation::with_sound(&app.data_dir, which))?;
            let modes = dictation::modes(&app.data_dir)?;
            let active = || modes.iter().find(|(.., is_active)| *is_active).map(|(id, name, _)| (id.clone(), name.clone())).context("There is no mode");
            // A launcher passes an empty word if nothing was typed
            let wanted = mode.join(" ");
            let (mode, name) = if wanted.trim().is_empty() { active()? } else { find_mode(&modes, &wanted)? };
            let link = tauri::Url::parse_with_params("tandem://again", [("id", id), ("mode", mode)])?;
            app.control(link.as_str(), &format!("It is written again in the mode “{name}”. The new text will replace the old one."))?;
        }
        ["transcribe", file] => println!("{}", transcribe(&app, file, &runtime)?),
        _ => bail!("Unknown command. See: tandem help"),
    }
    Ok(())
}

fn modes_as_json(modes: &[(String, String, bool)]) -> Vec<serde_json::Value> {
    modes.iter().map(|(id, name, is_active)| json!({ "id": id, "name": name, "active": is_active })).collect()
}

/// By its ID, its name, or the beginning of the name if no other mode begins like that
fn find_mode(modes: &[(String, String, bool)], wanted: &str) -> Result<(String, String)> {
    let wanted = wanted.trim().to_lowercase();
    let is_exact = |(id, name, _): &&(String, String, bool)| *id == wanted || name.to_lowercase() == wanted;
    let found: Vec<_> = match modes.iter().find(is_exact) {
        Some(mode) => vec![mode],
        None => modes.iter().filter(|(_, name, _)| !wanted.is_empty() && name.to_lowercase().starts_with(&wanted)).collect(),
    };
    match found.as_slice() {
        [(id, name, _)] => Ok((id.clone(), name.clone())),
        [] => bail!("There is no such mode. See: tandem modes"),
        several => bail!("Several modes begin like that: {}", printable(&several.iter().map(|(_, name, _)| name.as_str()).collect::<Vec<_>>().join(", "))),
    }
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

/// A line for each
async fn meetings(data_dir: &Path, count: usize) -> Result<String> {
    let found = meetings::list(&mut meetings::open(data_dir).await?, Period::default()).await?;
    let line = |(index, meeting): (usize, &Meeting)| format!("{:>3}  {}\n", index + 1, one_line(&printable(&meeting.describe())));
    Ok(found.iter().take(count).enumerate().map(line).collect())
}

/// In Markdown
async fn meeting(data_dir: &Path, which: &str) -> Result<String> {
    let mut db = meetings::open(data_dir).await?;
    let found = meetings::list(&mut db, Period::default()).await?;
    let is_wanted = |index: usize, meeting: &Meeting| meeting.id == which || which.parse() == Ok(index + 1);
    let (_, meeting) = found.iter().enumerate().find(|(index, meeting)| is_wanted(*index, meeting)).context("There is no such meeting")?;
    whole_meeting(&mut db, meeting, false).await
}

/// `is_for_others`: see `meetings::outcome`
async fn whole_meeting(db: &mut SqliteConnection, meeting: &Meeting, is_for_others: bool) -> Result<String> {
    let mut text = format!("# {}\n\n{}\n", one_line(&meeting.title), meeting.describe());
    text += &meetings::outcome(db, &meeting.id, is_for_others).await?;
    text += "\n## Transcript\n";
    for line in meetings::lines(db, &meeting.id).await? {
        text += &format!("\n{}\n", meeting.format_line(&line));
    }
    Ok(printable(text.trim_end()))
}

async fn search_meetings(data_dir: &Path, words: &str) -> Result<String> {
    let query = Query::new(words);
    if query.is_empty() {
        bail!("These are no words");
    }
    let mut db = meetings::open(data_dir).await?;
    let all = meetings::list(&mut db, Period::default()).await?;
    let found = search(&mut db, &all, &query, None, 50).await?;
    if found.is_empty() {
        bail!("Nothing found");
    }
    Ok(printable(in_words(&found, usize::MAX).trim_end()))
}

/// What is there already is never overwritten.
fn new_folder(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    if std::fs::read_dir(folder)?.next().is_some() {
        bail!("The folder is not empty. Give the name of a new one.");
    }
    Ok(())
}

/// Returns the number of files, one for each day.
async fn write_dictations(data_dir: &Path, folder: &Path) -> Result<usize> {
    let mut days: BTreeMap<String, String> = BTreeMap::new();
    // From the morning to the evening
    for line in dictation::all(data_dir).await?.iter().rev().filter(|line| !line.text().trim().is_empty()) {
        let time = line.time();
        let (day, clock) = time.split_once(' ').unwrap_or((&time, ""));
        let text = days.entry(day.to_string()).or_insert_with(|| format!("# {day}\n"));
        *text += &format!("\n## {clock}, {}\n\n{}\n", line.place(), line.text());
    }
    new_folder(folder)?;
    for (day, text) in &days {
        std::fs::write(folder.join(file_name(day)), text)?;
    }
    Ok(days.len())
}

/// Returns the number of files.
async fn write_meetings(data_dir: &Path, folder: &Path) -> Result<usize> {
    let mut db = meetings::open(data_dir).await?;
    let found = meetings::list(&mut db, Period::default()).await?;
    new_folder(folder)?;
    for meeting in &found {
        let day = meeting.started.map_or(String::new(), |time| time.format("%Y-%m-%d ").to_string());
        let mut file = folder.join(file_name(&format!("{day}{}", meeting.title)));
        // Two of the same name on one day
        if file.exists() {
            file = folder.join(file_name(&format!("{day}{}", meeting.id)));
        }
        std::fs::write(file, whole_meeting(&mut db, meeting, true).await? + "\n")?;
    }
    Ok(found.len())
}

/// A line of JSON for each
async fn export_dictations(data_dir: &Path, out: &mut impl Write) -> Result<()> {
    for line in dictation::all(data_dir).await? {
        writeln!(out, "{}", serde_json::to_string(&line)?)?;
    }
    Ok(())
}

async fn export_meetings(data_dir: &Path, out: &mut impl Write) -> Result<()> {
    let mut db = meetings::open(data_dir).await?;
    for meeting in meetings::list(&mut db, Period::default()).await? {
        let lines = meetings::lines(&mut db, &meeting.id).await?;
        let line = |line: &Line| json!({ "start": line.start, "speaker": meeting.speaker_label(line.speaker.as_deref()), "text": line.text });
        let whole = json!({
            "id": meeting.id,
            "title": meeting.title,
            "started": meeting.started.map(|time| time.to_rfc3339()),
            "seconds": meeting.seconds,
            "summary": meetings::summary(&mut db, &meeting.id).await?,
            "lines": lines.iter().map(line).collect::<Vec<_>>(),
        });
        writeln!(out, "{whole}")?;
    }
    Ok(())
}

fn many(number: i64, thing: &str) -> String {
    format!("{number} {thing}{}", if number == 1 { "" } else { "s" })
}

/// What helps to find out why something does not work. No texts and no keys, so that it can be shown to others.
async fn doctor(data_dir: &Path, agents: Vec<(&'static str, String)>) -> String {
    let or_error = |result: Result<String>| result.unwrap_or_else(|e| format!("! {e:#}"));
    let count = async {
        let mut db = meetings::open(data_dir).await?;
        let count = |table: &str| format!("SELECT COUNT(*) FROM {table}");
        let meetings: i64 = sqlx::query_scalar(&count("meetings")).fetch_one(&mut db).await?;
        let dictations: i64 = sqlx::query_scalar(&count("dictations")).fetch_one(&mut db).await?;
        let model: Option<(String, String)> = sqlx::query_as("SELECT provider, model FROM transcript_settings LIMIT 1").fetch_optional(&mut db).await?;
        let model = model.map_or("none is chosen".into(), |(provider, model)| format!("{provider}, {model}"));
        anyhow::Ok((format!("{}, {}", many(meetings, "meeting"), many(dictations, "dictation")), model))
    };
    let (count, model) = count.await.map_or_else(|e| (format!("! {e:#}"), "?".into()), |found| found);
    let access = Access::load(data_dir);
    let allowed: Vec<&str> = [(access.enabled, "meetings"), (access.dictations, "dictations"), (access.vocabulary, "the vocabulary"), (access.vocabulary && access.replacements, "replacements")]
        .into_iter()
        .filter_map(|(is_allowed, name)| is_allowed.then_some(name))
        .collect();
    let mut facts = vec![
        ("Version", env!("CARGO_PKG_VERSION").to_string()),
        ("Data", or_error(crate::data_place::check(data_dir).map(|()| crate::agents::short_path(&crate::data_place::real(data_dir).to_string_lossy())))),
        ("Database", count),
        ("Voice model", model),
        ("Mode", or_error(dictation::modes(data_dir).map(|modes| modes.into_iter().find(|(.., is_active)| *is_active).map_or(String::new(), |(_, name, _)| name)))),
        ("Vocabulary", or_error(dictation::words(data_dir).map(|words| many(words.len() as i64, "word")))),
        ("Links", or_error(dictation::links(data_dir).map(|links| match links {
            Links::Allowed => "may control dictation",
            Links::NotAsked => "ask before they control dictation",
            Links::Refused => "may not control dictation",
        }.into()))),
        ("Script", dictation::script(data_dir)),
        ("Claude", if allowed.is_empty() { "may use nothing".into() } else { format!("may use {}", allowed.join(", ")) }),
    ];
    facts.extend(agents);
    // macOS would answer for the terminal here, not for the app
    facts.push(("Permissions", "see Settings > Shortcuts in the app".into()));
    // Some agents have longer names than the column
    facts.iter().map(|(name, value)| format!("{:<13}{}\n", format!("{name} "), one_line(&printable(value)))).collect()
}

/// The app writes it, so that there is only one model in the memory.
fn transcribe(app: &App, file: &str, runtime: &tokio::runtime::Runtime) -> Result<String> {
    let path = std::fs::canonicalize(file).with_context(|| format!("There is no file {file}"))?;
    let name = path.file_name().context("This is not a file")?.to_string_lossy().into_owned();
    let is_known = path.extension().is_some_and(|extension| crate::links::is_sound(&extension.to_string_lossy()));
    if !is_known {
        bail!("Tandem does not know this kind of file");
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

    /// What controls dictation. The app does not say that it follows no links, because a page could make it say so.
    /// `done` is told if it does.
    fn control(&self, link: &str, done: &str) -> Result<()> {
        let links = dictation::links(&self.data_dir)?;
        if links == Links::Refused {
            bail!("Links may not control dictation. Switch it on in Tandem: Settings > Other");
        }
        self.open(link.as_ref())?;
        let told = if links == Links::NotAsked { "Links may not control dictation yet. Tandem asks for it in its window." } else { done };
        if !told.is_empty() {
            println!("{}", printable(told));
        }
        Ok(())
    }

    /// In the background: the program in front keeps its cursor
    fn open(&self, what: &std::ffi::OsStr) -> Result<()> {
        let status = Command::new("/usr/bin/open").args(["-g", "-b", &self.id]).arg(what).status()?;
        if status.success() { Ok(()) } else { bail!("The app did not open") }
    }
}

pub fn identifier(about: &Path) -> Option<String> {
    text_in(about, "CFBundleIdentifier")
}

/// A text in the `Info.plist` of an app
pub fn text_in(about: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(about).ok()?;
    let (_, rest) = text.split_once(&format!("<key>{key}</key>"))?;
    let (_, rest) = rest.split_once("<string>")?;
    Some(rest.split_once("</string>")?.0.to_string())
}

/// The command, and what it was called before the app got its name. That one works for ever where it is.
const COMMAND: &str = "tandem";
const OLD_COMMAND: &str = "meetily";

/// Where commands are: small scripts, because the app can only be started at its own place
fn script_folder() -> Result<PathBuf> {
    Ok(dirs::home_dir().context("There is no home folder")?.join(".local/bin"))
}

/// `id` is that of the app, so that another one with data of its own does not take the command over.
fn script(program: &Path, id: &str) -> String {
    let program = program.to_string_lossy().replace('\'', r"'\''");
    format!("#!/bin/sh\n# Made by Tandem for {id}\nexec '{program}' {FLAG} \"$@\"\n")
}

/// The program that a script of the app starts, and the ID of the app if the script has it. Nothing if it is not exactly
/// as the app has written it.
fn leads_to(script: &str) -> Option<(PathBuf, Option<&str>)> {
    let (head, start) = script.strip_prefix("#!/bin/sh\n# Made by ")?.split_once('\n')?;
    let id = if head == "Meetily" { None } else { Some(head.strip_prefix("Tandem for ")?) };
    let program = start.strip_prefix("exec '")?.strip_suffix(&format!("' {FLAG} \"$@\"\n"))?.replace(r"'\''", "'");
    Some((PathBuf::from(program), id))
}

/// The app that this command starts, if that is one with another identifier. It has other data.
pub fn other_app(command: &Path, id: &str) -> Option<PathBuf> {
    let (program, _) = leads_to(&std::fs::read_to_string(command).ok()?)?;
    crate::moved::other_app(&program, id)
}

/// Also if it was changed by hand
fn is_own(script: &str) -> bool {
    script.contains("# Made by Tandem") || script.contains("# Made by Meetily")
}

fn write_script(path: &Path, text: &str) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("The command has no folder")?)?;
    std::fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// After the app was moved or renamed its commands lead to it again. Whoever has the old command gets the new one too, which
/// is the one that the help tells about. Only what the app has written is changed, and only if its program is gone.
pub fn repair_scripts(folder: &Path, place: &crate::moved::Place, id: &str) -> Result<()> {
    let read = |name: &str| {
        let path = folder.join(name);
        // Somebody can have a link there
        std::fs::symlink_metadata(&path).is_ok_and(|about| about.is_file()).then(|| std::fs::read_to_string(path).ok()).flatten()
    };
    let own = script(place.program, id);
    let mut has_old = false;
    for name in [OLD_COMMAND, COMMAND] {
        let Some(text) = read(name) else { continue };
        let Some((program, of)) = leads_to(&text) else { continue };
        let is_lost = of.map_or_else(|| place.has_replaced(&program), |of| of == id && crate::moved::is_gone(&program));
        if is_lost {
            write_script(&folder.join(name), &own)?;
        }
        has_old |= name == OLD_COMMAND && (is_lost || program == place.program);
    }
    let is_free = std::fs::symlink_metadata(folder.join(COMMAND)).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if has_old && is_free {
        write_script(&folder.join(COMMAND), &own)?;
    }
    Ok(())
}

/// Whether the command starts this app
fn is_installed(folder: &Path, program: &Path) -> bool {
    let leads_here = |name| std::fs::read_to_string(folder.join(name)).is_ok_and(|text| leads_to(&text).is_some_and(|(found, _)| found == program));
    leads_here(COMMAND) || leads_here(OLD_COMMAND)
}

/// Only its own files are replaced or deleted.
fn install(folder: &Path, program: &Path, id: &str, installed: bool) -> Result<()> {
    let path = folder.join(COMMAND);
    match std::fs::read_to_string(&path) {
        Ok(text) if !is_own(&text) => bail!("There is another program at {}", path.display()),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => bail!("There is another program at {}", path.display()),
        _ => {}
    }
    // Not one that starts another app of the same kind, which is still there
    let is_free = |path: &Path| {
        std::fs::read_to_string(path).is_ok_and(|text| is_own(&text) && leads_to(&text).is_none_or(|(other, _)| other == program || crate::moved::is_gone(&other)))
    };
    let old = folder.join(OLD_COMMAND);
    if installed {
        if let Some(other) = other_app(&path, id) {
            bail!("It starts another app: {}. Switch it off there first.", other.display());
        }
        write_script(&path, &script(program, id))?;
        return if is_free(&old) { write_script(&old, &script(program, id)) } else { Ok(()) };
    }
    for path in [old, path].iter().filter(|path| is_free(path)) {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// Whether the command starts this app, and where it is
#[tauri::command]
pub async fn get_command_line_tool() -> Result<(bool, String), String> {
    let read = || anyhow::Ok((is_installed(&script_folder()?, &crate::moved::program()?), script_folder()?.join(COMMAND)));
    read().map(|(is_there, path)| (is_there, path.to_string_lossy().into_owned())).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_command_line_tool(app: tauri::AppHandle, installed: bool) -> Result<(), String> {
    let change = || install(&script_folder()?, &crate::moved::program()?, &app.config().identifier, installed);
    change().map_err(|e| e.to_string())
}

/// See `repair_scripts`
pub fn repair(place: &crate::moved::Place, id: &str) -> Result<()> {
    repair_scripts(&script_folder()?, place, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::repositories::task::{made_up::put_task, TasksRepository};
    use crate::voices::promise;

    const OLD_SCRIPT: &str = "#!/bin/sh\n# Made by Meetily\nexec '/Applications/It'\\''s old.app/Contents/MacOS/meetily' --cli \"$@\"\n";

    /// The folder of the commands, and a program that is there
    fn commands() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (bin, program) = (dir.path().join("bin"), dir.path().join("Applications/Tandem.app/Contents/MacOS/meetily"));
        for path in [bin.join("x"), program.clone()] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        std::fs::write(&program, "").unwrap();
        (dir, bin, program)
    }

    #[test]
    fn a_script_is_known_only_as_it_was_written() {
        let program = Path::new("/Applications/It's \"new\".app/Contents/MacOS/meetily");
        assert_eq!(leads_to(&script(program, "org.example.app")), Some((program.to_path_buf(), Some("org.example.app"))));
        assert_eq!(leads_to(OLD_SCRIPT), Some(("/Applications/It's old.app/Contents/MacOS/meetily".into(), None)));
        for other in ["", "#!/bin/sh\necho mine\n", &OLD_SCRIPT.replace("exec", "echo; exec"), &format!("{OLD_SCRIPT}echo done\n"), &OLD_SCRIPT.replace("Meetily", "me")] {
            assert_eq!(leads_to(other), None, "{other}");
        }
    }

    #[test]
    fn the_old_command_follows_the_app_and_the_new_one_comes_beside_it() {
        let (dir, bin, program) = commands();
        let place = crate::moved::Place { program: &program };
        let read = |name: &str| std::fs::read_to_string(bin.join(name)).ok();
        // Nobody has switched it on
        repair_scripts(&bin, &place, "org.example.app").unwrap();
        assert_eq!([read(COMMAND), read(OLD_COMMAND)], [None, None]);

        let old = script(&dir.path().join("Applications/Old.app/Contents/MacOS/meetily"), "x").replace("Tandem for x", "Meetily");
        std::fs::write(bin.join(OLD_COMMAND), &old).unwrap();
        repair_scripts(&bin, &place, "org.example.app").unwrap();
        let own = Some(script(&program, "org.example.app"));
        assert_eq!([read(COMMAND), read(OLD_COMMAND)], [own.clone(), own.clone()]);
        assert!(is_installed(&bin, &program));
        #[cfg(unix)]
        assert!(std::process::Command::new(bin.join(OLD_COMMAND)).status().is_ok(), "it can be run");

        // It leads there already, but somebody else has the new name
        std::fs::write(bin.join(COMMAND), "#!/bin/sh\n").unwrap();
        repair_scripts(&bin, &place, "org.example.app").unwrap();
        assert_eq!(read(COMMAND).as_deref(), Some("#!/bin/sh\n"));
        assert!(install(&bin, &program, "org.example.app", true).is_err());
        std::fs::remove_file(bin.join(COMMAND)).unwrap();
        install(&bin, &program, "org.example.app", false).unwrap();
        assert_eq!([read(COMMAND), read(OLD_COMMAND)], [None, None]);
        install(&bin, &program, "org.example.app", true).unwrap();
        assert_eq!([read(COMMAND), read(OLD_COMMAND)], [own, None]);
    }

    #[test]
    fn a_command_that_is_not_lost_or_not_its_own_stays() {
        let (dir, bin, program) = commands();
        let place = crate::moved::Place { program: &program };
        let there = dir.path().join("Applications/Other.app/Contents/MacOS/meetily");
        std::fs::create_dir_all(there.parent().unwrap()).unwrap();
        std::fs::write(&there, "").unwrap();
        let gone = dir.path().join("Applications/Gone.app/Contents/MacOS/meetily");
        let cases = [
            // Another app of the same kind is still there
            script(&there, "x").replace("Tandem for x", "Meetily"),
            script(&there, "org.example.app"),
            // It has other data
            script(&gone, "org.example.other"),
            // It was not in the folder with this app, so it can be another one
            script(&dir.path().join("Elsewhere/Gone.app/Contents/MacOS/meetily"), "x").replace("Tandem for x", "Meetily"),
            // Changed by hand
            format!("{}echo done\n", script(&gone, "org.example.app")),
        ];
        for text in cases {
            std::fs::write(bin.join(OLD_COMMAND), &text).unwrap();
            repair_scripts(&bin, &place, "org.example.app").unwrap();
            assert_eq!(std::fs::read_to_string(bin.join(OLD_COMMAND)).unwrap(), text);
            assert!(!bin.join(COMMAND).exists(), "{text}");
        }
        // The switch in the settings leaves the command of an app that is still there alone too
        for name in [OLD_COMMAND, COMMAND] {
            let text = script(&there, "org.example.other");
            std::fs::write(bin.join(name), &text).unwrap();
            install(&bin, &program, "org.example.app", false).unwrap();
            assert_eq!(std::fs::read_to_string(bin.join(name)).unwrap(), text);
        }
        install(&bin, &program, "org.example.app", true).unwrap();
        assert_eq!(std::fs::read_to_string(bin.join(OLD_COMMAND)).unwrap(), script(&there, "org.example.other"));
        assert!(is_installed(&bin, &program));
        install(&bin, &program, "org.example.app", false).unwrap();
        assert!(bin.join(OLD_COMMAND).exists() && !bin.join(COMMAND).exists());
        #[cfg(unix)]
        {
            let real = dir.path().join("mine");
            let text = script(&gone, "org.example.app");
            std::fs::write(&real, &text).unwrap();
            std::fs::remove_file(bin.join(OLD_COMMAND)).unwrap();
            std::os::unix::fs::symlink(&real, bin.join(OLD_COMMAND)).unwrap();
            repair_scripts(&bin, &place, "org.example.app").unwrap();
            assert_eq!(std::fs::read_to_string(&real).unwrap(), text);
        }
    }

    #[test]
    fn the_command_of_another_app_is_not_taken_over() {
        let (dir, bin, program) = commands();
        let other = crate::moved::app_at(dir.path(), "Second.app", "com.example.old");
        for text in [script(&other, "com.example.old"), script(&other, "x").replace("Tandem for x", "Meetily")] {
            std::fs::write(bin.join(COMMAND), &text).unwrap();
            assert_eq!(other_app(&bin.join(COMMAND), "org.example.app"), Some(dir.path().join("Second.app")));
            let refusal = install(&bin, &program, "org.example.app", true).unwrap_err().to_string();
            assert!(refusal.contains("Second.app"), "{refusal}");
            repair_scripts(&bin, &crate::moved::Place { program: &program }, "org.example.app").unwrap();
            assert_eq!(std::fs::read_to_string(bin.join(COMMAND)).unwrap(), text);
        }
        // The same app at another place, as before
        install(&bin, &program, "com.example.old", true).unwrap();
        assert!(is_installed(&bin, &program));
        // It is not there any more
        std::fs::write(bin.join(COMMAND), script(&other, "com.example.old")).unwrap();
        std::fs::remove_file(&other).unwrap();
        install(&bin, &program, "org.example.app", true).unwrap();
        assert!(is_installed(&bin, &program));
    }

    #[test]
    fn one_word_is_not_many() {
        assert_eq!([0, 1, 2].map(|number| many(number, "word")), ["0 words", "1 word", "2 words"]);
    }

    #[test]
    fn a_mode_is_found_by_the_beginning_of_its_name() {
        let modes = [("1", "Mail"), ("2", "Mail to clients"), ("3", "Message"), ("4", "Заметка")].map(|(id, name)| (id.to_string(), name.to_string(), id == "3"));
        let id = |wanted: &str| find_mode(&modes, wanted).map(|(id, _)| id).map_err(|e| e.to_string());
        // The whole name goes first, although another one begins with it
        assert_eq!([id("mail"), id("MAIL T"), id("me"), id("зам"), id("3")].map(Result::unwrap), ["1", "2", "3", "4", "3"]);
        assert_eq!(id("m").unwrap_err(), "Several modes begin like that: Mail, Mail to clients, Message");
        assert!(id("clients").unwrap_err().contains("no such mode") && id(" ").is_err());
        assert_eq!(modes_as_json(&modes)[2], json!({ "id": "3", "name": "Message", "active": true }));
    }

    #[tokio::test]
    async fn a_meeting_is_found_by_its_place_and_its_id() {
        let dir = meetings::tests::sample().await;
        let last = meeting(dir.path(), "1").await.unwrap();
        assert_eq!(last, meeting(dir.path(), "new").await.unwrap());
        let first = meeting(dir.path(), "2").await.unwrap();
        assert!(first.starts_with("# Планирование релиза\n") && first.contains("\n[01:05] Speaker 2: Я думаю"), "{first}");
        assert!(meeting(dir.path(), "3").await.is_err() && meeting(dir.path(), "0").await.is_err());
    }

    #[tokio::test]
    async fn everything_can_be_taken_out() {
        let dir = meetings::tests::sample().await;
        dictation::tests::add_samples(dir.path()).await;
        let target = dir.path().join("out");
        assert_eq!(write_dictations(dir.path(), &target.join("dictations")).await.unwrap(), 2);
        let names = |folder: &str| {
            let mut names: Vec<String> = std::fs::read_dir(target.join(folder)).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        };
        let days = names("dictations");
        let last = std::fs::read_to_string(target.join("dictations").join(days.last().unwrap())).unwrap();
        assert!(last.starts_with("# 2026-12-") && last.contains(", Mail\n\nCan we move the meeting to Monday?\n"), "{last}");

        assert_eq!(write_meetings(dir.path(), &target.join("meetings")).await.unwrap(), 2);
        assert!(names("meetings").iter().any(|name| name.ends_with("Budget review.md")));
        // What is there stays as it is
        assert!(write_meetings(dir.path(), &target.join("meetings")).await.is_err());

        let (mut dictations, mut meetings) = (Vec::new(), Vec::new());
        export_dictations(dir.path(), &mut dictations).await.unwrap();
        export_meetings(dir.path(), &mut meetings).await.unwrap();
        let read = |lines: Vec<u8>| -> Vec<serde_json::Value> { String::from_utf8(lines).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect() };
        assert!(!String::from_utf8_lossy(&dictations).contains(dictation::tests::SECRET));
        let versions: Vec<_> = read(dictations).iter().map(|dictation| dictation["app_version"].clone()).collect();
        assert_eq!(versions, [json!(null), json!("0.5.0"), json!(null)]);
        assert!(!String::from_utf8_lossy(&meetings).contains("person"));
        let meetings = read(meetings);
        assert_eq!((meetings[1]["id"].as_str(), meetings[1]["lines"][0]["speaker"].as_str()), (Some("old"), Some("Анна")));
    }

    #[tokio::test]
    async fn the_file_of_a_meeting_has_only_the_tasks_that_were_said_in_it() {
        let dir = meetings::tests::sample().await;
        let pool = sqlx::SqlitePool::connect(dir.path().join("meeting_minutes.sqlite").to_str().unwrap()).await.unwrap();
        TasksRepository::add(&pool, "Ask for more money", Some("old"), None, None).await.unwrap();
        put_task(&pool, "said", "old", "spk_1").await;
        sqlx::query("UPDATE tasks SET quote = 'I will do it' WHERE id = 'said'").execute(&pool).await.unwrap();
        // The user alone reads the first one
        let all = meeting(dir.path(), "old").await.unwrap();
        assert!(all.contains("\n## Open tasks\n\n") && all.contains("\n- [ ] Ask for more money\n") && all.contains("\n- [ ] Speaker 2: Task said\n"), "{all}");
        let folder = dir.path().join("out");
        write_meetings(dir.path(), &folder).await.unwrap();
        let files: String = std::fs::read_dir(&folder).unwrap().map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap()).collect();
        assert!(files.contains("\n## Open tasks\n\n- [ ] Speaker 2: Task said\n") && !files.contains("more money"), "{files}");
    }

    #[tokio::test]
    async fn meetings_with_one_name_do_not_overwrite_each_other() {
        let dir = meetings::tests::sample().await;
        let db = sqlx::SqlitePool::connect(dir.path().join("meeting_minutes.sqlite").to_str().unwrap()).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('twin', 'Budget review', '2026-12-20 12:00:00', '')").execute(&db).await.unwrap();
        let target = dir.path().join("out");
        assert_eq!(write_meetings(dir.path(), &target).await.unwrap(), 3);
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 3);
    }

    #[tokio::test]
    async fn words_are_found_in_all_meetings() {
        let dir = meetings::tests::sample().await;
        let found = search_meetings(dir.path(), "сроки релиза").await.unwrap();
        assert!(found.starts_with("## ") && found.contains("Анна: Давайте обсудим сроки релиза."), "{found}");
        assert!(search_meetings(dir.path(), "holiday").await.is_err() && search_meetings(dir.path(), "?!").await.is_err());
    }

    #[tokio::test]
    async fn no_command_tells_anything_about_voices() {
        let dir = meetings::tests::sample().await;
        let pool = sqlx::SqlitePool::connect(dir.path().join("meeting_minutes.sqlite").to_str().unwrap()).await.unwrap();
        promise::add_meeting(&pool, dir.path(), None).await;
        let folder = dir.path().join("out");
        write_meetings(dir.path(), &folder).await.unwrap();
        let files: Vec<String> = std::fs::read_dir(&folder).unwrap().map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap()).collect();
        let mut json = Vec::new();
        export_meetings(dir.path(), &mut json).await.unwrap();
        // The first ones have everybody of this meeting
        let told = [
            ("meetings", meetings(dir.path(), 20).await.unwrap()),
            ("meeting", meeting(dir.path(), "known").await.unwrap()),
            ("export meetings", files.concat()),
            ("export meetings --json", String::from_utf8(json).unwrap()),
            ("meetings search", search_meetings(dir.path(), "release").await.unwrap()),
            ("doctor", doctor(dir.path(), Vec::new()).await),
        ];
        for (command, text) in &told {
            assert_eq!(promise::told_in(text), [""; 0], "{command}: {text}");
        }
        // The rest of the help reads no meetings, or is tested elsewhere like `mcp`. What is new belongs to one of the two
        let others = [
            "history", "search", "read", "last", "stats", "modes", "words", "words add", "words remove", "transcribe", "export dictations",
            // "The same with meetings" is above
            "export dictations --json", "settings", "mcp", "record", "start, stop", "mode", "again",
        ];
        let name = |line: &'static str| line.split(['<', '[']).next()?.split("  ").next().map(str::trim);
        let mut commands: Vec<&str> = HELP.lines().filter_map(|line| line.strip_prefix("  ")).filter(|line| !line.starts_with(' ')).filter_map(name).collect();
        let mut known: Vec<&str> = told.iter().map(|(command, _)| *command).filter(|command| *command != "export meetings --json").chain(others).collect();
        known.sort_unstable();
        commands.sort_unstable();
        assert_eq!(commands, known);
        for (command, text) in &told[..4] {
            assert!(["Anna", "Boris", "Speaker 3", "Speaker 4"].iter().all(|name| text.contains(name)), "{command}: {text}");
        }
        for name in [promise::ASKED, promise::REFUSED] {
            assert!(search_meetings(dir.path(), name).await.is_err());
        }
        assert_eq!(promise::told_in_log(&[]), [""; 0]);
    }

    #[tokio::test]
    async fn the_doctor_names_what_is_broken_and_tells_no_texts() {
        let dir = meetings::tests::sample().await;
        dictation::tests::add_samples(dir.path()).await;
        dictation::add_word(dir.path(), "my address", Some("Example Street 1".into())).unwrap();
        let report = doctor(dir.path(), vec![("Codex", "is not connected".into())]).await;
        assert!(report.contains("Script       none\n"), "{report}");
        let long = doctor(dir.path(), vec![("DeepSeek Harness", "is not connected".into())]).await;
        assert!(long.contains("DeepSeek Harness is not connected\n"), "{long}");
        assert!(report.contains("Links        ask before they control dictation\n"), "{report}");
        assert!(report.contains("2 meetings, 3 dictations") && report.contains("1 word\n") && report.contains("may use nothing") && report.contains("Codex        is not connected\n"), "{report}");
        assert!(!report.contains("Example Street") && !report.contains("Monday"), "{report}");
        std::fs::write(dir.path().join("dictation-vocabulary.json"), "{").unwrap();
        assert!(doctor(dir.path(), Vec::new()).await.contains("Vocabulary   ! "));
        // Nothing is there yet
        let empty = tempfile::tempdir().unwrap();
        assert!(doctor(empty.path(), Vec::new()).await.contains("Database     ! There are no meetings"));
        // The home folder has the name of the user
        let missing = dirs::home_dir().unwrap().join("no folder of Tandem");
        assert!(doctor(&missing, Vec::new()).await.contains("Data         ~/no folder of Tandem\n"));
        // Its disk is not connected
        let link = empty.path().join("data");
        std::os::unix::fs::symlink(missing, &link).unwrap();
        assert!(doctor(&link, Vec::new()).await.contains("Data         ! The folder with the data of Tandem is not there: ~/no folder of Tandem."));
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
