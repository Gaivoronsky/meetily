//! New versions for those who have downloaded Tandem (macOS). Only a release knows where to ask for them: an app that
//! somebody has built himself has no address, and then nothing of this exists. See "A release" in docs/BUILDING.md.
//!
//! - `memory`: what the user wants, what was found, and when Tandem looks again
//! - `copy`: the database from before an update
//! - `replace`: the new app gets the place of the old one, and is opened
//!
//! The updater of Tauri asks for the new version, downloads it and checks its signature. The page has no permission for it
//! and comes here. Design: docs/architecture.md

pub mod copy;
mod memory;
mod replace;

use crate::audio::awake::{self, Awake};
use crate::state::AppState;
use anyhow::Context;
use memory::{is_newer, Memory, Plan, Release, FILE};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{command, AppHandle, Emitter, Manager, Runtime, Url};
use tauri_plugin_updater::{Error, Update, Updater, UpdaterExt};
use tokio::sync::Notify;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

/// For the answer whether there is a new version
const PATIENCE: Duration = Duration::from_secs(30);
/// Without a byte of the download
const SILENCE: Duration = Duration::from_secs(60);
/// What GitHub learns about the program that asks
const USER_AGENT: &str = "Tandem";
/// So soon after the replacement Tandem has to end, to be opened again
const SOON: Duration = Duration::from_secs(600);

/// The user has changed something, or Tandem has looked, or the window is in front again
static NEWS: Notify = Notify::const_new();

fn updater<R: Runtime>(app: &AppHandle<R>) -> Result<Updater, Error> {
    // Without this header the request would tell the version of the updater, and by that roughly the one of Tandem
    let builder = app.updater_builder().header("User-Agent", USER_AGENT)?.timeout(PATIENCE);
    builder.configure_client(|client| client.connect_timeout(PATIENCE).read_timeout(SILENCE)).build()
}

/// Whether this app knows an address for updates
fn is_there<R: Runtime>(app: &AppHandle<R>) -> bool {
    updater(app).is_ok()
}

/// The one in the configuration, which the updater asks
fn address<R: Runtime>(app: &AppHandle<R>) -> Option<Url> {
    app.config().plugins.0.get("updater")?["endpoints"][0].as_str()?.parse().ok()
}

async fn ask<R: Runtime>(app: &AppHandle<R>) -> Result<Option<Update>, Error> {
    match updater(app)?.check().await {
        // It has nothing for this Mac
        Err(Error::TargetsNotFound(_)) => Ok(None),
        answer => answer,
    }
}

/// Whether nobody has put a file for this beside the latest release, as it was until 0.7.1. For the updater that is the same
/// as any trouble at GitHub: it says only that it has got no file.
async fn is_missing<R: Runtime>(app: &AppHandle<R>) -> bool {
    let answer = async {
        let client = reqwest::Client::builder().user_agent(USER_AGENT).timeout(PATIENCE).build().ok()?;
        client.get(address(app)?.as_str()).send().await.ok()
    };
    answer.await.is_some_and(|answer| answer.status() == reqwest::StatusCode::NOT_FOUND)
}

fn in_words(error: &Error) -> String {
    match error {
        Error::Reqwest(e) if e.is_decode() => "GitHub has answered something that Tandem does not understand.".into(),
        Error::Serialization(_) => "GitHub has answered something that Tandem does not understand.".into(),
        Error::Reqwest(_) => "The connection to GitHub has failed. Is this Mac connected to the internet?".into(),
        Error::ReleaseNotFound => "GitHub does not answer as it should at the moment. Try it again later.".into(),
        Error::Network(_) => "GitHub does not give the file with the new version.".into(),
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) => "The file is not signed by the makers of Tandem, so it was not used.".into(),
        other => other.to_string(),
    }
}

/// The version that has the place of this app already, while this one still runs. It comes with the next start.
#[derive(Default)]
struct InPlace(Mutex<Option<String>>);

/// The app, the folder of its data, and what has to end before an update. Tests have their own.
struct Desk<R: Runtime> {
    app: AppHandle<R>,
    data_dir: PathBuf,
    obstacle: fn() -> Option<&'static str>,
}

