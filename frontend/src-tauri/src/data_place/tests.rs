//! With real databases in temporary folders. Nothing here knows the real folder of the data.

use super::begin::{prepare, Answer, Quit, Screen};
use super::commands::{begin_again, confirm, propose};
use super::files::{self, MARK};
use super::moving::{carry_out, conclude, Step};
use super::note::{Kind, Note, State};
use super::{check, database, has_news, target, Missing, Usual, DATABASE, LOCK};
use crate::claude::meetings;
use crate::dictation::store;
use std::cell::Cell;
use std::fs::{self, File};
use std::io::{BufRead, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// For what must fail
const NOW: Duration = Duration::ZERO;
/// Nobody waits so long: a program that has just ended can hold a lock for a moment
const LONG: Duration = Duration::from_secs(60);

struct Mac {
    root: PathBuf,
    usual: Usual,
    _dir: tempfile::TempDir,
}

impl Mac {
    /// With two meetings in the usual folder
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        for folder in ["Application Support/app", "Disk", "Other disk"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let mac = Self { usual: Usual(root.join("Application Support/app")), root, _dir: dir };
        fill(&mac.usual.0, &["First", "Second"]);
        mac
    }

    /// With the data in Disk/Tandem
    fn moved() -> Self {
        let mac = Self::new();
        mac.change(Kind::Copy, Some(mac.disk()));
        assert_eq!(mac.note().state, State::Done, "{:?}", mac.note());
        fs::remove_dir_all(mac.note().kept.unwrap()).unwrap();
        mac
    }

    fn disk(&self) -> PathBuf {
        self.root.join("Disk/Tandem")
    }

    fn other(&self) -> PathBuf {
        self.root.join("Other disk/Tandem")
    }

    fn wanted(&self, kind: Kind, to: Option<PathBuf>) -> Note {
        Note::wanted(&self.usual, kind, to)
    }

    fn change(&self, kind: Kind, to: Option<PathBuf>) {
        carry_out(&self.usual, self.wanted(kind, to), LONG, &mut |_| {});
    }

    fn note(&self) -> Note {
        Note::load(&self.usual).unwrap()
    }

    /// The names in a folder of `root`
    fn names(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(self.root.join(folder)).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    /// Everything is there, over the usual path as the app takes it
    fn assert_whole(&self) {
        assert_whole(&self.usual.0);
        assert!(!self.usual.0.join(MARK).exists());
    }

    fn start(&self, user: &mut User) -> Result<Option<File>, Quit> {
        prepare(&self.usual, user, LONG)
    }
}

/// A database as the app makes it. The meetings are only in its journal, as after a crash.
fn fill(folder: &Path, titles: &[&str]) {
    let work = tempfile::tempdir().unwrap();
    let file = work.path().join(DATABASE);
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let app = crate::database::manager::DatabaseManager::new(file.to_str().unwrap(), "").await.unwrap();
        for title in titles {
            sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?1, ?1, '2026-12-20 12:00:00', '')").bind(title).execute(app.pool()).await.unwrap();
        }
        for name in [DATABASE, "meeting_minutes.sqlite-wal"] {
            fs::copy(work.path().join(name), folder.join(name)).unwrap();
        }
        app.pool().close().await;
    });
    assert!(fs::metadata(folder.join("meeting_minutes.sqlite-wal")).unwrap().len() > 0);
    fs::create_dir_all(folder.join("dictations")).unwrap();
    fs::create_dir_all(folder.join("empty")).unwrap();
    fs::write(folder.join("dictations/a.wav"), [7; 5000]).unwrap();
    fs::write(folder.join("dictation-vocabulary.json"), r#"["Слово"]"#).unwrap();
}

fn titles(folder: &Path) -> Vec<String> {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let mut db = meetings::open(folder).await.unwrap();
        let mut titles: Vec<_> = meetings::list(&mut db, Default::default()).await.unwrap().into_iter().map(|meeting| meeting.title).collect();
        titles.sort();
        titles
    })
}

fn assert_whole(folder: &Path) {
    assert_eq!(titles(folder), ["First", "Second"]);
    assert_eq!(fs::read(folder.join("dictations/a.wav")).unwrap(), [7; 5000]);
    assert_eq!(fs::read_to_string(folder.join("dictation-vocabulary.json")).unwrap(), r#"["Слово"]"#);
    assert!(folder.join("empty").is_dir());
}

/// Answers the questions of the start
struct User<'a> {
    answer: Box<dyn FnMut(&Missing) -> Answer + 'a>,
    was_busy: bool,
}

impl<'a> User<'a> {
    fn new(answer: impl FnMut(&Missing) -> Answer + 'a) -> Self {
        Self { answer: Box::new(answer), was_busy: false }
    }

    /// Must not be asked
    fn nobody() -> Self {
        Self::new(|missing| panic!("Asked: {missing}"))
    }
}

impl Screen for User<'_> {
    fn ask(&mut self, missing: &Missing, failure: Option<&str>, _is_back: &dyn Fn() -> bool) -> Answer {
        assert_eq!(failure, None);
        (self.answer)(missing)
    }

    fn tell_busy(&mut self) {
        self.was_busy = true;
    }

    fn show(&mut self, _step: Step) {}
}

#[test]
fn the_data_moves_and_the_usual_path_leads_to_it() {
    let mac = Mac::new();
    // Models can be somewhere else already. From the new place this link would lead to nothing.
    fs::create_dir(mac.root.join("Application Support/Models")).unwrap();
    symlink("../Models", mac.usual.0.join("models")).unwrap();
    mac.change(Kind::Copy, Some(mac.disk()));

    let note = mac.note();
    assert_eq!((note.state, note.problem.clone(), has_news(&mac.usual.0)), (State::Done, None, true));
    assert_eq!(mac.usual.link(), Some(mac.disk()));
    mac.assert_whole();
    // The old folder is whole too, with another name beside its place
    let kept = note.kept.unwrap();
    assert!(kept.parent() == mac.usual.0.parent() && kept.file_name().unwrap().to_str().unwrap().starts_with("app (old data, 20"));
    assert_whole(&kept);
    assert_eq!(mac.names("Application Support"), ["Models", "app", kept.file_name().unwrap().to_str().unwrap(), "app.place.json"]);

    let (before, after) = (files::list(&kept).unwrap(), files::list(&mac.disk()).unwrap());
    assert_eq!(before.len(), 6);
    files::compare(&before, &mac.disk()).unwrap();
    let changed = |items: &[files::Item]| items.iter().find(|item| item.path.ends_with("a.wav")).cloned();
    assert_eq!(changed(&before), changed(&after), "the time of a file stays");
    assert_eq!(fs::canonicalize(mac.usual.0.join("models")).unwrap(), mac.root.join("Application Support/Models"));
    assert_eq!(fs::metadata(mac.disk()).unwrap().permissions().mode() & 0o777, 0o700);

    // Told once. The place of the old folder stays known.
    let told = Note { is_told: true, ..mac.note() };
    told.save(&mac.usual).unwrap();
    assert!(!has_news(&mac.usual.0) && mac.note().kept == Some(kept));
}

