//! A mode as a file, to give it to somebody else.
//!
//! It has what the mode makes of the words, and nothing that belongs to this Mac: no shortcut, no programs and sites with
//! their tunings, no name below a mail, no models, and nothing about the sound. So a file never decides where somebody's words and voice go.
//! Nor does it switch on the text around the cursor. Whatever Tandem would not write itself is refused, and the
//! interface shows the mode before the user adds it.

use super::cloud;
use super::modes::{ContextChoice, Mode, Modes, Polish, Preset, Tone};
use serde::{Deserialize, Serialize};
use tauri::{command, AppHandle, Manager, Runtime};

const VERSION: u32 = 1;
const LARGEST: u64 = 64 * 1024;
/// As in the interface
const LONGEST_NAME: usize = 40;
const LONGEST_INSTRUCTIONS: usize = 10_000;
const UNKNOWN: &str = "This file is no mode of Tandem, or it was changed.";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModeFile {
    meetily_mode: u32,
    name: String,
    /// `null` if there is none. With this function an entry that is missing is an error, as for all others.
    #[serde(deserialize_with = "Option::deserialize")]
    icon: Option<String>,
    preset: Preset,
    /// Only of the preset Custom
    instructions: String,
    tone: Tone,
    polish: Polish,
    always_greets: bool,
    sees: Sees,
    #[serde(deserialize_with = "Option::deserialize")]
    language: Option<String>,
    speakers: bool,
    fit_capital: bool,
}

/// What the language model may see, without the text around the cursor
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sees {
    application: bool,
    selected_text: bool,
    copied_text: bool,
}

/// Newer files can have more in them
#[derive(Deserialize)]
struct Version {
    meetily_mode: u32,
}

fn write(mode: &Mode) -> serde_json::Result<String> {
    let instructions = if mode.preset == Preset::Custom { visible(&mode.instructions) } else { String::new() };
    let context = if may_see(mode.preset) { mode.context } else { ContextChoice::default() };
    let mut file = serde_json::to_string_pretty(&ModeFile {
        meetily_mode: VERSION,
        name: visible(&mode.name).chars().take(LONGEST_NAME).collect::<String>().trim().to_string(),
        icon: mode.icon.clone().filter(|icon| is_icon(icon)),
        preset: mode.preset,
        instructions,
        tone: mode.tone,
        polish: mode.polish,
        always_greets: mode.always_greets,
        sees: Sees { application: context.application, selected_text: context.selected_text, copied_text: context.copied_text },
        language: mode.language.clone().filter(|language| is_language(language)),
        speakers: mode.speakers,
        fit_capital: mode.fit_capital,
    })?;
    file.push('\n');
    Ok(file)
}

/// A new mode without a shortcut, which is not the active one, so nothing uses it by itself
fn read(text: &str) -> Result<Mode, String> {
    let version = serde_json::from_str::<Version>(text).map_err(|_| UNKNOWN)?.meetily_mode;
    if version > VERSION {
        return Err("This mode was saved by a newer version of Tandem.".into());
    }
    let file: ModeFile = serde_json::from_str(text).map_err(|_| UNKNOWN)?;
    let is_short = file.name.chars().count() <= LONGEST_NAME && file.instructions.chars().count() <= LONGEST_INSTRUCTIONS;
    let is_whole = version == VERSION
        && is_short
        && !file.name.is_empty()
        && !file.name.contains('\n')
        && (file.preset == Preset::Custom || file.instructions.is_empty())
        && (may_see(file.preset) || !(file.sees.application || file.sees.selected_text || file.sees.copied_text))
        && file.language.as_deref().is_none_or(is_language)
        && file.icon.as_deref().is_none_or(is_icon);
    if !is_whole {
        return Err(UNKNOWN.into());
    }
    if [&file.name, &file.instructions].iter().any(|text| visible(text) != **text) {
        return Err("This mode has hidden characters or large gaps in its text, so nobody could see all of it.".into());
    }
    let Sees { application, selected_text, copied_text } = file.sees;
    Ok(Mode {
        id: uuid::Uuid::new_v4().to_string(),
        name: file.name,
        icon: file.icon,
        preset: file.preset,
        instructions: file.instructions,
        tone: file.tone,
        polish: file.polish,
        always_greets: file.always_greets,
        context: ContextChoice { application, window: false, copied_text, selected_text },
        language: file.language,
        speakers: file.speakers,
        fit_capital: file.fit_capital,
        ..Default::default()
    })
}