impl<R: Runtime> Desk<R> {
    fn of(app: &AppHandle<R>) -> Result<Self, String> {
        Ok(Self { app: app.clone(), data_dir: app.path().app_data_dir().map_err(|e| e.to_string())?, obstacle })
    }

    fn memory(&self) -> Result<Memory, String> {
        crate::settings_files::load(&self.data_dir.join(FILE)).map_err(|e| format!("{e:#}"))
    }

    /// Writes it down, and tells the page if something is new
    fn remember(&self, change: impl FnOnce(&mut Memory)) -> Result<(), String> {
        static CHANGING: Mutex<()> = Mutex::new(());
        let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
        let before = self.memory()?;
        let mut memory = before.clone();
        change(&mut memory);
        if memory != before {
            crate::settings_files::save(&self.data_dir.join(FILE), &memory).map_err(|e| format!("{e:#}"))?;
            let _ = self.app.emit("updates-changed", ());
        }
        NEWS.notify_one();
        Ok(())
    }

    /// One request. It counts also if it fails, and if that cannot be written down, there is none: nothing asks again and
    /// again. Only if the user waits for the answer, a second one finds out why there is no file. After a failure Tandem
    /// still knows what it has found before.
    async fn look(&self, is_awaited: bool) -> Result<Option<Update>, String> {
        self.remember(|memory| memory.last_look = Some(chrono::Utc::now().timestamp()))?;
        let mut answer = ask(&self.app).await;
        if is_awaited && matches!(answer, Err(Error::ReleaseNotFound)) && is_missing(&self.app).await {
            answer = Ok(None);
        }
        let found = answer.map_err(|e| {
            log::info!("Nobody knows whether there is a new version: {e}");
            in_words(&e)
        })?;
        let own = self.app.package_info().version.to_string();
        self.remember(|memory| {
            memory.found = found.as_ref().map(|update| Release::new(&update.version, update.body.as_deref()));
            // That this one is new is no news any more
            if found.is_some() {
                memory.installed.take_if(|release| release.version == own);
            }
        })?;
        Ok(found)
    }