#[test]
fn the_app_and_the_others_work_over_the_link() {
    let mac = Mac::moved();
    assert!(check(&mac.usual.0).is_ok());
    // One database for both paths, with one journal
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let path = |folder: &Path| folder.join(DATABASE).to_string_lossy().into_owned();
        let app = crate::database::manager::DatabaseManager::new(&path(&mac.usual.0), "").await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('3', 'Third', '2026-12-21 12:00:00', '')").execute(app.pool()).await.unwrap();
        let mut db = meetings::open(&mac.disk()).await.unwrap();
        assert_eq!(meetings::list(&mut db, Default::default()).await.unwrap().len(), 3);
        assert!(mac.names("Disk/Tandem").contains(&"meeting_minutes.sqlite-wal".to_string()));
        app.cleanup().await.unwrap();
    });
    // Files that are replaced as a whole
    store::save(&mac.usual.0.join("calendar.json"), &1).unwrap();
    assert_eq!(store::load::<u8>(&mac.disk().join("calendar.json")).unwrap(), Some(1));
    crate::dictation::cli::add_word(&mac.usual.0, "Meetily", None).unwrap_err();
    fs::remove_file(mac.usual.0.join("dictation-vocabulary.json")).unwrap();
    crate::dictation::cli::add_word(&mac.usual.0, "Meetily", None).unwrap();
    assert!(mac.disk().join("dictation-vocabulary.json").is_file());
    assert_eq!(mac.usual.link(), Some(mac.disk()));
}

/// All changes that are possible, with the place that the data has after it
fn changes() -> Vec<(&'static str, fn() -> Mac, Kind, fn(&Mac) -> Option<PathBuf>)> {
    vec![
        ("to a disk", Mac::new, Kind::Copy, |mac| Some(mac.disk())),
        ("to another disk", Mac::moved, Kind::Copy, |mac| Some(mac.other())),
        ("back", Mac::moved, Kind::Copy, |_| None),
        ("to data that is there", with_other_data, Kind::Use, |mac| Some(mac.other())),
    ]
}

fn with_other_data() -> Mac {
    let mac = Mac::new();
    fs::create_dir(mac.other()).unwrap();
    fill(&mac.other(), &["First", "Second"]);
    mac
}

#[test]
fn a_stop_after_any_step_loses_nothing() {
    for (name, new, kind, to) in changes() {
        let mut stopped = 0;
        for stop in 0.. {
            let mac = new();
            let from = mac.usual.link();
            let steps = Cell::new(0);
            let mut last = None;
            // As when the power fails: nothing tidies up, and only the locks go
            let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                carry_out(&mac.usual, mac.wanted(kind, to(&mac)), LONG, &mut |step| {
                    last = Some(step);
                    if steps.replace(steps.get() + 1) == stop {
                        std::panic::resume_unwind(Box::new("no power"));
                    }
                })
            }));
            let place = format!("{name}, after {last:?}");
            mac.assert_whole();
            if ended.is_ok() {
                assert_eq!(mac.note().state, State::Done, "{place}");
                break;
            }
            stopped += 1;

            let is_changed = last == Some(Step::Changed);
            drop(mac.start(&mut User::nobody()).unwrap());
            mac.assert_whole();
            let note = mac.note();
            assert_eq!((note.state, note.is_news()), (if is_changed { State::Done } else { State::Failed }, true), "{place}");
            assert_eq!(mac.usual.link(), if is_changed { to(&mac) } else { from.clone() }, "{place}");
            assert!(!mac.usual.beside(".new").exists(), "{place}");
            if is_changed {
                assert_whole(&note.kept.unwrap());
                continue;
            }
            // A copy without its mark is whole, and nobody deletes it. The user learns where it is.
            let is_left = kind == Kind::Copy && last == Some(Step::Whole) && to(&mac).is_some();
            assert_eq!(note.problem.unwrap().contains("stays, and Tandem does not use it"), is_left, "{place}");
            if let Some(folder) = to(&mac).filter(|_| kind == Kind::Copy) {
                assert_eq!(folder.exists(), is_left, "{place}");
            }
            // It can be used, or else the same change works now
            mac.change(if is_left { Kind::Use } else { kind }, to(&mac));
            assert_eq!((mac.note().state, mac.note().problem), (State::Done, None), "{place}");
            mac.assert_whole();
        }
        assert!(stopped >= if kind == Kind::Copy { 8 } else { 2 }, "{name}: {stopped}");
    }
}

/// Between the steps that are told
#[test]
fn a_stop_in_the_middle_of_a_step_loses_nothing() {
    let started = |mac: &Mac, to: Option<PathBuf>, kept: PathBuf| {
        let note = Note { state: State::Started, kept: Some(kept), ..mac.wanted(Kind::Copy, to) };
        note.save(&mac.usual).unwrap();
        note
    };
    // The link has not taken its place yet
    let mac = Mac::new();
    let kept = mac.root.join("Application Support/app (old data)");
    started(&mac, Some(mac.disk()), kept.clone());
    symlink(mac.disk(), &kept).unwrap();
    drop(mac.start(&mut User::nobody()).unwrap());
    mac.assert_whole();
    assert!(mac.note().state == State::Failed && fs::symlink_metadata(&kept).is_err());

    // The copy for the usual folder was whole, but is not used
    let mac = Mac::moved();
    started(&mac, None, mac.root.join("Disk/Tandem (old data)"));
    fs::create_dir(mac.usual.beside(".new")).unwrap();
    fill(&mac.usual.beside(".new"), &["First", "Second"]);
    drop(mac.start(&mut User::nobody()).unwrap());
    mac.assert_whole();
    assert_eq!((mac.note().state, mac.usual.link(), mac.usual.beside(".new").exists()), (State::Failed, Some(mac.disk()), false));

    // The link has changed, and the old folder has no new name yet
    let mac = Mac::moved();
    let note = started(&mac, Some(mac.other()), mac.root.join("Disk/Tandem (old data)"));
    fs::rename(mac.disk(), mac.other()).unwrap();
    fs::create_dir(mac.disk()).unwrap();
    fill(&mac.disk(), &["First", "Second"]);
    fs::remove_file(&mac.usual.0).unwrap();
    symlink(mac.other(), &mac.usual.0).unwrap();
    drop(mac.start(&mut User::nobody()).unwrap());
    mac.assert_whole();
    assert_eq!((mac.note().state, mac.names("Disk")), (State::Done, vec!["Tandem (old data)".to_string()]));
    // Once more is the same as once
    let before = mac.note();
    conclude(&mac.usual, note, None);
    assert_eq!(mac.note(), before);
}

