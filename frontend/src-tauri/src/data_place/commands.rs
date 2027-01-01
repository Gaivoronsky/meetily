//! Settings > Application > Files, and what the window tells after a change. The change itself waits for the restart.

use super::files::{self, in_words, Item};
use super::note::{Kind, Note, State};
use super::{database, real, target, Usual};
use crate::agents::short_path;
use anyhow::Context;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{command, AppHandle, Manager, Runtime};
use tauri_plugin_dialog::DialogExt;

#[derive(Serialize)]
pub struct DataPlace {
    path: String,
    is_usual: bool,
    /// Where the data from before the last change still is
    former: Option<String>,
    /// Something else is there, not the same data
    is_former_other: bool,
}

#[derive(Debug, Serialize)]
pub struct Count {
    meetings: i64,
    dictations: i64,
}

/// What a change would do
#[derive(Debug, Serialize)]
pub struct Proposal {
    /// To give it back
    folder: String,
    /// To show it
    to: String,
    from: String,
    is_usual: bool,
    /// Such as "4.2 GB"
    size: String,
    /// The copy takes no time and no room
    is_clone: bool,
    /// Other users of this Mac can read the data there
    open_by: Option<target::OpenBy>,
    here: Count,
    /// The data that is there already
    found: Option<Count>,
}

#[derive(Serialize)]
pub struct News {
    is_done: bool,
    kind: Kind,
    /// Where the data is
    place: String,
    kept: Option<String>,
    problem: Option<String>,
}

fn message(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

fn usual<R: Runtime>(app: &AppHandle<R>) -> Result<Usual, String> {
    app.path().app_data_dir().map(Usual).map_err(message)
}

fn shown(path: &Path) -> String {
    short_path(&path.to_string_lossy())
}

/// The disk can be slow
async fn on_the_side<T: Send + 'static>(work: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(message)?.map_err(message)
}

#[command]
pub async fn get_data_place<R: Runtime>(app: AppHandle<R>) -> Result<DataPlace, String> {
    let usual = usual(&app)?;
    let note = Note::last_made(&usual);
    let is_former_other = note.as_ref().is_some_and(|note| note.kind != Kind::Copy);
    Ok(DataPlace {
        path: real(&usual.0).to_string_lossy().into_owned(),
        is_usual: usual.link().is_none(),
        former: note.and_then(|note| note.kept).filter(|kept| kept.exists()).map(|kept| shown(&kept)),
        is_former_other,
    })
}

/// Lets the user choose a folder. `None` if none is chosen. An error is the reason why it cannot have the data.
#[command]
pub async fn choose_data_folder<R: Runtime>(app: AppHandle<R>) -> Result<Option<Proposal>, String> {
    let usual = usual(&app)?;
    let (sender, chosen) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |folder| {
        let _ = sender.send(folder);
    });
    let Some(folder) = chosen.await.ok().flatten() else { return Ok(None) };
    let folder = folder.into_path().map_err(message)?;
    on_the_side(move || propose(&usual, Some(&folder), &home()?).map(Some)).await
}

/// The way back to the usual folder
#[command]
pub async fn propose_usual_data_folder<R: Runtime>(app: AppHandle<R>) -> Result<Proposal, String> {
    let usual = usual(&app)?;
    on_the_side(move || propose(&usual, None, &home()?)).await
}

fn home() -> anyhow::Result<PathBuf> {
    dirs::home_dir().ok_or_else(|| anyhow::anyhow!("There is no home folder"))
}

/// `chosen` is nothing for the usual folder.
pub(super) fn propose(usual: &Usual, chosen: Option<&Path>, home: &Path) -> anyhow::Result<Proposal> {
    let from = real(&usual.0);
    let (folder, found) = match chosen {
        Some(chosen) => target::find(usual, chosen, home).map(|target| (target.folder, target.found))?,
        None if usual.link().is_none() => anyhow::bail!("The data is in the usual folder already."),
        None => (usual.0.clone(), None),
    };
    // The usual folder is a link to the data now
    let on = if chosen.is_some() { target::place_of(&folder) } else { folder.parent().unwrap_or(&folder) };
    let bytes = files::list(&from)?.iter().map(Item::size).sum();
    if found.is_none() {
        target::check_room(&from, on, bytes)?;
    }
    let count = |rows: &database::Rows| Count { meetings: rows.of("meetings"), dictations: rows.of("dictations") };
    Ok(Proposal {
        folder: folder.to_string_lossy().into_owned(),
        to: shown(&folder),
        from: shown(&from),
        is_usual: chosen.is_none(),
        size: in_words(bytes),
        is_clone: target::is_clone(&from, on)?,
        open_by: target::open_by(on, found.is_some()),
        here: count(&database::read_quickly(&from)?),
        found: found.as_ref().map(count),
    })
}

