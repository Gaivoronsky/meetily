//! Updates from a server on this computer, with a key that is made up for each test. No test uses the real folder of the
//! data, the app that is installed, or the internet.

use super::replace::tests::{app as signed_app, archive, version, ID};
use super::*;
use crate::database::manager::DatabaseManager;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::Listener;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// As `tauri signer` makes them: the files of minisign, and all of that in Base64 once more
struct Key(Ed25519KeyPair);

impl Key {
    fn new() -> Self {
        let bytes = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
        Self(Ed25519KeyPair::from_pkcs8(bytes.as_ref()).unwrap())
    }

    fn in_file(&self, bytes: &[u8]) -> String {
        STANDARD.encode([b"Ed", &[7; 8][..], bytes].concat())
    }

    fn public(&self) -> String {
        STANDARD.encode(format!("untrusted comment: made up\n{}\n", self.in_file(self.0.public_key().as_ref())))
    }

    fn sign(&self, data: &[u8]) -> String {
        let (signature, comment) = (self.0.sign(data), "made up");
        let whole = self.0.sign(&[signature.as_ref(), comment.as_bytes()].concat());
        STANDARD.encode(format!("untrusted comment: made up\n{}\ntrusted comment: {comment}\n{}\n", self.in_file(signature.as_ref()), STANDARD.encode(whole)))
    }
}

/// What the server gives for a path, and what it was asked
#[derive(Default)]
struct Shelf {
    files: Vec<(&'static str, Vec<u8>)>,
    requests: Vec<String>,
    /// Gives only the first half of the archive, and waits then
    stalls: bool,
    /// Instead of any file
    trouble: Option<&'static str>,
}

/// Returns its address
async fn serve(shelf: Arc<Mutex<Shelf>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let shelf = shelf.clone();
            tokio::spawn(async move {
                let (mut request, mut buffer) = (Vec::new(), [0; 4096]);
                while !request.windows(4).any(|end| end == b"\r\n\r\n") {
                    let count = socket.read(&mut buffer).await.unwrap();
                    assert_ne!(count, 0);
                    request.extend_from_slice(&buffer[..count]);
                }
                let request = String::from_utf8(request).unwrap();
                let path = request.split(' ').nth(1).unwrap().to_string();
                let (body, stalls, trouble) = {
                    let mut shelf = shelf.lock().unwrap();
                    shelf.requests.push(request);
                    let file = shelf.files.iter().find(|(name, _)| *name == path && shelf.trouble.is_none());
                    (file.map(|(_, body)| body.clone()), shelf.stalls && path == ARCHIVE, shelf.trouble)
                };
                let status = if body.is_some() { "200 OK" } else { trouble.unwrap_or("404 Not Found") };
                let body = body.unwrap_or_else(|| b"<html>Not Found</html>".to_vec());
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let end = if stalls { body.len() / 2 } else { body.len() };
                let _ = socket.write_all(&[head.as_bytes(), &body[..end]].concat()).await;
                if stalls {
                    std::future::pending::<()>().await;
                }
                let _ = socket.shutdown().await;
            });
        }
    });
    address
}

const NEWS_FILE: &str = "/latest.json";
const ARCHIVE: &str = "/Tandem.app.tar.gz";

/// An app of version 0.1.0, as an installed one, with data and a server of its own
struct World {
    dir: tempfile::TempDir,
    desk: Desk<MockRuntime>,
    shelf: Arc<Mutex<Shelf>>,
    address: String,
    key: Key,
    progress: Arc<Mutex<Vec<serde_json::Value>>>,
    _app: tauri::App<MockRuntime>,
}

fn app_with(updater: serde_json::Value) -> tauri::App<MockRuntime> {
    let mut context = mock_context(noop_assets());
    context.config_mut().identifier = ID.into();
    context.config_mut().plugins.0.insert("updater".into(), updater);
    mock_builder().plugin(tauri_plugin_updater::Builder::new().build()).build(context).unwrap()
}