#[test]
fn a_folder_that_is_deleted_only_in_part_is_never_taken_for_the_data() {
    let mac = Mac::new();
    fs::create_dir(mac.disk()).unwrap();
    fill(&mac.disk(), &["First"]);
    assert!(files::discard(&mac.disk()).is_err(), "it has no mark");
    assert_whole_files(&mac.disk());
    files::mark(&mac.disk()).unwrap();
    // A copy that was not finished counts as nothing
    let found = target::find(&mac.usual, &mac.root.join("Disk"), &mac.root).unwrap();
    assert_eq!((found.folder, found.found), (mac.disk(), None));

    // Something in it cannot be deleted
    let locked = mac.disk().join("dictations");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
    assert!(files::discard(&mac.disk()).is_err());
    assert!(mac.disk().join(MARK).exists());
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
    files::discard(&mac.disk()).unwrap();
    assert!(!mac.disk().exists());
}

fn assert_whole_files(folder: &Path) {
    assert_eq!(fs::read(folder.join("dictations/a.wav")).unwrap(), [7; 5000]);
    assert!(folder.join(DATABASE).exists());
}

/// Another program that has the database open, as SQLite of macOS does it
fn other_program(folder: &Path, first: &str) -> Child {
    let mut other = Command::new("/usr/bin/sqlite3").arg(folder.join(DATABASE)).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    writeln!(other.stdin.as_mut().unwrap(), "{first} SELECT 'open', COUNT(*) FROM meetings;").unwrap();
    let mut lines = std::io::BufReader::new(other.stdout.as_mut().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap() == "open|2"));
    other
}

fn others_can_read(folder: &Path) -> bool {
    let output = Command::new("/usr/bin/sqlite3").arg(folder.join(DATABASE)).arg("SELECT COUNT(*) FROM meetings").output().unwrap();
    output.stdout == b"2\n"
}

#[test]
fn nothing_moves_while_another_program_has_the_database_open() {
    for (name, new, kind, to) in changes() {
        let mac = new();
        let mut other = other_program(&mac.usual.0, "");
        carry_out(&mac.usual, mac.wanted(kind, to(&mac)), NOW, &mut |_| {});
        let note = mac.note();
        assert_eq!(note.state, State::Failed, "{name}");
        assert!(note.problem.unwrap().contains("Another program is using the data"), "{name}");
        other.kill().unwrap();
        other.wait().unwrap();
        mac.assert_whole();
        mac.change(kind, to(&mac));
        assert_eq!(mac.note().state, State::Done, "{name}");
    }
}

#[test]
fn a_database_that_another_program_has_for_itself_is_in_use_and_not_damaged() {
    let mac = Mac::new();
    let mut other = other_program(&mac.usual.0, "PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE;");
    carry_out(&mac.usual, mac.wanted(Kind::Copy, Some(mac.disk())), NOW, &mut |_| {});
    let problem = mac.note().problem.unwrap();
    assert!(problem.contains("Another program is using the data"), "{problem}");
    other.kill().unwrap();
    other.wait().unwrap();
    mac.change(Kind::Copy, Some(mac.disk()));
    mac.assert_whole();
}

#[test]
fn others_stay_out_until_the_change_is_made() {
    let mac = Mac::new();
    let mut seen = Vec::new();
    carry_out(&mac.usual, mac.wanted(Kind::Copy, Some(mac.disk())), LONG, &mut |step| {
        // Neither the copy nor the check, which read the whole database, may end the lock. After `Checked` it is taken again.
        if matches!(step, Step::Begun | Step::Made | Step::Checked | Step::Whole) {
            seen.push((step, others_can_read(&mac.usual.0)));
        }
        if step == Step::Whole {
            // The vocabulary is another file
            assert!(File::open(&mac.usual.0).unwrap().try_lock().is_err());
        }
    });
    assert_eq!(seen, [(Step::Begun, true), (Step::Made, false), (Step::Checked, false), (Step::Whole, false)]);
    assert_eq!(mac.note().state, State::Done);
    assert!(others_can_read(&mac.usual.0));
}