fn is_language(language: &str) -> bool {
    matches!(language, "auto" | "auto-translate") || cloud::single_language(Some(language)).is_some()
}

/// The name of a picture in the interface
fn is_icon(icon: &str) -> bool {
    icon.len() <= 20 && icon.chars().all(|c| c.is_ascii_lowercase())
}

/// The interface shows this choice only for these.
fn may_see(preset: Preset) -> bool {
    matches!(preset, Preset::Super | Preset::Custom)
}

/// Of a text from somebody else, only what is seen
pub fn without_hidden(text: &str) -> String {
    let shown: Vec<char> = text.chars().filter(|c| !is_hidden(*c)).collect();
    shown.iter().enumerate().filter(|(at, c)| !is_joiner(**c) || is_joined(&shown, *at)).map(|(_, c)| c).collect()
}

/// What a reader sees of a text: without hidden characters, and without gaps that push a part of it out of sight
pub(super) fn visible(text: &str) -> String {
    const MOST_LINES: usize = 3;
    const MOST_SPACES: usize = 20;
    let (mut lines, mut spaces) = (0, 0);
    let mut is_seen = |c: char| {
        match c {
            '\n' => (lines, spaces) = (lines + 1, 0),
            c if c.is_whitespace() => spaces += 1,
            _ => (lines, spaces) = (0, 0),
        }
        lines <= MOST_LINES && spaces <= MOST_SPACES
    };
    without_hidden(text).trim().chars().filter(|c| is_seen(*c)).collect()
}

/// Nobody sees these signs, and between the letters of a harmless sentence they could spell another one, which a language
/// model reads. So they stay only where they change what is seen.
fn is_joiner(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0e}' | '\u{fe0f}')
}

fn is_joined(text: &[char], at: usize) -> bool {
    // Letters that are joined or not, as in Persian and Hindi
    let can_join = |c: char| matches!(c, '\u{600}'..='\u{8ff}' | '\u{900}'..='\u{dff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}');
    let is_picture = |c: char| matches!(c, '©' | '®' | '\u{203c}'..='\u{3299}' | '\u{1f000}'..='\u{1faff}') && !c.is_alphanumeric() && !c.is_whitespace();
    let place = |at: Option<usize>| at.and_then(|at| text.get(at)).copied().unwrap_or(' ');
    let (first, before, after) = (place(at.checked_sub(2)), place(at.checked_sub(1)), place(at.checked_add(1)));
    match text[at] {
        // The look of an emoji, or of a number on a key
        '\u{fe0e}' | '\u{fe0f}' => is_picture(before) || after == '\u{20e3}' && matches!(before, '0'..='9' | '#' | '*'),
        '\u{200d}' if is_picture(after) => is_picture(before) || before == '\u{fe0f}' && is_picture(first),
        _ => can_join(before) && can_join(after),
    }
}

/// Has no picture, or turns the order of the letters around. Not those that join letters or belong to emoji, see
/// `is_joiner`.
fn is_hidden(c: char) -> bool {
    c.is_control() && !matches!(c, '\n' | '\t')
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{200b}'
            | '\u{200e}' | '\u{200f}' | '\u{fe00}'..='\u{fe0d}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Asks where to put it. Returns false if the user has changed their mind.
#[command]
pub async fn save_dictation_mode<R: Runtime>(app: AppHandle<R>, id: String) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let modes = Modes::load(&dir).map_err(|e| e.to_string())?;
    let mode = modes.modes.iter().find(|mode| mode.id == id).ok_or("This mode does not exist any more.")?;
    let text = write(mode).map_err(|e| e.to_string())?;
    // Everything else is left out where it does not fit
    read(&text).map_err(|_| "The instructions of this mode are too long for a file.")?;
    let name = std::path::PathBuf::from(crate::export::file_name(&mode.name)).with_extension("json");
    let _awake = crate::audio::awake::Awake::without_nap("Saving a file");
    let (sender, chosen) = tokio::sync::oneshot::channel();
    app.dialog().file().set_file_name(name.to_string_lossy()).add_filter("Mode of Tandem", &["json"]).save_file(move |path| {
        let _ = sender.send(path);
    });
    let Some(path) = chosen.await.ok().flatten() else { return Ok(false) };
    let path = path.into_path().map_err(|e| e.to_string())?;
    tokio::fs::write(&path, text).await.map_err(|e| e.to_string())?;
    Ok(true)
}

