//! The app can get another name or another folder. What it has written outside of its data then leads to a program that is
//! not there any more: its command in the terminal, its hooks in the coding agents, and the file that opens it at login.
//! At the start they get the new place. Nothing else is changed: nothing that leads to a program that is still there, that
//! belongs to an app with other data, or that cannot be read.

use std::path::{Path, PathBuf};

/// The program of this app as it runs now
pub fn program() -> std::io::Result<PathBuf> {
    std::fs::canonicalize(std::env::current_exe()?)
}

/// An error does not tell that, for example a folder that cannot be entered.
pub fn is_gone(program: &Path) -> bool {
    matches!(program.try_exists(), Ok(false))
}

/// The app with this program, if it is there and has another identifier: a second Tandem, or the one that it was made from.
/// It has data of its own, and what leads to it stays with it.
pub fn other_app(program: &Path, id: &str) -> Option<PathBuf> {
    let app = bundle(program).filter(|_| program.exists())?;
    let is_other = crate::cli::identifier(&app.join("Contents/Info.plist")).is_some_and(|found| found != id);
    is_other.then(|| app.to_path_buf())
}

/// "/Applications/Tandem.app" for "/Applications/Tandem.app/Contents/MacOS/meetily"
pub fn bundle(program: &Path) -> Option<&Path> {
    program.ancestors().nth(3).filter(|folder| folder.extension().is_some_and(|extension| extension == "app"))
}

/// Where this app is
pub struct Place<'a> {
    pub program: &'a Path,
}

impl<'a> Place<'a> {
    /// Nothing for a build that is not installed, and for an app that was never moved out of its download: macOS runs it from
    /// a place that changes every time.
    pub fn of(program: &'a Path) -> Option<Self> {
        let is_installed = bundle(program).is_some() && !program.to_string_lossy().contains("/AppTranslocation/");
        is_installed.then_some(Self { program })
    }

    /// Whether the other program was this app under another name. For what does not say whose data it uses.
    pub fn has_replaced(&self, other: &Path) -> bool {
        let folder = |program| bundle(program).and_then(Path::parent);
        other.file_name() == self.program.file_name() && folder(other).is_some() && folder(other) == folder(self.program) && is_gone(other)
    }
}

#[cfg(target_os = "macos")]
pub fn start(app: &tauri::AppHandle) {
    use tauri::Manager;
    let app = app.clone();
    std::thread::spawn(move || {
        let (Ok(program), Ok(data_dir)) = (program(), app.path().app_data_dir()) else { return };
        let Some(place) = Place::of(&program) else { return };
        if let Err(e) = crate::cli::repair(&place, &app.config().identifier) {
            log::warn!("The command was not looked after: {e:#}");
        }
        crate::agents::commands::repair(&data_dir);
        if let Err(e) = repair_login_item(&app, &place) {
            log::warn!("Opening at login was not looked after: {e:#}");
        }
    });
}

/// Another app that opens at login with the file of this one. All Tandems have the same name, and the file has it too.
#[cfg(target_os = "macos")]
pub fn other_at_login(app: &tauri::AppHandle<impl tauri::Runtime>) -> Option<PathBuf> {
    let file = login_items().ok()?.join(format!("{}.plist", app.package_info().name));
    other_in(&file, &app.config().identifier)
}

#[cfg(not(target_os = "macos"))]
pub fn other_at_login(_app: &tauri::AppHandle<impl tauri::Runtime>) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "macos")]
fn other_in(file: &Path, id: &str) -> Option<PathBuf> {
    let (_, program) = login_item(&std::fs::read_to_string(file).ok()?)?;
    other_app(&program, id)
}

#[cfg(target_os = "macos")]
fn login_items() -> anyhow::Result<PathBuf> {
    use anyhow::Context;
    Ok(dirs::home_dir().context("There is no home folder")?.join("Library/LaunchAgents"))
}