#[test]
fn a_copy_with_a_fault_is_not_used() {
    let copied = |step: Step| matches!(step, Step::Copied { done, all } if done == all);
    type Fault = fn(&Mac);
    let faults: [(&str, Fault); 5] = [
        ("The copy is not complete: dictations/a.wav", |mac| fs::write(mac.disk().join("dictations/a.wav"), [7; 4000]).unwrap()),
        ("The copy is not complete: dictation-vocabulary.json", |mac| fs::remove_file(mac.disk().join("dictation-vocabulary.json")).unwrap()),
        ("", |mac| {
            let file = mac.disk().join(DATABASE);
            let mut bytes = fs::read(&file).unwrap();
            let half = bytes.len() / 2;
            bytes[half..].fill(0xff);
            fs::write(file, bytes).unwrap();
        }),
        ("Another program has changed the data", |mac| fs::write(mac.usual.0.join("new.json"), "1").unwrap()),
        ("Another program has changed the data", |mac| fs::write(mac.usual.0.join("dictation-vocabulary.json"), r#"["Другое"]"#).unwrap()),
    ];
    for (problem, fault) in faults {
        let mac = Mac::new();
        let is_done = Cell::new(false);
        carry_out(&mac.usual, mac.wanted(Kind::Copy, Some(mac.disk())), LONG, &mut |step| {
            if copied(step) && !is_done.replace(true) {
                fault(&mac);
            }
        });
        let note = mac.note();
        assert_eq!((note.state, note.kept.as_ref()), (State::Failed, None), "{problem}");
        assert!(note.problem.as_ref().unwrap().contains(problem), "{problem}: {note:?}");
        assert_eq!((mac.usual.link(), titles(&mac.usual.0).len()), (None, 2));
        assert!(!mac.disk().exists() && mac.names("Application Support") == ["app", "app.place.json"], "{problem}");
    }
}

#[test]
fn a_damaged_database_stays_where_it_is() {
    let mac = Mac::new();
    database::read(&mac.usual.0).unwrap();
    let file = mac.usual.0.join(DATABASE);
    let mut bytes = fs::read(&file).unwrap();
    let half = bytes.len() / 2;
    bytes[half..].fill(0xff);
    fs::write(&file, &bytes).unwrap();
    mac.change(Kind::Copy, Some(mac.disk()));
    assert_eq!((mac.note().state, mac.usual.link(), mac.disk().exists()), (State::Failed, None, false));
    assert_eq!(fs::read(&file).unwrap().len(), bytes.len());
}

#[test]
fn recordings_in_the_data_are_found_after_the_old_folder_has_another_name() {
    let mac = Mac::moved();
    let recording = mac.disk().join("recordings/100%_a");
    fs::create_dir_all(&recording).unwrap();
    let add = |folder: &Path, id: &str, path: &str| {
        let sql = format!("INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES ('{id}', '{id}', '', '', '{path}')");
        assert!(Command::new("/usr/bin/sqlite3").arg(folder.join(DATABASE)).arg(sql).status().unwrap().success());
    };
    // With its whole path, which leads to the old folder
    symlink(mac.disk().join("recordings"), mac.disk().join("shortcut")).unwrap();
    let beside = format!("{}2/a", mac.disk().display());
    add(&mac.disk(), "in", recording.to_str().unwrap());
    add(&mac.disk(), "beside", &beside);
    fs::write(mac.disk().join("recording_preferences.json"), serde_json::json!({ "preferences": { "save_folder": mac.disk().join("recordings"), "auto_save": true } }).to_string()).unwrap();
    mac.change(Kind::Copy, Some(mac.other()));
    assert_eq!((mac.note().state, mac.disk().exists()), (State::Done, false), "{:?}", mac.note());

    let path = |id: &str| {
        let output = Command::new("/usr/bin/sqlite3").arg(mac.other().join(DATABASE)).arg(format!("SELECT folder_path FROM meetings WHERE id = '{id}'")).output().unwrap();
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    };
    assert_eq!(path("in"), mac.usual.0.join("recordings/100%_a").to_str().unwrap());
    assert!(Path::new(&path("in")).is_dir());
    assert_eq!(path("beside"), beside);
    assert_eq!(fs::canonicalize(mac.other().join("shortcut")).unwrap(), mac.other().join("recordings"));
    let settings: serde_json::Value = store::load(&mac.other().join("recording_preferences.json")).unwrap().unwrap();
    assert_eq!(settings, serde_json::json!({ "preferences": { "save_folder": mac.usual.0.join("recordings"), "auto_save": true } }));
}

#[test]
fn a_place_that_is_not_there_is_asked_about() {
    let mac = Mac::moved();
    let away = mac.root.join("Away");
    fs::rename(mac.disk(), &away).unwrap();
    let reason = check(&mac.usual.0).unwrap_err().to_string();
    assert!(reason.contains("is not there") && reason.contains("Disk/Tandem"), "{reason}");

    // Nothing begins without a word
    let mut asked = Vec::new();
    assert!(mac.start(&mut User::new(|missing| { asked.push(missing.clone()); Answer::Quit })).is_err());
    assert_eq!(asked, [Missing::Gone(mac.disk())]);
    assert!(!mac.usual.0.exists() && mac.usual.link() == Some(mac.disk()));

    // The disk is connected while the question is there
    let mut times = 0;
    drop(mac.start(&mut User::new(|_| {
        times += 1;
        if times == 2 {
            fs::rename(&away, mac.disk()).unwrap();
        }
        Answer::TryAgain
    })).unwrap());
    assert_eq!(times, 2);
    mac.assert_whole();
}

/// What the user learns while the data moves can be the last thing before the disk goes
struct Unplugging<'a> {
    at: Step,
    unplug: Box<dyn FnMut() + 'a>,
    asked: Vec<Missing>,
}

impl Screen for Unplugging<'_> {
    fn ask(&mut self, missing: &Missing, _failure: Option<&str>, _is_back: &dyn Fn() -> bool) -> Answer {
        self.asked.push(missing.clone());
        Answer::Quit
    }

    fn tell_busy(&mut self) {}

    fn show(&mut self, step: Step) {
        if step == self.at {
            (self.unplug)();
        }
    }
}

#[test]
fn a_disk_that_goes_during_the_change_is_asked_about() {
    // While the data comes back from it, and just after the data has moved to it
    for (at, new, to) in [(Step::Made, Mac::moved as fn() -> Mac, None), (Step::Changed, Mac::new, Some("Disk/Tandem"))] {
        let mac = new();
        let away = mac.root.join("Away");
        mac.wanted(Kind::Copy, to.map(|to| mac.root.join(to))).save(&mac.usual).unwrap();
        let mut screen = Unplugging { at, unplug: Box::new(|| fs::rename(mac.disk(), &away).unwrap()), asked: Vec::new() };
        assert!(prepare(&mac.usual, &mut screen, LONG).is_err(), "{at:?}: it would begin with nothing");
        assert_eq!(screen.asked, [Missing::Gone(mac.disk())], "{at:?}");
        drop(screen);
        fs::rename(&away, mac.disk()).unwrap();
        drop(mac.start(&mut User::nobody()).unwrap());
        mac.assert_whole();
        assert!(!mac.usual.beside(".new").exists());
    }
}

/// As when the disk with the home folder is full
#[test]
fn a_change_that_cannot_be_written_down_is_concluded_later() {
    let close = |mac: &Mac, mode: u32| fs::set_permissions(mac.usual.0.parent().unwrap(), fs::Permissions::from_mode(mode)).unwrap();
    for (at, state) in [(Step::Whole, State::Failed), (Step::Changed, State::Done)] {
        for is_cleaned_up in [false, true] {
            let mac = Mac::new();
            carry_out(&mac.usual, mac.wanted(Kind::Copy, Some(mac.disk())), LONG, &mut |step| {
                if step == at {
                    close(&mac, 0o500);
                }
            });
            close(&mac, 0o700);
            mac.assert_whole();
            assert_eq!(mac.note().state, State::Started, "{at:?}");
            // By a program that takes a link for rubbish because its disk is not there
            if is_cleaned_up && at == Step::Changed {
                fs::remove_file(&mac.usual.0).unwrap();
            }
            drop(mac.start(&mut User::nobody()).unwrap());
            mac.assert_whole();
            assert_eq!((mac.note().state, mac.usual.link().is_some()), (state, at == Step::Changed), "{at:?}");
        }
    }
}

#[test]
fn a_question_at_the_start_is_not_told_as_a_move() {
    let mac = Mac::moved();
    fs::rename(mac.disk(), mac.root.join("Away")).unwrap();
    // The app that asks has the lock alone
    let first = File::create(mac.usual.beside(LOCK)).unwrap();
    first.try_lock().unwrap();
    let reason = check(&mac.usual.0).unwrap_err().to_string();
    assert!(reason.contains("Is its disk connected?"), "{reason}");
}

#[test]
fn a_new_folder_begins_only_if_the_user_wants_it_and_the_way_back_stays() {
    let mac = Mac::moved();
    let away = mac.root.join("Away");
    fs::rename(mac.disk(), &away).unwrap();
    drop(mac.start(&mut User::new(|_| Answer::UseUsual)).unwrap());
    let note = mac.note();
    assert_eq!((note.state, note.kind, note.kept.clone(), note.is_news()), (State::Done, Kind::Empty, Some(mac.disk()), true));
    assert!(mac.usual.link().is_none() && fs::read_dir(&mac.usual.0).unwrap().next().is_none());
    assert_whole(&away);

    // Something new is written there, and then the disk comes back
    fill(&mac.usual.0, &["New"]);
    fs::rename(&away, mac.disk()).unwrap();
    drop(mac.start(&mut User::nobody()).unwrap());
    assert_eq!(titles(&mac.usual.0), ["New"]);
    let found = target::find(&mac.usual, &mac.root.join("Disk"), &mac.root).unwrap();
    assert_eq!(found.found.unwrap().of("meetings"), 2);
    confirm(&mac.usual, Some(&mac.disk()), true, &mac.root).unwrap().save(&mac.usual).unwrap();
    drop(mac.start(&mut User::nobody()).unwrap());
    mac.assert_whole();
    assert_eq!(titles(&mac.note().kept.unwrap()), ["New"]);
}