/// Writes down what the user has confirmed, and restarts. `folder` is from the proposal, and nothing for the usual one.
#[command]
pub async fn change_data_folder<R: Runtime>(app: AppHandle<R>, folder: Option<PathBuf>, uses_found: bool) -> Result<(), String> {
    if !crate::quit::is_free() {
        return Err("A meeting is being recorded or saved. Try it again when that is done.".into());
    }
    if crate::audio::import::is_import_in_progress() || crate::audio::retranscription::is_retranscription_in_progress() {
        return Err("A recording is being imported or written again. Try it again when that is done.".into());
    }
    if crate::dictation::is_busy() {
        return Err("A dictation is being written. Try it again when that is done.".into());
    }
    let _awake = crate::audio::awake::Awake::without_nap("Changing the folder of the data");
    let usual = usual(&app)?;
    let env = app.env();
    let mut program = in_own_group(&tauri::process::current_binary(&env).map_err(message)?);
    program.args(env.args_os.iter().skip(1));
    on_the_side(move || begin_again(&usual, confirm(&usual, folder.as_deref(), uses_found, &home()?)?, program)).await?;
    log::info!("Restarting to change the folder of the data");
    // The new one waits for the end of this one, see `prepare`
    app.exit(0);
    Ok(())
}

/// The next Tandem does what is wanted. If there is none, the user sees an error, and nothing may happen at a later start.
pub(super) fn begin_again(usual: &Usual, wanted: Note, mut program: std::process::Command) -> anyhow::Result<()> {
    wanted.save(usual)?;
    if let Err(e) = program.spawn() {
        Note { state: State::Failed, is_told: true, ..wanted }.save(usual)?;
        return Err(e).context("Tandem cannot open again by itself, so nothing was changed");
    }
    Ok(())
}

/// Not with `request_restart` of Tauri: if Tandem was opened at login, launchd ends all of its group together with it, also
/// the new Tandem. See AbandonProcessGroup in `man launchd.plist`.
pub(crate) fn in_own_group(program: &Path) -> std::process::Command {
    use std::os::unix::process::CommandExt;
    let mut command = std::process::Command::new(program);
    command.process_group(0);
    command
}

/// The folder can have changed since the user has seen the proposal.
pub(super) fn confirm(usual: &Usual, folder: Option<&Path>, uses_found: bool, home: &Path) -> anyhow::Result<Note> {
    let to = match folder {
        Some(folder) => {
            // A folder that is not there yet is in the one that the user has chosen
            let chosen = if folder.exists() { Some(folder) } else { folder.parent() };
            let target = target::find(usual, chosen.unwrap_or(folder), home)?;
            if target.folder != folder || target.found.is_some() != uses_found {
                anyhow::bail!("The folder has changed. Choose it again.");
            }
            Some(target.folder)
        }
        None => None,
    };
    Ok(Note::wanted(usual, if uses_found { Kind::Use } else { Kind::Copy }, to))
}

/// What became of the last change, until the user has read it
#[command]
pub async fn get_data_place_news<R: Runtime>(app: AppHandle<R>) -> Result<Option<News>, String> {
    let usual = usual(&app)?;
    let Some(note) = Note::load(&usual).filter(Note::is_news) else { return Ok(None) };
    // Not the problem, which can name a file with the title of a meeting. It stays in the note.
    log::info!("The folder of the data: {:?} is {:?}", note.kind, note.state);
    Ok(Some(News {
        is_done: note.state == State::Done,
        kind: note.kind,
        place: shown(&real(&usual.0)),
        kept: note.kept.as_deref().map(shown),
        problem: note.problem,
    }))
}

#[command]
pub async fn data_place_news_read<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let usual = usual(&app)?;
    match Note::load(&usual).filter(Note::is_news) {
        Some(note) => Note { is_told: true, ..note }.save(&usual).map_err(message),
        None => Ok(()),
    }
}

/// Selects the folder with the data from before in the Finder. Only the user puts it into the Trash.
#[command]
pub async fn show_former_data<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let kept = Note::last_made(&usual(&app)?).and_then(|note| note.kept).filter(|kept| kept.exists()).ok_or("The old folder is gone.")?;
    let status = tokio::process::Command::new("/usr/bin/open").arg("-R").arg(kept).status().await.map_err(message)?;
    if status.success() { Ok(()) } else { Err("The Finder did not open.".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    #[test]
    fn the_new_meetily_does_not_end_with_the_group_of_the_old_one() {
        // Runs until its input is closed
        let mut new = in_own_group(Path::new("/bin/cat")).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let (group, own) = unsafe { (libc::getpgid(new.id() as i32), libc::getpgid(0)) };
        drop(new.stdin.take());
        assert!(new.wait().unwrap().success());
        assert!(group == new.id() as i32 && group != own);
    }
}