    /// Once a day, if the user wants it. One timer that may come late. It does not go on while the Mac sleeps, so Tandem
    /// looks at the clock also when its window comes to the front.
    async fn every_day(self, mut plan: Plan) {
        loop {
            let Some(last) = self.memory().ok().filter(|memory| memory.looks == Some(true)).map(|memory| memory.last_look) else {
                NEWS.notified().await;
                continue;
            };
            let now = chrono::Utc::now().timestamp();
            let left = plan.due(last, now) - now;
            if left > 0 {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(left as u64)) => {}
                    _ = NEWS.notified() => {}
                }
                continue;
            }
            plan.looked(now);
            let _ = self.look(false).await;
        }
    }

    fn updates(&self) -> Result<Updates, String> {
        let memory = self.memory()?;
        let own = &self.app.package_info().version;
        let found = memory.found.filter(|release| is_newer(&release.version, own));
        let installed = memory.installed.filter(|release| release.version == own.to_string());
        Ok(Updates {
            version: own.to_string(),
            looks: memory.looks,
            last_look: memory.last_look,
            is_in_place: found.as_ref().is_some_and(|release| self.in_place().as_ref() == Some(&release.version)),
            is_put_away: found.as_ref().is_some_and(|release| memory.put_away.as_ref() == Some(&release.version)),
            found,
            installed,
        })
    }

    fn in_place(&self) -> Option<String> {
        self.app.try_state::<InPlace>()?.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Why no update may begin now: `settle` has kept the copy from before the last one, which can be the only good one, and
    /// the next copy would take its place. Also until `settle` has looked, soon after a start.
    fn kept_copy(&self) -> Option<String> {
        // Otherwise it was made for the version that comes with the next start
        (self.in_place().is_none() && copy::is_there(&self.data_dir)).then(|| {
            let place = copy::place(&self.data_dir);
            format!("Tandem has kept the copy of your meetings from before the last update, because something can be missing now. An update would delete it. It is here: {}. {TRASH_IT}", crate::agents::short_path(&place.to_string_lossy()))
        })
    }

    /// Whether Tandem can end now, to open the new version. Otherwise it was cancelled, or something has to end first. Then
    /// the user has to click again, and it goes on from there: nobody expects that Tandem ends by itself after a long meeting.
    async fn install(&self, version: &str, old: PathBuf) -> Result<bool, String> {
        let mut downloaded = DOWNLOADED.try_lock().map_err(|_| "An update is being installed already.")?;
        let token = CancellationToken::new();
        *stop() = Some(token.clone());
        if (self.obstacle)().is_some() {
            return Ok(false);
        }
        if self.in_place().as_deref() == Some(version) {
            self.report(Progress { done: 0, all: None, is_replacing: true });
            self.copy_again().await;
        } else {
            if let Some(problem) = self.kept_copy() {
                return Err(problem);
            }
            let archive = match downloaded.take().filter(|(of, _)| of == version) {
                Some((_, archive)) => archive,
                None => tokio::select! {
                    archive = self.download(version) => Arc::new(archive?),
                    _ = token.cancelled() => return Ok(false),
                },
            };
            // It can have taken minutes
            let is_replaced = (self.obstacle)().is_none()
                && self.replace(version, archive.clone(), old, &token).await.map_err(|e| {
                    log::error!("The update to {version} has failed: {e:#}");
                    format!("{e:#}")
                })?;
            if !is_replaced {
                // For the next click, if there is still a dialog for it
                if !token.is_cancelled() {
                    *downloaded = Some((version.to_string(), archive));
                }
                return Ok(false);
            }
        }
        // The last copy has needed its time too
        Ok((self.obstacle)().is_none())
    }

    fn report(&self, progress: Progress) {
        let _ = self.app.emit("update-progress", progress);
    }

    async fn download(&self, version: &str) -> Result<Vec<u8>, String> {
        // What was found yesterday can be gone today, and nobody has written down its signature
        let update = self.look(true).await?.ok_or("There is no newer version any more.")?;
        if update.version != version {
            return Err(format!("Version {} has come in the meantime. Look at what is new in it, and try again.", update.version));
        }
        // Nobody has signed the address. Another server would not get its file installed, but it would learn who updates
        if address(&self.app).is_none_or(|own| own.origin() != update.download_url.origin()) {
            return Err("The file with the new version is not at GitHub, so it was not downloaded.".into());
        }
        let mut progress = Progress { done: 0, all: None, is_replacing: false };
        let mut shown = None;
        let on_chunk = |bytes: usize, all: Option<u64>| {
            progress = Progress { done: progress.done + bytes as u64, all, ..progress };
            // In percent, or in MB
            let step = progress.all.map_or(progress.done / 1_000_000, |all| progress.done * 100 / all.max(1));
            if shown.replace(step) != Some(step) {
                self.report(progress);
            }
        };
        update.download(on_chunk, || {}).await.map_err(|e| {
            log::error!("The new version was not downloaded: {e}");
            in_words(&e)
        })
    }

    /// Puts the new version into the place of the `old` app. False if something has begun meanwhile, or if nobody wants it any
    /// more. Then everything is as it was.
    async fn replace(&self, version: &str, archive: Arc<Vec<u8>>, old: PathBuf, token: &CancellationToken) -> anyhow::Result<bool> {
        self.report(Progress { done: 0, all: None, is_replacing: true });
        let (place, id, wanted) = (old.clone(), self.app.config().identifier.clone(), version.to_string());
        let new = spawn_blocking(move || replace::New::unpack(&archive, &place, &id, &wanted)).await??;
        copy::make(&self.pool()?, &self.data_dir).await.context("The database was not copied, so nothing was changed")?;
        // That has taken some seconds, and a recording does not wait for them
        if (self.obstacle)().is_some() || token.is_cancelled() {
            self.forget_copy();
            return Ok(false);
        }
        spawn_blocking(move || new.take_place(&old)).await?.inspect_err(|_| self.forget_copy())?;
        // Nothing takes the new version from its place any more
        if let Some(in_place) = self.app.try_state::<InPlace>() {
            *in_place.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(version.to_string());
        }
        let result = self.remember(|memory| {
            memory.installed = memory.found.clone();
            memory.is_told = false;
        });
        if let Err(e) = result {
            log::warn!("The new version will not say that it is there: {e}");
        }
        // It has gone with a voice that was deleted in the meantime
        if !copy::is_there(&self.data_dir) {
            self.copy_again().await;
        }
        Ok(true)
    }

    fn pool(&self) -> anyhow::Result<sqlx::SqlitePool> {
        Ok(self.app.try_state::<AppState>().context("The database is not open.")?.db_manager.pool().clone())
    }

    /// The new version comes with the next start in any case, and an older copy is better than none.
    async fn copy_again(&self) {
        let copied = async { copy::make(&self.pool()?, &self.data_dir).await };
        if let Err(e) = copied.await {
            log::error!("There is no newer copy of the database for this update: {e:#}");
        }
    }

    /// There is no update. But if another new version is in its place already, that one needs the copy.
    fn forget_copy(&self) {
        if self.in_place().is_none() {
            copy::forget(&self.data_dir);
        }
    }
}