#[test]
fn a_stop_while_an_empty_folder_begins_is_told_or_asked_again() {
    for at in [Step::Begun, Step::Changed] {
        let mac = Mac::moved();
        let away = mac.root.join("Away");
        fs::rename(mac.disk(), &away).unwrap();
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            carry_out(&mac.usual, mac.wanted(Kind::Empty, None), NOW, &mut |step| {
                if step == at {
                    std::panic::resume_unwind(Box::new("no power"));
                }
            })
        }));
        assert!(ended.is_err());
        let mut asked = 0;
        let started = mac.start(&mut User::new(|_| { asked += 1; Answer::Quit }));
        // Either the question comes again, or the window tells that the folder is a new one
        let is_changed = at == Step::Changed;
        assert_eq!((started.is_ok(), asked, has_news(&mac.usual.0)), (is_changed, usize::from(!is_changed), true), "{at:?}");
        assert_eq!((mac.note().kind, mac.usual.link().is_none(), mac.usual.beside(".new").exists()), (Kind::Empty, is_changed, false), "{at:?}");
        assert_whole(&away);
    }
}

#[test]
fn an_empty_or_closed_place_is_asked_about_too() {
    let mac = Mac::moved();
    let away = mac.root.join("Away");
    fs::rename(mac.disk(), &away).unwrap();
    fs::create_dir(mac.disk()).unwrap();
    let asked = |mac: &Mac| {
        let mut asked = None;
        assert!(mac.start(&mut User::new(|missing| { asked = Some(missing.clone()); Answer::Quit })).is_err());
        asked.unwrap()
    };
    assert_eq!(asked(&mac), Missing::Empty(mac.disk()));
    fs::set_permissions(mac.disk(), fs::Permissions::from_mode(0)).unwrap();
    assert!(matches!(asked(&mac), Missing::Closed(place, _) if place == mac.disk()));
    fs::set_permissions(mac.disk(), fs::Permissions::from_mode(0o700)).unwrap();

    // As on a disk that is connected only for reading
    fs::remove_dir(mac.disk()).unwrap();
    fs::rename(&away, mac.disk()).unwrap();
    fs::set_permissions(mac.disk(), fs::Permissions::from_mode(0o500)).unwrap();
    assert!(matches!(asked(&mac), Missing::Closed(place, _) if place == mac.disk()));
    fs::set_permissions(mac.disk(), fs::Permissions::from_mode(0o700)).unwrap();
    drop(mac.start(&mut User::nobody()).unwrap());
    mac.assert_whole();
}

#[test]
fn a_link_that_was_cleaned_up_comes_back() {
    let mac = Mac::moved();
    let away = mac.root.join("Away");
    fs::rename(mac.disk(), &away).unwrap();
    fs::remove_file(&mac.usual.0).unwrap();
    let mut asked = None;
    assert!(mac.start(&mut User::new(|missing| { asked = Some(missing.clone()); Answer::Quit })).is_err());
    assert_eq!(asked, Some(Missing::Gone(mac.disk())));
    fs::rename(&away, mac.disk()).unwrap();
    fs::remove_file(&mac.usual.0).unwrap();
    drop(mac.start(&mut User::nobody()).unwrap());
    mac.assert_whole();

    // The question can be answered as with the link
    fs::rename(mac.disk(), &away).unwrap();
    fs::remove_file(&mac.usual.0).unwrap();
    drop(mac.start(&mut User::new(|_| Answer::UseUsual)).unwrap());
    assert_eq!((mac.note().kind, mac.note().kept, mac.usual.0.is_dir()), (Kind::Empty, Some(mac.disk()), true));
}

#[test]
fn the_first_start_and_a_damaged_note_need_no_question() {
    let mac = Mac::new();
    fs::remove_dir_all(&mac.usual.0).unwrap();
    drop(mac.start(&mut User::nobody()).unwrap());
    assert!(!mac.usual.0.exists());

    let mac = Mac::moved();
    fs::write(mac.usual.beside(".place.json"), "{").unwrap();
    drop(mac.start(&mut User::nobody()).unwrap());
    mac.assert_whole();
}

/// `hdiutil create -size 1g -type SPARSE -fs APFS -volname Tandem disk`, then
/// `hdiutil attach -nobrowse -owners off -mountpoint .../Tandem disk.sparseimage`, and that folder in MEETILY_TEST_DISK
#[test]
#[ignore = "needs a disk of its own, see the comment"]
fn a_disk_that_is_the_folder_itself_is_looked_at() {
    let disk = PathBuf::from(std::env::var_os("MEETILY_TEST_DISK").expect("set MEETILY_TEST_DISK to the empty disk"));
    let mac = Mac::new();
    let proposal = |folder: &Path| serde_json::to_value(propose(&mac.usual, Some(folder), &mac.root).unwrap()).unwrap();
    let new = proposal(&disk);
    assert_eq!((&new["open_by"], &new["is_clone"], &new["found"]), (&"disk".into(), &false.into(), &serde_json::Value::Null));
    fill(&disk, &["Third"]);
    let found = proposal(&disk);
    assert_eq!((&found["open_by"], &found["is_clone"], &found["found"]["meetings"]), (&"disk".into(), &false.into(), &1.into()));
}

#[test]
fn what_the_user_has_confirmed_happens_at_the_next_start() {
    let mac = Mac::new();
    let proposal = propose(&mac.usual, Some(&mac.root.join("Disk")), &mac.root).unwrap();
    let proposal = serde_json::to_value(proposal).unwrap();
    assert_eq!((&proposal["here"]["meetings"], &proposal["found"], &proposal["is_clone"], &proposal["is_usual"]), (&2.into(), &serde_json::Value::Null, &true.into(), &false.into()));
    assert_eq!(proposal["size"], "1 MB");
    assert_eq!(proposal["open_by"], serde_json::Value::Null);
    let folder = PathBuf::from(proposal["folder"].as_str().unwrap());
    assert_eq!(folder, mac.disk());
    confirm(&mac.usual, Some(&folder), false, &mac.root).unwrap().save(&mac.usual).unwrap();
    assert!(!mac.disk().exists() && mac.usual.link().is_none(), "nothing before the restart");
    let lock = mac.start(&mut User::nobody()).unwrap().unwrap();
    mac.assert_whole();
    assert_eq!(mac.usual.link(), Some(mac.disk()));
    // The app has the lock now together with others, and nobody alone
    let other = File::open(mac.usual.beside(LOCK)).unwrap();
    assert!(other.try_lock().is_err() && other.try_lock_shared().is_ok());
    drop((lock, other));

    // And back again
    let back = propose(&mac.usual, None, &mac.root).unwrap();
    assert_eq!(serde_json::to_value(back).unwrap()["is_usual"], true);
    confirm(&mac.usual, None, false, &mac.root).unwrap().save(&mac.usual).unwrap();
    drop(mac.start(&mut User::nobody()).unwrap());
    mac.assert_whole();
    assert_eq!((mac.usual.link(), mac.disk().exists()), (None, false));
    assert!(propose(&mac.usual, None, &mac.root).is_err());
}