impl World {
    async fn new() -> Self {
        let (shelf, key, dir) = (Arc::new(Mutex::new(Shelf::default())), Key::new(), tempfile::tempdir().unwrap());
        let address = serve(shelf.clone()).await;
        let app = app_with(json!({ "pubkey": key.public(), "endpoints": [format!("{address}{NEWS_FILE}")], "dangerousInsecureTransportProtocol": true }));
        let (data_dir, applications) = (dir.path().join("data"), dir.path().join("Applications"));
        for folder in [&data_dir, &applications] {
            std::fs::create_dir(folder).unwrap();
        }
        signed_app(&applications, ID, "0.1.0");
        let db_manager = DatabaseManager::new(data_dir.join("meeting_minutes.sqlite").to_str().unwrap(), "").await.unwrap();
        app.manage(AppState { db_manager });
        app.manage(InPlace::default());
        let progress = Arc::new(Mutex::new(Vec::new()));
        let told = progress.clone();
        app.listen("update-progress", move |event| told.lock().unwrap().push(serde_json::from_str(event.payload()).unwrap()));
        let desk = Desk { app: app.handle().clone(), data_dir, obstacle: || None };
        Self { dir, desk, shelf, address, key, progress, _app: app }
    }

    fn installed(&self) -> PathBuf {
        self.dir.path().join("Applications/Tandem.app")
    }

    fn names(&self, folder: &str) -> Vec<String> {
        std::fs::read_dir(self.dir.path().join(folder)).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect()
    }

    fn put(&self, path: &'static str, body: impl Into<Vec<u8>>) {
        let mut shelf = self.shelf.lock().unwrap();
        shelf.files.retain(|(name, _)| *name != path);
        shelf.files.push((path, body.into()));
    }

    /// Says that there is this version. `signature` is that of the archive, if nothing else is given
    fn publish(&self, version: &str, archive: Vec<u8>, signature: Option<String>) {
        let signature = signature.unwrap_or_else(|| self.key.sign(&archive));
        let file = json!({ "version": version, "notes": "**New**", "pub_date": "2027-01-02T10:00:00Z", "platforms": { "darwin-aarch64": { "signature": signature, "url": format!("{}{ARCHIVE}", self.address) } } });
        self.put(NEWS_FILE, file.to_string());
        self.put(ARCHIVE, archive);
    }

    fn pool(&self) -> sqlx::SqlitePool {
        self.desk.pool().unwrap()
    }

    /// How many meetings are in the copy
    async fn meetings_in_copy(&self) -> i64 {
        let copy = copy::place(&self.desk.data_dir);
        spawn_blocking(move || crate::data_place::database::read_quickly(&copy).unwrap().of("meetings")).await.unwrap()
    }

    async fn add_meeting(&self, id: &str) {
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?, '', '', '')").bind(id).execute(&self.pool()).await.unwrap();
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.shelf.lock().unwrap().requests)
    }
}

fn new_app(id: &str, version: &str) -> Vec<u8> {
    archive(&signed_app(tempfile::tempdir().unwrap().path(), id, version))
}

/// There is one place for a download, and the tests run at the same time
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[test]
fn an_app_without_an_address_has_no_updates() {
    // As in tauri.conf.json, also with a key that is none
    let app = app_with(json!({ "pubkey": "PUBLIC_KEY_OF_TANDEM", "endpoints": [] }));
    assert!(!is_there(app.handle()));
    let asked = tauri::async_runtime::block_on(ask(app.handle()));
    assert!(matches!(asked, Err(Error::EmptyEndpoints)));
}

#[tokio::test]
async fn a_look_tells_nothing_about_the_user_and_finds_what_is_newer() {
    let world = World::new().await;
    assert!(is_there(&world.desk.app));
    // Before the user has answered
    assert_eq!(world.desk.updates().unwrap(), Updates { version: "0.1.0".into(), looks: None, last_look: None, found: None, is_in_place: false, is_put_away: false, installed: None });
    // As it was until 0.7.1: nobody has made such a file. The second request finds that out
    assert!(world.desk.look(true).await.unwrap().is_none());
    let requests = world.asked();
    assert_eq!(requests.len(), 2);
    for (request, accept) in requests.iter().zip(["accept: application/json", "accept: */*"]) {
        let mut lines: Vec<&str> = request.trim_end().split("\r\n").collect();
        lines.sort_by_key(|line| line.to_lowercase());
        assert_eq!(lines, [accept, "GET /latest.json HTTP/1.1", &format!("host: {}", &world.address["http://".len()..]), "user-agent: Tandem"]);
    }
    let looked = world.desk.updates().unwrap().last_look.unwrap();
    assert!((chrono::Utc::now().timestamp() - looked).abs() < 60);

    for (version, is_found) in [("0.1.0", false), ("0.0.9", false), ("v0.1.1", true), ("0.10.0", true), ("0.1.0", false)] {
        world.publish(version, Vec::new(), None);
        assert_eq!(world.desk.look(true).await.unwrap().is_some(), is_found, "{version}");
        let found = world.desk.updates().unwrap().found;
        assert_eq!(found, is_found.then(|| Release { version: version.trim_start_matches('v').into(), notes: "**New**".into() }));
    }
    // Nothing for this Mac
    world.put(NEWS_FILE, json!({ "version": "0.2.0", "platforms": { "windows-x86_64": { "signature": "", "url": "https://example.com/a" } } }).to_string());
    assert!(world.desk.look(true).await.unwrap().is_none());
    // No look has downloaded anything
    assert!(world.asked().iter().all(|request| request.starts_with("GET /latest.json ")));
}

