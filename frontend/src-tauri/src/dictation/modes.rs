//! What happens to dictated text: the modes, and which one belongs to a program or a site.

use super::categories::{self, Category};
use super::store;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

const FILE: &str = "dictation-modes.json";
/// The settings and the shortcut change the same file
static CHANGING: Mutex<()> = Mutex::new(());

/// Instead of a model of Claude Code: the one that writes the summaries. It can be a local one.
pub const SUMMARY_MODEL: &str = "summary";

/// Two languages of a mode that are only another spelling. The voice models do not tell them apart.
pub const BRITISH: &str = "en-GB";
pub const TRADITIONAL: &str = "zh-Hant";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// Only the transcription, without a language model
    VoiceToText,
    Message,
    Mail,
    Note,
    /// Fits the text to what is on the screen
    Super,
    Custom,
}

/// How a message, a mail or a note sounds
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Casual,
    Relaxed,
    #[default]
    Neutral,
    Polite,
    Formal,
}

/// How much of a message may be changed
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Polish {
    Light,
    #[default]
    Standard,
    Heavy,
}

/// What the language model may see besides the text
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextChoice {
    pub application: bool,
    /// With the application also what stands around the cursor in its window: other fields, names and the text after it
    pub window: bool,
    pub copied_text: bool,
    pub selected_text: bool,
}