#[test]
fn a_folder_that_has_changed_since_the_question_is_not_taken() {
    let mac = Mac::new();
    // Somebody has put other data there
    fs::create_dir(mac.disk()).unwrap();
    fill(&mac.disk(), &["Other"]);
    assert!(confirm(&mac.usual, Some(&mac.disk()), false, &mac.root).is_err());
    let wanted = confirm(&mac.usual, Some(&mac.disk()), true, &mac.root).unwrap();
    assert_eq!((wanted.kind, wanted.state), (Kind::Use, State::Wanted));
    // Also between the restart and the change
    mac.change(Kind::Copy, Some(mac.disk()));
    let problem = mac.note().problem.unwrap();
    assert!(problem.contains("There is something else in") && !problem.contains("copy"), "the user could delete it: {problem}");
    assert_eq!(titles(&mac.disk()), ["Other"]);
    mac.assert_whole();
}

#[test]
fn two_at_once_do_not_move_the_data() {
    let mac = Mac::new();
    mac.wanted(Kind::Copy, Some(mac.disk())).save(&mac.usual).unwrap();
    let first = File::create(mac.usual.beside(LOCK)).unwrap();
    // The first one moves the data
    first.try_lock().unwrap();
    let mut user = User::nobody();
    assert!(prepare(&mac.usual, &mut user, NOW).is_err() && user.was_busy);
    assert!(check(&mac.usual.0).unwrap_err().to_string().contains("is moving its data"));
    // Without anything to move it is told only after a while
    let wanted = mac.note();
    Note { state: State::Failed, ..wanted.clone() }.save(&mac.usual).unwrap();
    let ending = std::thread::spawn({
        let first = first.try_clone().unwrap();
        move || {
            std::thread::sleep(Duration::from_millis(300));
            first.unlock().unwrap();
        }
    });
    assert!(prepare(&mac.usual, &mut User::nobody(), LONG).is_ok());
    ending.join().unwrap();
    wanted.save(&mac.usual).unwrap();
    // The first one is open. This one ends by itself when it finds it.
    first.lock_shared().unwrap();
    let mut user = User::nobody();
    assert!(prepare(&mac.usual, &mut user, NOW).unwrap().is_some() && !user.was_busy);
    assert_eq!((mac.note().state, mac.usual.link()), (State::Wanted, None));
    assert!(check(&mac.usual.0).is_ok());
}

#[test]
fn a_folder_that_cannot_have_the_data_is_refused_with_the_reason() {
    let mac = Mac::moved();
    let find = |chosen: &Path| target::find(&mac.usual, chosen, &mac.root);
    let refusal = |chosen: &Path| format!("{:#}", find(chosen).unwrap_err());
    let folder = |path: &str| {
        fs::create_dir_all(mac.root.join(path)).unwrap();
        mac.root.join(path)
    };
    for chosen in [mac.disk(), mac.root.join("Disk"), mac.usual.0.clone()] {
        assert!(refusal(&chosen).contains("in this folder already"), "{}", chosen.display());
    }
    assert!(refusal(&mac.disk().join("dictations")).contains("a part of the data"));
    assert!(refusal(&mac.usual.0.join("dictations")).contains("a part of the data"));
    assert!(refusal(&mac.root.join("Application Support")).contains("data of all programs"));
    assert!(refusal(&mac.root.join("missing")).contains("not there"));
    assert!(refusal(&folder(".Trash/a")).contains("in the Trash"));
    assert!(refusal(Path::new("/dev")).contains("has the format"));
    assert!(refusal(&folder("Dropbox/a")).contains("synchronised by Dropbox"));

    let closed = folder("Closed");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o500)).unwrap();
    assert!(refusal(&closed).contains("cannot write"));

    fs::write(folder("Full/Tandem").join("letter.txt"), "").unwrap();
    assert!(refusal(&mac.root.join("Full")).contains("with other files"));
    symlink(mac.disk(), folder("Linked").join("Tandem")).unwrap();
    assert!(refusal(&mac.root.join("Linked")).contains("in this folder already"));

    symlink(folder("Dropbox/b"), folder("Leads away").join("Tandem")).unwrap();
    assert!(refusal(&mac.root.join("Leads away")).contains("synchronised by Dropbox"));

    // An empty one is as good as none, also if it is chosen itself. The Finder shows it as empty with its own file.
    let empty = folder("Empty/Tandem");
    fs::write(empty.join(".DS_Store"), "1").unwrap();
    for chosen in [&empty, empty.parent().unwrap()] {
        assert_eq!(find(chosen).unwrap(), target::Target { folder: empty.clone(), found: None });
    }
    assert_eq!(find(&mac.root.join("Other disk")).unwrap().folder, mac.other());
}

#[test]
fn data_that_is_there_is_offered_only_if_this_version_can_read_it() {
    let mac = with_other_data();
    let find = |chosen: &Path| target::find(&mac.usual, chosen, &mac.root);
    // The folder itself, or the one that it is in
    for chosen in [mac.other(), mac.root.join("Other disk")] {
        let found = find(&chosen).unwrap();
        assert_eq!((found.folder, found.found.unwrap().of("meetings")), (mac.other(), 2));
    }
    let sql = |text: &str| assert!(Command::new("/usr/bin/sqlite3").arg(mac.other().join(DATABASE)).arg(text).status().unwrap().success());
    sql("INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (99990101000000, 'later', 1, x'00', 0)");
    assert!(format!("{:#}", find(&mac.other()).unwrap_err()).contains("another version of Tandem"));
    // Also if it changes after the question
    mac.change(Kind::Use, Some(mac.other()));
    assert_eq!((mac.note().state, mac.usual.link()), (State::Failed, None));
    sql("DELETE FROM _sqlx_migrations WHERE version = 99990101000000");
    assert!(find(&mac.other()).is_ok());
    sql("DROP TABLE meetings");
    assert!(format!("{:#}", find(&mac.other()).unwrap_err()).contains("no database of Tandem"));
    fs::write(mac.other().join(DATABASE), "text").unwrap();
    assert!(format!("{:#}", find(&mac.other()).unwrap_err()).contains("cannot be used"));
    assert!(mac.other().join("dictations/a.wav").exists());
}