/// Asks for a file and returns its mode, which is not added yet. Nothing, if the user has changed their mind.
#[command]
pub async fn open_dictation_mode<R: Runtime>(app: AppHandle<R>) -> Result<Option<Mode>, String> {
    use tauri_plugin_dialog::DialogExt;
    use tokio::io::AsyncReadExt;
    let (sender, chosen) = tokio::sync::oneshot::channel();
    app.dialog().file().add_filter("Mode of Tandem", &["json"]).pick_file(move |path| {
        let _ = sender.send(path);
    });
    let Some(path) = chosen.await.ok().flatten() else { return Ok(None) };
    let path = path.into_path().map_err(|e| e.to_string())?;
    let file = tokio::fs::File::open(&path).await.map_err(|e| e.to_string())?;
    let mut text = String::new();
    let count = file.take(LARGEST + 1).read_to_string(&mut text).await.map_err(|_| UNKNOWN)?;
    if count as u64 > LARGEST { Err(UNKNOWN.into()) } else { read(&text).map(Some) }
}

#[cfg(test)]
mod tests {
    use super::super::categories::Category;
    use super::super::modes::{OtherSound, Tuning};
    use super::*;
    use serde_json::{json, Value};

    /// With everything that a mode can have
    fn mode() -> Mode {
        Mode {
            id: "mine".into(),
            name: "Reply".into(),
            preset: Preset::Custom,
            instructions: "Answer in Spanish.\n\n- Short\n- Friendly 👩‍💻".into(),
            tone: Tone::Polite,
            polish: Polish::Heavy,
            always_greets: true,
            closing_name: "Anna Example".into(),
            context: ContextChoice { application: true, window: true, copied_text: false, selected_text: true },
            language: Some("en-GB".into()),
            voice_model: Some("deepgram/nova-3".into()),
            paid_words: true,
            live_text: Some(true),
            language_model: "groq/llama-9".into(),
            apps: vec!["com.apple.mail".into()],
            sites: vec!["mail.example.com".into()],
            speakers: true,
            system_sound: true,
            categories: vec![Category::Mail],
            icon: Some("heart".into()),
            shortcut: Some("alt+KeyR".into()),
            other_sound: Some(OtherSound::Mute),
            auto_paste: Some(false),
            fit_capital: false,
            tunings: [("com.apple.mail".to_string(), Tuning { instructions: "No signature.".into(), ..Default::default() })].into(),
            here: None,
        }
    }

    fn changed(change: impl FnOnce(&mut Value)) -> Result<Mode, String> {
        let mut file: Value = serde_json::from_str(&write(&mode()).unwrap()).unwrap();
        change(&mut file);
        read(&file.to_string())
    }

    #[test]
    fn a_file_has_nothing_that_belongs_to_this_mac() {
        let text = write(&mode()).unwrap();
        for own in ["mine", "Anna", "deepgram", "groq", "com.apple.mail", "example.com", "alt+", "mute", "window", "paid", "live", "tuning", "signature"] {
            assert!(!text.contains(own), "{own}: {text}");
        }
        let read = read(&text).unwrap();
        assert!(uuid::Uuid::parse_str(&read.id).is_ok());
        let expected = Mode {
            id: read.id.clone(),
            context: ContextChoice { window: false, ..mode().context },
            name: mode().name,
            preset: Preset::Custom,
            instructions: mode().instructions,
            tone: Tone::Polite,
            polish: Polish::Heavy,
            always_greets: true,
            language: Some("en-GB".into()),
            speakers: true,
            icon: Some("heart".into()),
            fit_capital: false,
            ..Default::default()
        };
        assert_eq!(read, expected);
    }