impl ContextChoice {
    pub fn any(self) -> bool {
        self.application || self.copied_text || self.selected_text
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OtherSound {
    Keep,
    /// Music and videos, as with the pause key. Calls and games go on.
    Pause,
    /// As from behind a door
    Muffle,
    Lower,
    Mute,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mode {
    pub id: String,
    pub name: String,
    pub preset: Preset,
    pub instructions: String,
    /// Only of messages, mails and notes
    pub tone: Tone,
    /// Only of messages
    pub polish: Polish,
    /// Only of mails: a greeting and a closing also if they were not said
    pub always_greets: bool,
    /// Stands below such a closing, if it is not empty
    pub closing_name: String,
    pub context: ContextChoice,
    /// `None`: the language of the transcription settings
    pub language: Option<String>,
    /// One of `cloud::MODELS`, or a model on this computer: "localWhisper/small". `None`: the one of the transcription
    /// settings
    pub voice_model: Option<String>,
    /// Send the vocabulary also to a company that charges extra for it
    pub paid_words: bool,
    /// The words in the window while the user speaks. `None`: as in the settings of the window
    pub live_text: Option<bool>,
    /// A model of Claude Code, `SUMMARY_MODEL`, or a provider of the summary settings and its model: "ollama/gemma3:4b"
    pub language_model: String,
    /// Bundle identifiers
    pub apps: Vec<String>,
    /// Hosts, for example "mail.google.com"
    pub sites: Vec<String>,
    /// Tell apart who speaks. The text is a transcript then, without a language model.
    pub speakers: bool,
    /// Also write down what the computer plays
    pub system_sound: bool,
    /// Kinds of programs and sites
    pub categories: Vec<Category>,
    /// Name of a picture. `None`: the one of the preset
    pub icon: Option<String>,
    pub shortcut: Option<String>,
    /// `None`: as in the settings
    pub other_sound: Option<OtherSound>,
    pub auto_paste: Option<bool>,
    /// Fit the first letter to the text before the cursor
    pub fit_capital: bool,
}

impl Default for Mode {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            preset: Preset::VoiceToText,
            instructions: String::new(),
            tone: Tone::default(),
            polish: Polish::default(),
            always_greets: false,
            closing_name: String::new(),
            context: ContextChoice::default(),
            language: None,
            voice_model: None,
            paid_words: false,
            live_text: None,
            language_model: "haiku".to_string(),
            apps: Vec::new(),
            sites: Vec::new(),
            speakers: false,
            system_sound: false,
            categories: Vec::new(),
            icon: None,
            shortcut: None,
            other_sound: None,
            auto_paste: None,
            fit_capital: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Modes {
    /// The mode for programs without their own one
    pub active: String,
    pub modes: Vec<Mode>,
}

impl Default for Modes {
    fn default() -> Self {
        let mode = Mode { id: "default".into(), name: "Voice to text".into(), ..Default::default() };
        Self { active: mode.id.clone(), modes: vec![mode] }
    }
}

impl Modes {
    pub fn load(data_dir: &Path) -> anyhow::Result<Self> {
        let modes: Self = store::load(&data_dir.join(FILE))?.unwrap_or_default();
        Ok(if modes.modes.is_empty() { Self::default() } else { modes })
    }

    pub fn save(&self, data_dir: &Path) -> anyhow::Result<()> {
        let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
        self.write(data_dir)
    }

    /// Changes only this in the file, which may be newer than what the caller knows. A damaged file stays as it is.
    pub fn activate(data_dir: &Path, id: &str) -> anyhow::Result<()> {
        let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
        let mut modes = Self::load(data_dir)?;
        modes.active = id.to_string();
        modes.write(data_dir)
    }

    fn write(&self, data_dir: &Path) -> anyhow::Result<()> {
        store::save(&data_dir.join(FILE), self)
    }

    pub fn active(&self) -> &Mode {
        self.modes.iter().find(|mode| mode.id == self.active).unwrap_or(&self.modes[0])
    }

    /// A site is more exact than its browser, a name is more exact than a kind, and all of them are more exact than
    /// the active mode.
    pub fn choose(&self, app: Option<&str>, url: Option<&str>) -> &Mode {
        let host = url.and_then(host);
        let by_site = host.as_deref().and_then(|host| {
            let sites = self.modes.iter().flat_map(|mode| mode.sites.iter().map(move |site| (mode, site)));
            sites.filter(|(_, site)| belongs_to(host, site)).max_by_key(|(_, site)| site.len()).map(|(mode, _)| mode)
        });
        by_site
            .or_else(|| self.modes.iter().find(|mode| app.is_some_and(|app| mode.apps.iter().any(|own| own == app))))
            .or_else(|| self.of_kind(url.and_then(categories::of_site)))
            .or_else(|| self.of_kind(app.and_then(categories::of_app)))
            .unwrap_or_else(|| self.active())
    }
}

impl Modes {
    fn of_kind(&self, category: Option<Category>) -> Option<&Mode> {
        category.and_then(|category| self.modes.iter().find(|mode| mode.categories.contains(&category)))
    }
}

pub fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?.split(':').next()?.to_lowercase();
    (!host.is_empty()).then(|| host.trim_start_matches("www.").to_string())
}

/// The site itself and what is below it, but not "notexample.com" for "example.com"
fn belongs_to(host: &str, site: &str) -> bool {
    self::host(site).is_some_and(|site| host == site || host.ends_with(&format!(".{site}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modes() -> Modes {
        let mode = |id: &str, apps: &[&str], sites: &[&str]| Mode {
            id: id.into(),
            apps: apps.iter().map(|app| app.to_string()).collect(),
            sites: sites.iter().map(|site| site.to_string()).collect(),
            ..Default::default()
        };
        Modes {
            active: "default".into(),
            modes: vec![
                mode("default", &[], &[]),
                mode("mail", &["com.apple.mail"], &["https://mail.google.com/"]),
                mode("search", &[], &["google.com"]),
                mode("browser", &["com.google.Chrome"], &[]),
            ],
        }
    }

    #[test]
    fn the_most_exact_mode_is_chosen() {
        let modes = modes();
        let chosen = |app, url| modes.choose(app, url).id.as_str();
        assert_eq!(chosen(Some("com.apple.mail"), None), "mail");
        assert_eq!(chosen(Some("com.apple.TextEdit"), None), "default");
        assert_eq!(chosen(None, None), "default");
        let chrome = Some("com.google.Chrome");
        assert_eq!(chosen(chrome, Some("https://mail.google.com/mail/u/0/#inbox")), "mail");
        assert_eq!(chosen(chrome, Some("https://www.google.com/search?q=mail.google.com")), "search");
        assert_eq!(chosen(chrome, Some("https://notgoogle.com")), "browser");
        assert_eq!(chosen(chrome, Some("https://google.com@example.com/")), "browser");
        // Kinds come after names
        let mut modes = modes.clone();
        modes.modes.push(Mode { id: "kinds".into(), categories: vec![Category::Mail, Category::Messages, Category::Browser], ..Default::default() });
        let chosen = |app, url| modes.choose(app, url).id.as_str();
        assert_eq!(chosen(Some("com.apple.mail"), None), "mail");
        assert_eq!(chosen(Some("com.tinyspeck.slackmacgap"), None), "kinds");
        assert_eq!(chosen(Some("com.apple.Safari"), Some("https://web.telegram.org/a/")), "kinds");
        assert_eq!(chosen(Some("com.apple.Safari"), Some("https://example.com")), "kinds");
        // Not everything at iCloud is mail
        assert_eq!(chosen(None, Some("https://www.icloud.com/mail/")), "kinds");
        assert_eq!(chosen(None, Some("https://www.icloud.com/notes/")), "default");
        assert_eq!(chosen(Some("com.figma.Desktop"), None), "default");
    }

    #[test]
    fn a_missing_active_mode_is_replaced() {
        assert_eq!(Modes { active: "gone".into(), ..modes() }.active().id, "default");
    }

    #[test]
    fn modes_of_older_versions_are_read() {
        let old = r#"{"id":"mail","name":"Mail","preset":"mail","tone":"polite","language":"en"}"#;
        let mode: Mode = serde_json::from_str(old).unwrap();
        assert_eq!((mode.preset, mode.tone, mode.language.as_deref()), (Preset::Mail, Tone::Polite, Some("en")));
        assert!(!mode.always_greets && mode.closing_name.is_empty());
        assert!(!mode.paid_words && !mode.context.window && mode.live_text.is_none());
    }

    #[test]
    fn modes_are_kept_and_a_damaged_file_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Modes::load(dir.path()).unwrap(), Modes::default());
        modes().save(dir.path()).unwrap();
        assert_eq!(Modes::load(dir.path()).unwrap(), modes());
        Modes::activate(dir.path(), "mail").unwrap();
        assert_eq!(Modes::load(dir.path()).unwrap(), Modes { active: "mail".into(), ..modes() });
        std::fs::write(dir.path().join(FILE), "{").unwrap();
        assert!(Modes::load(dir.path()).is_err() && Modes::activate(dir.path(), "mail").is_err());
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), b"{");
    }
}