#[test]
fn data_from_before_the_app_got_its_name_is_found_and_new_data_is_not_called_like_that() {
    let mac = with_other_data();
    let (disk, old) = (mac.root.join("Other disk"), mac.root.join("Other disk/Meetily"));
    let find = |chosen: &Path| target::find(&mac.usual, chosen, &mac.root);
    // Data with the new name go first
    fs::create_dir(&old).unwrap();
    fs::copy(mac.other().join(DATABASE), old.join(DATABASE)).unwrap();
    assert_eq!(find(&disk).unwrap().folder, mac.other());
    fs::remove_dir_all(&old).unwrap();
    // The old folder is as empty as the new one
    fs::rename(mac.other(), mac.root.join("aside")).unwrap();
    fs::create_dir(&old).unwrap();
    assert_eq!(find(&disk).unwrap(), target::Target { folder: mac.other(), found: None });
    fs::remove_dir(&old).unwrap();
    // The user has chosen this disk before
    fs::rename(mac.root.join("aside"), &old).unwrap();
    for chosen in [&old, &disk] {
        let found = find(chosen).unwrap();
        assert_eq!((found.folder, found.found.unwrap().of("meetings")), (old.clone(), 2));
    }
    // It is used where it is, and not offered to itself
    mac.change(Kind::Use, Some(old.clone()));
    assert_eq!((mac.note().state, mac.usual.link()), (State::Done, Some(old.clone())));
    assert!(format!("{:#}", find(&disk).unwrap_err()).contains("in this folder already"));
}

/// The database as the app that Tandem was made from makes it. Tandem has all of its migrations, and more.
fn first_app() -> sqlx::migrate::Migrator {
    let known = crate::database::manager::MIGRATIONS.iter().filter(|migration| migration.version <= 20251229000000);
    sqlx::migrate::Migrator { migrations: known.cloned().collect(), ..sqlx::migrate::Migrator::DEFAULT }
}

fn opens(app: &sqlx::migrate::Migrator, folder: &Path) -> Result<(), sqlx::migrate::MigrateError> {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(folder.join(DATABASE)).create_if_missing(true);
        let db = sqlx::SqlitePool::connect_with(options).await.unwrap();
        let result = app.run(&db).await;
        db.close().await;
        result
    })
}