/// macOS starts what stands in these files. They have the name that the app had when it was switched on in the settings.
#[cfg(target_os = "macos")]
fn repair_login_item(app: &tauri::AppHandle, place: &Place) -> anyhow::Result<()> {
    use tauri_plugin_autostart::ManagerExt;
    let folder = login_items()?;
    let own = folder.join(format!("{}.plist", app.package_info().name));
    let lost = lost_login_items(&folder, place, &own)?;
    if lost.is_empty() {
        return Ok(());
    }
    app.autolaunch().enable()?;
    for file in lost.iter().filter(|file| **file != own) {
        std::fs::remove_file(file)?;
    }
    log::info!("The app opens at login from its new place");
    Ok(())
}

/// The files that this app has written under another name or for another place. `own` is the one of today.
#[cfg(target_os = "macos")]
fn lost_login_items(folder: &Path, place: &Place, own: &Path) -> std::io::Result<Vec<PathBuf>> {
    let files = match std::fs::read_dir(folder) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        files => files?,
    };
    let is_lost = |file: &PathBuf| {
        // Somebody can have a link there
        let is_file = std::fs::symlink_metadata(file).is_ok_and(|about| about.is_file()) && file.extension().is_some_and(|extension| extension == "plist");
        let Some((name, program)) = std::fs::read_to_string(file).ok().filter(|_| is_file).as_deref().and_then(login_item) else { return false };
        let is_known = file.file_stem().is_some_and(|stem| stem == name.as_str());
        is_known && match file == own {
            true => is_gone(&program) && program.file_name() == place.program.file_name(),
            false => program == place.program || place.has_replaced(&program),
        }
    };
    let lost: Vec<PathBuf> = files.filter_map(|file| Some(file.ok()?.path())).filter(is_lost).collect();
    // Another program can have a file with the name of today, and it would be written over
    let leads_here = || std::fs::read_to_string(own).ok().as_deref().and_then(login_item).is_some_and(|(_, program)| program == place.program);
    let is_free = std::fs::symlink_metadata(own).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    Ok(if is_free || lost.iter().any(|file| file == own) || leads_here() { lost } else { Vec::new() })
}