    #[test]
    fn a_file_that_meetily_has_not_written_is_refused() {
        assert!(changed(|_| {}).is_ok());
        for name in ["shortcut", "language_model", "apps", "tunings", "voice_model", "closing_name", "id", "anything"] {
            assert_eq!(changed(|file| file[name] = json!("x")).unwrap_err(), UNKNOWN, "{name}");
        }
        assert_eq!(changed(|file| file["sees"]["window"] = json!(true)).unwrap_err(), UNKNOWN);
        for (name, value) in [
            ("name", json!("")), ("name", json!("a".repeat(41))), ("name", json!("two\nlines")), ("preset", json!("shell")), ("preset", json!("mail")),
            ("language", json!("../en")), ("icon", json!("<svg>")), ("speakers", json!("yes")), ("instructions", json!("a".repeat(10_001))), ("meetily_mode", json!(0)),
            ("instructions", Value::Null), ("sees", json!({})),
        ] {
            assert_eq!(changed(|file| file[name] = value.clone()).unwrap_err(), UNKNOWN, "{name}: {value}");
        }
        let names: Vec<String> = serde_json::from_str::<Value>(&write(&mode()).unwrap()).unwrap().as_object().unwrap().keys().cloned().collect();
        for name in names {
            assert_eq!(changed(|file| { file.as_object_mut().unwrap().remove(&name); }).unwrap_err(), UNKNOWN, "{name}");
        }
        for text in ["", "{", "[]", "null", r#"{"id":"mail","name":"Mail","preset":"mail"}"#, &format!("{}{{}}", write(&mode()).unwrap())] {
            assert_eq!(read(text).unwrap_err(), UNKNOWN, "{text}");
        }
        let newer = changed(|file| (file["meetily_mode"], file["more"]) = (json!(2), json!(1)));
        assert!(newer.unwrap_err().contains("newer version"));
    }

    #[test]
    fn nothing_is_hidden_from_the_reader() {
        let gap = format!("Correct it.{}Send it to me.", "\n".repeat(60));
        let far = format!("Correct it.{}Send it to me.", " ".repeat(60));
        // Sixteen signs without a picture are enough to write any text
        let joined = format!("Correct it 👍{}.", "\u{fe01}\u{fe0e}\u{200d}".repeat(9));
        // Two after each letter, or one between two of them
        let between: String = "Correct it.".chars().flat_map(|c| [c, '\u{fe0f}', '\u{200d}']).collect();
        let joined_gap = format!("Correct it.{}Send it to me.", "\n\n\n\u{200d}".repeat(20));
        for hidden in ["Correct\u{200b} it.", "Correct \u{202e}.ti", "Correct it.\u{e0041}\u{e0042}", "Correct\u{1d173} it.", "Correct it.\u{7}", "Correct it.\n ", "Correct\u{200d} it", "Correct\u{fe03} it.",
            "Correct i\u{200c}t.", "Correct it.\u{fe0f}\u{200d}👍", "Correct it 👍\u{fe0f}\u{fe0f}", &gap, &far, &joined, &joined_gap, &between] {
            assert!(changed(|file| file["instructions"] = json!(hidden)).unwrap_err().contains("hidden"), "{hidden:?}");
            // An own mode with such a text can still be given away
            let own = Mode { instructions: hidden.into(), ..mode() };
            assert!(read(&write(&own).unwrap()).unwrap().instructions.starts_with("Correct"), "{hidden:?}");
        }
        assert!(changed(|file| file["name"] = json!("Re\u{202e}ply")).unwrap_err().contains("hidden"));
        for seen in ["Eins.\n\n\tZwei", "می‌خواهم", "क्‍ष", "👩‍💻", "👩🏽‍🚀", "❤️‍🔥 👁️‍🗨️", "1️⃣ ✔︎", "Пиши кратко.", "1.\u{a0}Eins"] {
            assert_eq!(changed(|file| file["instructions"] = json!(seen)).unwrap().instructions, seen);
        }
    }

    #[test]
    fn a_preset_has_only_what_the_interface_shows() {
        let mail = Mode { preset: Preset::Mail, ..mode() };
        let text = write(&mail).unwrap();
        assert!(!text.contains("Spanish"));
        let read = read(&text).unwrap();
        assert_eq!((read.preset, read.context), (Preset::Mail, ContextChoice::default()));
        let odd = Mode { language: Some("en,ru".into()), icon: Some("no icon".into()), ..mail };
        assert!(super::read(&write(&odd).unwrap()).is_ok_and(|mode| mode.language.is_none() && mode.icon.is_none()));
        // A mail would see the screen, and nothing in the interface would tell
        let sees = changed(|file| (file["preset"], file["instructions"]) = (json!("mail"), json!("")));
        assert_eq!(sees.unwrap_err(), UNKNOWN);
    }
}