/// As docs/MEETINGS.md tells it to people who come from that app, or from a Tandem with another identifier
#[test]
fn the_meetings_of_another_app_come_with_a_copy_and_it_keeps_its_own() {
    let mac = Mac::new();
    let sql = |folder: &Path, text: &str| {
        let output = Command::new("/usr/bin/sqlite3").args(["-cmd", ".timeout 60000"]).arg(folder.join(DATABASE)).arg(text).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    };
    let theirs = mac.root.join("Application Support/com.meetily.ai");
    fs::create_dir(&theirs).unwrap();
    opens(&first_app(), &theirs).unwrap();
    sql(&theirs, "INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES ('1', 'Theirs', '2025-12-20 12:00:00', '', '/Movies/meetily-recordings/Theirs');
        INSERT INTO settings (id, provider, model, whisperModel, openaiApiKey) VALUES ('1', 'openai', 'x', 'y', 'their key')");

    let refusal = format!("{:#}", propose(&mac.usual, Some(&theirs), &mac.root).unwrap_err());
    assert!(refusal.contains("another app") && refusal.contains("choose the copy"), "{refusal}");
    // As the Finder does it
    let copy = mac.root.join("Application Support/com.meetily.ai copy");
    assert!(Command::new("/bin/cp").arg("-R").args([&theirs, &copy]).status().unwrap().success());
    let proposal = serde_json::to_value(propose(&mac.usual, Some(&copy), &mac.root).unwrap()).unwrap();
    assert_eq!((&proposal["found"]["meetings"], &proposal["here"]["meetings"]), (&1.into(), &2.into()));
    confirm(&mac.usual, Some(&copy), true, &mac.root).unwrap().save(&mac.usual).unwrap();
    drop(mac.start(&mut User::nobody()).unwrap());
    assert_eq!((mac.note().state, mac.usual.link()), (State::Done, Some(copy.clone())));
    assert_whole(&mac.note().kept.unwrap());

    // The app opens it. The key goes into the keychain after that, and the recordings are where they were.
    opens(&crate::database::manager::MIGRATIONS, &mac.usual.0).unwrap();
    let is_there = || {
        assert_eq!(titles(&mac.usual.0), ["Theirs"]);
        assert_eq!(sql(&mac.usual.0, "SELECT folder_path FROM meetings; SELECT openaiApiKey FROM settings"), "/Movies/meetily-recordings/Theirs\ntheir key");
    };
    is_there();
    // The way into its own folder
    mac.change(Kind::Copy, None);
    assert_eq!((mac.note().state, mac.usual.link()), (State::Done, None), "{:?}", mac.note().problem);
    is_there();

    // Without the copy the other app would not open any more
    assert!(matches!(opens(&first_app(), &mac.usual.0), Err(sqlx::migrate::MigrateError::VersionMissing(20261228000000))));
    opens(&first_app(), &theirs).unwrap();
    assert_eq!(sql(&theirs, "SELECT title FROM meetings"), "Theirs");
}

#[test]
fn data_that_another_app_has_moved_is_not_shared_with_it() {
    let mac = with_other_data();
    let link = mac.root.join("Application Support/com.example.old");
    symlink(mac.other(), &link).unwrap();
    for chosen in [mac.other(), mac.root.join("Other disk"), link.clone()] {
        let refusal = format!("{:#}", target::find(&mac.usual, &chosen, &mac.root).unwrap_err());
        assert!(refusal.contains("another app"), "{refusal}");
    }
    // Its own link is another matter
    fs::remove_file(&link).unwrap();
    mac.change(Kind::Use, Some(mac.other()));
    assert!(format!("{:#}", target::find(&mac.usual, &mac.other(), &mac.root).unwrap_err()).contains("in this folder already"));
}

/// The documents tell the user to delete old data
#[test]
fn data_that_is_in_use_or_nowhere_else_is_not_called_old() {
    let name = |path: &Path| path.file_name().unwrap().to_str().unwrap().to_string();
    // Back to the folder from before the move
    let mac = Mac::new();
    mac.change(Kind::Copy, Some(mac.disk()));
    let old = mac.note().kept.unwrap();
    assert!(name(&old).starts_with("app (old data, 20"));
    mac.change(Kind::Use, Some(old.clone()));
    let note = mac.note();
    let place = mac.root.join("Application Support/app 2");
    assert_eq!((note.state, mac.usual.link(), note.kept, old.exists()), (State::Done, Some(place), Some(mac.disk()), false), "{:?}", note.problem);
    drop(mac.start(&mut User::nobody()).unwrap());
    mac.assert_whole();
    mac.change(Kind::Copy, None);
    mac.assert_whole();
    assert!(mac.usual.link().is_none());

    // What the user leaves for other data is not a copy
    let mac = with_other_data();
    fs::write(mac.usual.0.join("own.json"), "1").unwrap();
    mac.change(Kind::Use, Some(mac.other()));
    let own = mac.note().kept.unwrap();
    assert!(name(&own).starts_with("app (other data, 20"), "{}", own.display());
    mac.change(Kind::Use, Some(own));
    mac.assert_whole();
    assert!(mac.usual.0.join("own.json").exists() && mac.note().kept == Some(mac.other()));
}

#[test]
fn a_folder_that_was_not_used_after_all_has_its_name_back() {
    let mac = Mac::new();
    mac.change(Kind::Copy, Some(mac.disk()));
    let old = mac.note().kept.unwrap();
    let names = mac.names("Application Support");
    // Another program has the database
    let mut other = other_program(&mac.usual.0, "");
    carry_out(&mac.usual, mac.wanted(Kind::Use, Some(old.clone())), NOW, &mut |_| {});
    other.kill().unwrap();
    other.wait().unwrap();
    assert_eq!((mac.note().state, mac.names("Application Support")), (State::Failed, names.clone()));

    // The power fails just before the link changes
    let new = mac.root.join("Application Support/app 2");
    let note = Note { state: State::Started, to: Some(new.clone()), was: Some(old.clone()), kept: Some(mac.disk()), ..mac.wanted(Kind::Use, None) };
    note.save(&mac.usual).unwrap();
    fs::rename(&old, &new).unwrap();
    let lock = mac.start(&mut User::nobody()).unwrap();
    assert_eq!((mac.note().state, mac.usual.link()), (State::Failed, Some(mac.disk())));
    drop(lock);
    let mut now = mac.names("Application Support");
    now.retain(|name| name != "app.lock");
    assert_eq!(now, names);
    assert_whole(&old);
}

#[test]
fn the_old_folder_stays_known_until_another_change_is_made() {
    let mac = Mac::new();
    mac.change(Kind::Copy, Some(mac.disk()));
    let old = mac.note().kept.clone();
    let known = || Note::last_made(&mac.usual).and_then(|note| note.kept);
    // Twice, and with a stop in between
    for _ in 0..2 {
        fs::create_dir_all(mac.other()).unwrap();
        fs::write(mac.other().join("letter.txt"), "").unwrap();
        mac.wanted(Kind::Copy, Some(mac.other())).save(&mac.usual).unwrap();
        assert_eq!(known(), old);
        drop(mac.start(&mut User::nobody()).unwrap());
        assert_eq!((mac.note().state, mac.note().kept, known()), (State::Failed, None, old.clone()));
    }
    fs::remove_dir_all(mac.other()).unwrap();
    mac.change(Kind::Copy, Some(mac.other()));
    assert!(mac.note().state == State::Done && known() == mac.note().kept && known() != old);
    assert_eq!(mac.note().before, None);
}

#[test]
fn nothing_stays_wanted_if_meetily_does_not_open_again() {
    let mac = Mac::new();
    let wanted = confirm(&mac.usual, Some(&mac.disk()), false, &mac.root).unwrap();
    let error = begin_again(&mac.usual, wanted, Command::new(mac.root.join("no program"))).unwrap_err();
    assert!(error.to_string().contains("nothing was changed"));
    drop(mac.start(&mut User::nobody()).unwrap());
    assert!(mac.usual.link().is_none() && !mac.disk().exists() && !has_news(&mac.usual.0), "the user has seen the error");
    mac.assert_whole();
}

/// As after another Mac with the same disk. The app would end at the database.
#[test]
fn data_of_a_newer_meetily_is_asked_about() {
    let mac = Mac::moved();
    // `titles` closes the database a moment later
    let sql = |text: &str| assert!(Command::new("/usr/bin/sqlite3").args(["-cmd", ".timeout 60000"]).arg(mac.disk().join(DATABASE)).arg(text).status().unwrap().success());
    sql("INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (99990101000000, 'later', 1, x'00', 0)");
    let mut asked = Vec::new();
    assert!(mac.start(&mut User::new(|missing| { asked.push(missing.clone()); Answer::Quit })).is_err());
    assert_eq!(asked, [Missing::Newer(mac.disk())]);
    // This version can still read it for Claude
    assert!(check(&mac.usual.0).is_ok());
    sql("DELETE FROM _sqlx_migrations WHERE version = 99990101000000");
    drop(mac.start(&mut User::nobody()).unwrap());
    mac.assert_whole();
    sql("UPDATE _sqlx_migrations SET checksum = x'00'");
    drop(mac.start(&mut User::new(|_| Answer::UseUsual)).unwrap());
    assert_eq!((mac.note().kind, mac.usual.link(), mac.note().kept), (Kind::Empty, None, Some(mac.disk())));
}

/// Before Tandem could move its data, some have done it themselves. Nothing changes for them, and moving works too.
#[test]
fn a_link_that_the_user_has_made_stays_as_it_is() {
    // As the Tab key writes it in a terminal, and without the whole path
    for (link, moves_to) in [("Disk/Tandem/", None), ("../Disk/Tandem", Some("Other disk/Tandem"))] {
        let mac = Mac::new();
        let recording = mac.disk().join("recordings/a");
        fs::rename(&mac.usual.0, mac.disk()).unwrap();
        fs::create_dir_all(&recording).unwrap();
        let link = if link.starts_with("..") { PathBuf::from(link) } else { mac.root.join(link) };
        symlink(&link, &mac.usual.0).unwrap();
        fs::write(mac.disk().join("recording_preferences.json"), serde_json::json!({ "preferences": { "save_folder": mac.disk().join("recordings") } }).to_string()).unwrap();
        drop(mac.start(&mut User::nobody()).unwrap());
        assert!(fs::read_link(&mac.usual.0).unwrap().as_os_str() == link.as_os_str() && Note::load(&mac.usual).is_none());
        mac.assert_whole();

        mac.change(Kind::Copy, moves_to.map(|to| mac.root.join(to)));
        assert_eq!((mac.note().state, mac.disk().exists()), (State::Done, false), "{:?}", mac.note());
        mac.assert_whole();
        let kept = mac.note().kept.unwrap();
        assert!(kept.file_name().unwrap().to_str().unwrap().starts_with("Tandem (old data, "), "{}", kept.display());
        assert_whole(&kept);
        let settings: serde_json::Value = store::load(&mac.usual.0.join("recording_preferences.json")).unwrap().unwrap();
        assert_eq!(settings["preferences"]["save_folder"], serde_json::json!(mac.usual.0.join("recordings")), "{}", link.display());
    }
}