/// Call it when the database is open.
pub fn start(app: &AppHandle) {
    app.manage(InPlace::default());
    let Ok(desk) = Desk::of(app) else { return };
    let (handle, data_dir) = (app.clone(), desk.data_dir.clone());
    // Also in an app without updates: another one can have left something
    std::thread::spawn(move || {
        if let Some(why) = copy::settle(&data_dir) {
            tell_of_copy(&handle, why, copy::place(&data_dir));
        }
        if let Ok(own) = own_place() {
            replace::tidy_up(&own, &handle.config().identifier);
        }
    });
    if is_there(app) {
        let own = app.package_info().version.to_string();
        if let Err(e) = desk.remember(|memory| memory.begin(&own)) {
            log::warn!("Nobody knows whether this version is new: {e}");
        }
        tauri::async_runtime::spawn(desk.every_day(Plan::default()));
    }
}

/// The window is in front. Costs nothing.
pub fn noticed() {
    NEWS.notify_one();
}

const TRASH_IT: &str = "If nothing is missing in Tandem, put this folder into the Trash.";

/// At every start, until the user has done something about it
fn tell_of_copy(app: &AppHandle, why: &str, place: PathBuf) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
    let text = format!(
        "{why} So the copy from before the update is still there:\n{}\n\n{TRASH_IT} It has everything that was in the database before the update, also the voices of people. Until then there is no other update.",
        crate::agents::short_path(&place.to_string_lossy())
    );
    let buttons = MessageDialogButtons::OkCancelCustom("OK".into(), "Show in Finder".into());
    app.dialog().message(text).title("Tandem has kept a copy of your meetings").buttons(buttons).show(move |is_read| {
        if !is_read {
            let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(place).status();
        }
    });
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Updates {
    /// The one that runs
    version: String,
    /// Nothing until the user has answered
    looks: Option<bool>,
    /// Seconds since 1970
    last_look: Option<i64>,
    /// A newer one
    found: Option<Release>,
    /// It has the place of this app, and comes with the next start
    is_in_place: bool,
    is_put_away: bool,
    /// This version, if it has just replaced another one
    installed: Option<Release>,
}

/// Nothing if this app has no updates
#[command]
pub async fn get_updates<R: Runtime>(app: AppHandle<R>) -> Result<Option<Updates>, String> {
    if is_there(&app) { Desk::of(&app)?.updates().map(Some) } else { Ok(None) }
}

#[command]
pub async fn set_daily_look<R: Runtime>(app: AppHandle<R>, enabled: bool) -> Result<(), String> {
    Desk::of(&app)?.remember(|memory| memory.looks = Some(enabled))
}

/// The user asks. Also if Tandem does not look by itself.
#[command]
pub async fn look_for_update<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    Desk::of(&app)?.look(true).await.map(|_| ())
}

/// Home does not show this version any more.
#[command]
pub async fn put_update_away<R: Runtime>(app: AppHandle<R>, version: String) -> Result<(), String> {
    Desk::of(&app)?.remember(|memory| memory.put_away = Some(version))
}

/// The user knows that this version is new.
#[command]
pub async fn update_news_read<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    Desk::of(&app)?.remember(|memory| memory.installed = None)
}

/// What only the page knows, and what would be lost with it
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unfinished {
    /// It is saved, and the page has not begun yet what comes after a recording: the text, the speakers, the summary
    Meeting,
    /// The user has changed it and not saved it
    Summary,
}