#[tokio::test]
async fn a_look_that_fails_says_why_and_counts_too() {
    let world = World::new().await;
    world.publish("0.2.0", Vec::new(), None);
    world.desk.look(false).await.unwrap();
    for body in ["<html>Something else</html>", r#"{"version": "new"}"#, ""] {
        world.desk.remember(|memory| memory.last_look = None).unwrap();
        world.put(NEWS_FILE, body);
        assert!(world.desk.look(true).await.err().unwrap().contains("does not understand"), "{body}");
        let updates = world.desk.updates().unwrap();
        // What was found before stays
        assert!(updates.last_look.is_some() && updates.found.is_some_and(|release| release.version == "0.2.0"));
    }
    // GitHub has trouble, or has had enough of this address. The version is still there, and nobody says that it is not
    for trouble in ["503 Service Unavailable", "429 Too Many Requests"] {
        world.shelf.lock().unwrap().trouble = Some(trouble);
        for is_awaited in [false, true] {
            let error = world.desk.look(is_awaited).await.err().unwrap();
            assert!(error.contains("does not answer as it should"), "{error}");
            assert!(world.desk.updates().unwrap().found.is_some());
        }
        assert!(world.desk.download("0.2.0").await.unwrap_err().contains("does not answer as it should"));
    }
    // The file is gone. The daily look asks only once, so it does not know that. Then the user asks
    world.shelf.lock().unwrap().trouble = Some("404 Not Found");
    world.asked();
    assert!(world.desk.look(false).await.is_err() && world.desk.updates().unwrap().found.is_some());
    assert_eq!(world.asked().len(), 1);
    assert!(world.desk.look(true).await.unwrap().is_none() && world.desk.updates().unwrap().found.is_none());
    let nobody = app_with(json!({ "pubkey": "", "endpoints": ["http://127.0.0.1:9/latest.json"], "dangerousInsecureTransportProtocol": true }));
    let error = in_words(&ask(nobody.handle()).await.err().unwrap());
    assert!(error.contains("connection to GitHub has failed"), "{error}");
    // Nothing is asked if that could not be written down
    world.asked();
    std::fs::remove_dir_all(&world.desk.data_dir).unwrap();
    assert!(world.desk.look(true).await.is_err());
    assert_eq!(world.asked(), [""; 0]);
}

#[tokio::test]
async fn a_newer_version_is_told_instead_of_the_last_one() {
    let world = World::new().await;
    let own = Release::new("0.1.0", None);
    world.desk.remember(|memory| memory.installed = Some(own.clone())).unwrap();
    world.desk.look(true).await.unwrap();
    assert_eq!(world.desk.updates().unwrap().installed, Some(own));
    world.publish("0.2.0", Vec::new(), None);
    world.desk.look(false).await.unwrap();
    let updates = world.desk.updates().unwrap();
    assert!(updates.installed.is_none() && updates.found.is_some());
}