/// The name in such a file, and the program that it starts, if the app has written it (`auto-launch`, without escapes)
#[cfg(target_os = "macos")]
fn login_item(text: &str) -> Option<(String, PathBuf)> {
    let after = |key: &str| Some(text.split_once(&format!("<key>{key}</key>"))?.1.trim_start());
    let name = after("Label")?.strip_prefix("<string>")?.split_once("</string>")?.0;
    let words = after("ProgramArguments")?.strip_prefix("<array>")?.split_once("</array>")?.0;
    let program = words.strip_prefix("<string>")?.strip_suffix(&format!("</string><string>{}</string>", crate::call_detection::BACKGROUND_FLAG))?;
    (!program.contains("<string>")).then(|| (name.to_string(), program.into()))
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn only_an_installed_app_has_a_place() {
        for (program, is_one) in [
            ("/Applications/Tandem.app/Contents/MacOS/meetily", true),
            ("/Users/me/code/target/debug/meetily", false),
            ("/private/var/folders/x/AppTranslocation/1/d/Tandem.app/Contents/MacOS/meetily", false),
        ] {
            assert_eq!(Place::of(Path::new(program)).is_some(), is_one, "{program}");
        }
    }

    #[test]
    fn a_second_tandem_goes_on_opening_at_login() {
        let dir = tempfile::tempdir().unwrap();
        let (other, file) = (app_at(dir.path(), "Second.app", "com.example.old"), dir.path().join("Tandem.plist"));
        assert_eq!(other_in(&file, "org.example.app"), None, "nobody opens at login");
        std::fs::write(&file, item("Tandem", &other)).unwrap();
        assert_eq!(other_in(&file, "org.example.app"), Some(dir.path().join("Second.app")));
        // This one, also from another place, as before
        assert_eq!(other_in(&file, "com.example.old"), None);
        // It is gone
        std::fs::remove_file(&other).unwrap();
        assert_eq!(other_in(&file, "org.example.app"), None);
        // A build that is in no app
        std::fs::write(&file, item("Tandem", &std::env::current_exe().unwrap())).unwrap();
        assert_eq!(other_in(&file, "org.example.app"), None);
    }

    /// As the plugin writes it
    fn item(name: &str, program: &Path) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n  <dict>\n  <key>Label</key>\n  <string>{name}</string>\n  <key>ProgramArguments</key>\n  \
             <array><string>{}</string><string>--background</string></array>\n  <key>RunAtLoad</key>\n  <true/>\n  </dict>\n</plist>",
            program.display()
        )
    }

    #[test]
    fn opening_at_login_is_found_under_the_old_name() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("LaunchAgents");
        let at = |place: &str| dir.path().join(place).join("Contents/MacOS/meetily");
        for place in ["Applications/Tandem.app", "Applications/Other.app"] {
            std::fs::create_dir_all(at(place).parent().unwrap()).unwrap();
            std::fs::write(at(place), "").unwrap();
        }
        let program = at("Applications/Tandem.app");
        let place = Place::of(&program).unwrap();
        let own = folder.join("Tandem.plist");
        let lost = || {
            let files = lost_login_items(&folder, &place, &own).unwrap();
            let mut names: Vec<String> = files.iter().map(|file| file.file_name().unwrap().to_str().unwrap().to_string()).collect();
            names.sort();
            names
        };
        assert_eq!(lost(), [""; 0], "there is no such folder");
        std::fs::create_dir(&folder).unwrap();
        let write = |file: &str, text: String| std::fs::write(folder.join(file), text).unwrap();
        // From other programs, for other programs, and changed ones
        write("org.example.plist", item("org.example", Path::new("/usr/bin/true")));
        write("Other.plist", item("Other", &at("Applications/Other.app")));
        write("Elsewhere.plist", item("Elsewhere", &at("Elsewhere/Gone.app")));
        write("Mine.plist", item("Meetily", &at("Applications/Gone.app")));
        write("More.plist", item("More", &at("Applications/Gone.app")).replace("--background", "--other"));
        write("Linked.txt", item("Linked", &at("Applications/Gone.app")));
        std::os::unix::fs::symlink(folder.join("Linked.txt"), folder.join("Linked.plist")).unwrap();
        write("Tandem.plist", item("Tandem", &program));
        assert_eq!(lost(), [""; 0]);
        // The app was renamed, or it has the name of today only since this version
        write("Meetily X.plist", item("Meetily X", &at("Applications/Meetily X.app")));
        write("meetily.plist", item("meetily", &program));
        assert_eq!(lost(), ["Meetily X.plist", "meetily.plist"]);
        // It was moved with the name of today
        write("Tandem.plist", item("Tandem", &at("Downloads/Tandem.app")));
        assert_eq!(lost(), ["Meetily X.plist", "Tandem.plist", "meetily.plist"]);
        // It was switched on only under the old name
        std::fs::remove_file(&own).unwrap();
        assert_eq!(lost(), ["Meetily X.plist", "meetily.plist"]);
        // Another program has the name of today
        write("Tandem.plist", item("Tandem", Path::new("/usr/bin/true")));
        assert_eq!(lost(), [""; 0]);
    }
}

/// The program of an app that is there
#[cfg(test)]
pub(crate) fn app_at(folder: &Path, name: &str, id: &str) -> PathBuf {
    let contents = folder.join(name).join("Contents");
    std::fs::create_dir_all(contents.join("MacOS")).unwrap();
    std::fs::write(contents.join("Info.plist"), format!("<dict><key>CFBundleIdentifier</key><string>{id}</string></dict>")).unwrap();
    std::fs::write(contents.join("MacOS/meetily"), "").unwrap();
    contents.join("MacOS/meetily")
}