impl Unfinished {
    fn reason(self) -> &'static str {
        match self {
            Self::Meeting => "Saving a meeting",
            Self::Summary => "Changing a summary that is not saved yet",
        }
    }
}

static ON_THE_PAGE: Mutex<Vec<Unfinished>> = Mutex::new(Vec::new());

fn on_the_page() -> MutexGuard<'static, Vec<Unfinished>> {
    ON_THE_PAGE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The page tells it whenever something changes.
#[command]
pub async fn set_unfinished(work: Vec<Unfinished>) {
    *on_the_page() = work;
}

/// The page is loaded again. What it did is lost, and so is the dialog of an update: nothing goes on without it.
pub fn page_begins() {
    on_the_page().clear();
    cancel();
}

/// What an update must not interrupt, such as "Downloading a model"
fn obstacle() -> Option<&'static str> {
    // A recording that is paused keeps nothing awake
    let recording = || (!crate::quit::is_free()).then_some("Recording or saving a meeting");
    let dictation = || crate::dictation::is_busy().then_some("Writing a dictation");
    let page = || on_the_page().first().map(|work| work.reason());
    recording().or_else(dictation).or_else(awake::work).or_else(page)
}

#[derive(Serialize)]
pub struct Readiness {
    /// What has to end first
    waits_for: Option<&'static str>,
    /// Why this app cannot be replaced at all
    problem: Option<String>,
}

#[command]
pub async fn get_update_readiness<R: Runtime>(app: AppHandle<R>) -> Readiness {
    // One that has lost its dialog when it could not be cancelled any more
    let update = || DOWNLOADED.try_lock().is_err().then_some("Updating Tandem");
    let problem = own_place().err().or_else(|| Desk::of(&app).ok()?.kept_copy());
    Readiness { waits_for: obstacle().or_else(update), problem }
}

/// The app that runs, if it can be replaced
fn own_place() -> Result<PathBuf, String> {
    Ok(replace::place(&crate::moved::program().map_err(|e| e.to_string())?)?)
}

/// One update at a time has it. In it is what was downloaded, if it could not go on then.
static DOWNLOADED: tokio::sync::Mutex<Option<(String, Arc<Vec<u8>>)>> = tokio::sync::Mutex::const_new(None);
static STOP: Mutex<Option<CancellationToken>> = Mutex::new(None);

fn stop() -> MutexGuard<'static, Option<CancellationToken>> {
    STOP.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
struct Progress {
    done: u64,
    /// Nothing if GitHub has not said it
    all: Option<u64>,
    /// It is downloaded, and cannot be stopped any more
    is_replacing: bool,
}

/// Downloads the version that the user has seen, and puts it into the place of this one. True: Tandem ends now, and opens
/// again. False: the update was cancelled, or something has to end first.
#[command]
pub async fn install_update<R: Runtime>(app: AppHandle<R>, version: String) -> Result<bool, String> {
    let _awake = Awake::while_waiting("Updating Tandem");
    let old = own_place()?;
    let is_installed = Desk::of(&app)?.install(&version, old.clone()).await?;
    if is_installed {
        log::info!("Version {version} is in its place, opening it");
        *OPENS_AGAIN.lock().unwrap_or_else(|e| e.into_inner()) = Some((old, Instant::now()));
        app.exit(0);
    }
    Ok(is_installed)
}

#[command]
pub async fn cancel_update() {
    cancel();
}

/// The user has changed their mind, or the dialog is gone. What is downloaded already is not needed any more.
fn cancel() {
    if let Some(token) = stop().take() {
        token.cancel();
    }
    if let Ok(mut downloaded) = DOWNLOADED.try_lock() {
        *downloaded = None;
    }
}

/// The app that has a new version in its place, and since when
static OPENS_AGAIN: Mutex<Option<(PathBuf, Instant)>> = Mutex::new(None);

/// The last thing before the app ends, after an update
pub fn open_again() {
    // Not in the evening, if the user has gone on recording instead of letting it end
    if let Some((app, _)) = OPENS_AGAIN.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|(_, since)| since.elapsed() < SOON) {
        replace::open_again(&app);
    }
}

#[cfg(test)]
mod tests;