#[tokio::test]
async fn nobody_is_asked_before_the_user_says_yes_and_then_once_a_day() {
    // Everybody is told by the same `NEWS`
    let _turn = ONE_AT_A_TIME.lock().await;
    let world = World::new().await;
    // GitHub has trouble, and that is no reason to ask again
    world.shelf.lock().unwrap().trouble = Some("503 Service Unavailable");
    let begin = |plan| {
        let Desk { app, data_dir, obstacle } = &world.desk;
        tokio::spawn(Desk { app: app.clone(), data_dir: data_dir.clone(), obstacle: *obstacle }.every_day(plan))
    };
    let wait = || tokio::time::sleep(Duration::from_millis(300));
    let answer = |looks| world.desk.remember(|memory| memory.looks = Some(looks)).unwrap();
    let request = || async {
        while world.shelf.lock().unwrap().requests.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // And no other one
        wait().await;
        assert_eq!(world.asked().len(), 1);
    };
    let soon = Duration::from_secs(20);

    let looking = begin(Plan::default());
    wait().await;
    for looks in [false, true] {
        answer(looks);
        wait().await;
        // Nor at once after that
        assert_eq!(world.asked(), [""; 0]);
    }
    assert!(!looking.is_finished());
    looking.abort();
    assert!(looking.await.unwrap_err().is_cancelled());

    // Without the minutes that chance adds
    answer(false);
    let looking = begin(Plan::new(0..1));
    wait().await;
    assert_eq!(world.asked(), [""; 0]);
    answer(true);
    tokio::time::timeout(soon, request()).await.expect("nobody looks");
    for _ in 0..3 {
        noticed();
        wait().await;
    }
    assert_eq!(world.asked(), [""; 0]);
    // A day has gone
    world.desk.remember(|memory| memory.last_look = memory.last_look.map(|last| last - 24 * 60 * 60)).unwrap();
    tokio::time::timeout(soon, request()).await.expect("nobody looks any more");
    looking.abort();
}

#[tokio::test]
async fn an_update_takes_the_place_of_the_app() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let world = World::new().await;
    world.publish("0.2.0", new_app(ID, "0.2.0"), None);
    world.desk.remember(|memory| memory.put_away = Some("0.1.5".into())).unwrap();
    assert_eq!(world.desk.install("0.2.0", world.installed()).await, Ok(true));
    assert_eq!(version(&world.installed()).as_deref(), Some("0.2.0"));
    assert!(copy::is_there(&world.desk.data_dir));
    // The notes are for the new version, which reads the same file
    assert_eq!(world.desk.memory().unwrap().installed, Some(Release { version: "0.2.0".into(), notes: "**New**".into() }));
    let updates = world.desk.updates().unwrap();
    assert!(updates.installed.is_none() && updates.is_in_place);
    {
        let progress = world.progress.lock().unwrap();
        let (first, last) = (&progress[0], progress.last().unwrap());
        assert!(first["all"].as_u64().unwrap() > 1000 && first["is_replacing"] == false, "{first}");
        assert_eq!(*last, json!({ "done": 0, "all": null, "is_replacing": true }));
        let before = &progress[progress.len() - 2];
        assert_eq!(before["done"], before["all"]);
    }
    for request in world.asked() {
        assert!(request.contains("user-agent: Tandem\r\n") && !request.contains("0.1.0"), "{request}");
    }
}

#[tokio::test]
async fn whatever_goes_wrong_leaves_everything_as_it_was() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let world = World::new().await;
    let (good, other) = (new_app(ID, "0.2.0"), Key::new());
    let signed_by_other = other.sign(&good);
    let signature_of_another_file = world.key.sign(b"another file");
    // The signature of an old version is a good one, so the file must not pass for a new one
    let old = new_app(ID, "0.0.1");
    for (archive, signature, says) in [
        (good.clone(), Some(signed_by_other), "not signed by the makers"),
        (good.clone(), Some(signature_of_another_file), "not signed by the makers"),
        (good.clone(), Some("nothing".into()), "not signed by the makers"),
        (old, None, "not version 0.2.0"),
        (new_app("org.example.other", "0.2.0"), None, "not version 0.2.0 of this app"),
        (b"no archive".to_vec(), None, "not unpacked"),
    ] {
        world.publish("0.2.0", archive, signature);
        let error = world.desk.install("0.2.0", world.installed()).await.unwrap_err();
        assert!(error.contains(says), "{error}");
        assert_eq!(world.names("Applications"), ["Tandem.app"]);
        assert_eq!(version(&world.installed()).as_deref(), Some("0.1.0"));
        assert!(!copy::is_there(&world.desk.data_dir));
    }
    // The file is gone, another version has come, and this one was taken back
    world.publish("0.2.0", good.clone(), None);
    world.shelf.lock().unwrap().files.retain(|(path, _)| *path != ARCHIVE);
    assert!(world.desk.install("0.2.0", world.installed()).await.unwrap_err().contains("does not give the file"));
    world.publish("0.3.0", good.clone(), None);
    assert!(world.desk.install("0.2.0", world.installed()).await.unwrap_err().contains("Version 0.3.0 has come"));
    world.publish("0.1.0", good.clone(), None);
    assert!(world.desk.install("0.2.0", world.installed()).await.unwrap_err().contains("no newer version any more"));
    // Somebody has written another server into the file
    let (elsewhere, asked_there) = (World::new().await, |world: &World| world.asked().len());
    let file = json!({ "version": "0.2.0", "platforms": { "darwin-aarch64": { "signature": world.key.sign(&good), "url": format!("{}{ARCHIVE}", elsewhere.address) } } });
    world.put(NEWS_FILE, file.to_string());
    elsewhere.put(ARCHIVE, good.clone());
    assert!(world.desk.install("0.2.0", world.installed()).await.unwrap_err().contains("is not at GitHub"));
    assert_eq!(asked_there(&elsewhere), 0);
    // The app is gone at the last moment: the copy of the database goes too
    world.publish("0.2.0", good, None);
    assert!(world.desk.install("0.2.0", Path::new(&world.dir.path().join("Applications/Gone.app")).to_path_buf()).await.is_err());
    assert!(!copy::is_there(&world.desk.data_dir) && world.desk.memory().unwrap().installed.is_none());
    assert_eq!(world.names("Applications"), ["Tandem.app"]);
}

#[tokio::test]
async fn an_update_waits_for_what_goes_on_and_can_be_cancelled() {
    use std::sync::atomic::{AtomicU32, Ordering};
    /// How often there is still nothing in the way
    static FREE: AtomicU32 = AtomicU32::new(0);
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    world.desk.obstacle = || match FREE.try_update(Ordering::SeqCst, Ordering::SeqCst, |left| left.checked_sub(1)) {
        Ok(_) => None,
        Err(_) => Some("Testing"),
    };
    world.publish("0.2.0", new_app(ID, "0.2.0"), None);
    // Something goes on already: nothing is asked. Or it begins during the download
    assert_eq!(world.desk.install("0.2.0", world.installed()).await, Ok(false));
    assert_eq!(world.asked(), [""; 0]);
    // Or while the new version is unpacked and the database is copied, which takes seconds too
    for (free, requests) in [(1, 2), (2, 0)] {
        FREE.store(free, Ordering::SeqCst);
        assert_eq!(world.desk.install("0.2.0", world.installed()).await, Ok(false));
        assert_eq!(version(&world.installed()).as_deref(), Some("0.1.0"));
        assert_eq!(world.names("Applications"), ["Tandem.app"]);
        assert!(!copy::is_there(&world.desk.data_dir) && !world.desk.updates().unwrap().is_in_place);
        // The next click needs no download
        assert_eq!(world.asked().len(), requests);
    }
    world.desk.obstacle = || None;
    assert_eq!(world.desk.install("0.2.0", world.installed()).await, Ok(true));
    assert_eq!(world.asked(), [""; 0]);

    // The server is slow, and the user has seen enough
    world.shelf.lock().unwrap().stalls = true;
    world.publish("0.3.0", new_app(ID, "0.3.0"), None);
    let (installed, cancelled) = tokio::join!(world.desk.install("0.3.0", world.installed()), async {
        while world.progress.lock().unwrap().last().is_none_or(|progress| progress["is_replacing"] == true) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let second = world.desk.install("0.3.0", world.installed()).await;
        cancel_update().await;
        second
    });
    assert_eq!(installed, Ok(false));
    assert!(cancelled.unwrap_err().contains("already"));
    assert_eq!(version(&world.installed()).as_deref(), Some("0.2.0"));
}

#[tokio::test]
async fn tandem_does_not_end_by_itself_if_something_has_begun_when_the_new_version_gets_its_place() {
    use std::sync::atomic::{AtomicU32, Ordering};
    static ASKED: AtomicU32 = AtomicU32::new(0);
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    // Just after the exchange
    world.desk.obstacle = || (ASKED.fetch_add(1, Ordering::SeqCst) >= 3).then_some("Testing");
    world.publish("0.2.0", new_app(ID, "0.2.0"), None);
    assert_eq!(world.desk.install("0.2.0", world.installed()).await, Ok(false));
    // It comes with the next start
    assert_eq!(version(&world.installed()).as_deref(), Some("0.2.0"));
    let updates = world.desk.updates().unwrap();
    assert!(updates.is_in_place && updates.found.is_some());
    assert!(world.desk.memory().unwrap().installed.is_some() && copy::is_there(&world.desk.data_dir));
    // Nothing is in the way of the copy from this update
    assert_eq!(world.desk.kept_copy(), None);
    assert_eq!(world.desk.install("0.2.0", world.installed()).await, Ok(false));

    // Or with the next click, and what was written meanwhile is in the copy
    world.add_meeting("late").await;
    world.desk.obstacle = || None;
    world.asked();
    assert_eq!(world.desk.install("0.2.0", world.installed()).await, Ok(true));
    assert_eq!(world.asked(), [""; 0]);
    assert_eq!(world.meetings_in_copy().await, 1);
}

#[tokio::test]
async fn an_update_does_not_go_on_without_its_dialog() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    world.publish("0.2.0", new_app(ID, "0.2.0"), None);
    // The page is loaded again when everything is downloaded
    static IS_DOWNLOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    world.desk.app.listen("update-progress", |event| IS_DOWNLOADED.store(event.payload().contains("\"is_replacing\":true"), std::sync::atomic::Ordering::SeqCst));
    world.desk.obstacle = || {
        if IS_DOWNLOADED.load(std::sync::atomic::Ordering::SeqCst) {
            page_begins();
        }
        None
    };
    assert_eq!(world.desk.install("0.2.0", world.installed()).await, Ok(false));
    assert_eq!(version(&world.installed()).as_deref(), Some("0.1.0"));
    assert!(DOWNLOADED.try_lock().unwrap().is_none(), "nobody needs it any more");
}

#[tokio::test]
async fn an_update_does_not_take_the_place_of_a_copy_that_tandem_has_kept() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let world = World::new().await;
    world.add_meeting("a").await;
    copy::make(&world.pool(), &world.desk.data_dir).await.unwrap();
    // After the last update the meeting is missing
    sqlx::query("DELETE FROM meetings").execute(&world.pool()).await.unwrap();
    let data_dir = world.desk.data_dir.clone();
    assert!(spawn_blocking(move || copy::settle(&data_dir)).await.unwrap().is_some());
    world.publish("0.2.0", new_app(ID, "0.2.0"), None);
    let error = world.desk.install("0.2.0", world.installed()).await.unwrap_err();
    assert!(error.contains("has kept the copy") && error.contains("before-update"), "{error}");
    assert_eq!((world.asked().len(), version(&world.installed()).as_deref()), (0, Some("0.1.0")));
    assert_eq!(world.meetings_in_copy().await, 1);
    // The user has put it into the Trash
    std::fs::remove_dir_all(copy::place(&world.desk.data_dir)).unwrap();
    assert_eq!(world.desk.install("0.2.0", world.installed()).await, Ok(true));
}

#[tokio::test]
async fn the_page_tells_what_it_would_lose() {
    // A page that begins cancels every update
    let _turn = ONE_AT_A_TIME.lock().await;
    let of = |text: &str| serde_json::from_str::<Vec<Unfinished>>(text).unwrap();
    assert_eq!(of(r#"["meeting","summary"]"#), [Unfinished::Meeting, Unfinished::Summary]);
    set_unfinished(of(r#"["summary"]"#)).await;
    // Other tests can be in the way too
    assert!(obstacle().is_some());
    page_begins();
    assert!(on_the_page().is_empty());
}

#[tokio::test]
async fn a_model_of_ollama_is_an_obstacle() {
    // It takes the question and never answers
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let app = app_with(json!({ "pubkey": "", "endpoints": [] }));
    let pulling = tokio::spawn(crate::ollama::ollama::pull_ollama_model(app.handle().clone(), "made-up".into(), Some(address)));
    let _question = listener.accept().await.unwrap();
    assert!(awake::is_running("Downloading a model"));
    pulling.abort();
}

#[test]
fn what_goes_on_is_an_obstacle() {
    let _awake = Awake::without_nap("Testing an update");
    // Other tests can be in the way too
    assert!(obstacle().is_some());
}
