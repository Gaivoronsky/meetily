//! What happens to dictated text: the modes, and which one belongs to a program or a site.

use super::categories::{self, Category};
use super::{prompt, store};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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

/// Letters that can be added for a place. As in the interface
const LONGEST_ADDITION: usize = 500;
/// Instead of a place in the history: an answer to an agent is nowhere, also when it is written again
pub const NOWHERE: &str = "";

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

/// What is different at one place of a mode. `None`: as in the mode. Not here is what would be another mode: the preset,
/// the models, and what the language model may see.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    pub tone: Option<Tone>,
    pub polish: Option<Polish>,
    pub language: Option<String>,
    pub auto_paste: Option<bool>,
    pub fit_capital: Option<bool>,
    /// Added to the task of the language model
    pub instructions: String,
}

impl Tuning {
    /// Without what the mode does not have, because another preset was chosen since
    fn of(&self, mode: &Mode) -> Self {
        let has_model = prompt::needs_model(mode);
        let has_tone = has_model && matches!(mode.preset, Preset::Message | Preset::Mail | Preset::Note);
        Self {
            tone: self.tone.filter(|_| has_tone),
            polish: self.polish.filter(|_| has_model && mode.preset == Preset::Message),
            instructions: if has_model { self.instructions.clone() } else { String::new() },
            ..self.clone()
        }
    }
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
    /// By place: one of `apps` or `sites`, or the ID of one of `categories`
    pub tunings: BTreeMap<String, Tuning>,
    /// What of them is in this mode already, see `Mode::at`. Never in the file
    #[serde(skip)]
    pub here: Option<Tuning>,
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
            tunings: BTreeMap::new(),
            here: None,
        }
    }
}

impl Mode {
    /// The mode as it is where a dictation began. Its most exact place counts, in the order of `Modes::choose`: a site that
    /// is not tuned is as the mode, also in a tuned browser.
    pub fn at(&self, app: Option<&str>, url: Option<&str>) -> Self {
        match find(std::slice::from_ref(self), app, url) {
            Some((_, place)) => self.tuned(&place),
            None => self.clone(),
        }
    }

    /// The same for a dictation of the history. `place`: see `Modes::place`
    pub fn again_at(&self, place: Option<&str>, app: Option<&str>) -> Self {
        match place {
            Some(NOWHERE) => self.clone(),
            Some(place) if self.has(place) => self.tuned(place),
            // The site of another mode still has its kind
            _ => self.at(app, place),
        }
    }

    fn has(&self, place: &str) -> bool {
        self.apps.iter().chain(&self.sites).any(|own| own == place) || self.categories.iter().any(|kind| kind.id() == place)
    }

    fn tuned(&self, place: &str) -> Self {
        let tuning = self.tunings.get(place).map(|tuning| tuning.of(self)).filter(|tuning| *tuning != Tuning::default());
        let Some(tuning) = tuning else { return self.clone() };
        // With light corrections the tone of the mode does not count, and the page does not show it
        let is_light = self.preset == Preset::Message && self.polish == Polish::Light;
        Self {
            tone: tuning.tone.unwrap_or(if is_light { Tone::Neutral } else { self.tone }),
            polish: tuning.polish.unwrap_or(self.polish),
            language: tuning.language.clone().or_else(|| self.language.clone()),
            auto_paste: tuning.auto_paste.or(self.auto_paste),
            fit_capital: tuning.fit_capital.unwrap_or(self.fit_capital),
            here: Some(tuning),
            ..self.clone()
        }
    }

    /// Only what the interface would write. A place that the mode does not have any more has no tuning.
    fn check_tunings(&mut self) {
        let mut tunings = std::mem::take(&mut self.tunings);
        tunings.retain(|place, tuning| self.has(place) && *tuning != Tuning::default());
        for Tuning { instructions, .. } in tunings.values_mut() {
            if let Some((end, _)) = instructions.char_indices().nth(LONGEST_ADDITION) {
                instructions.truncate(end);
            }
        }
        self.tunings = tunings;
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
        let mut modes: Self = store::load(&data_dir.join(FILE))?.unwrap_or_default();
        modes.modes.iter_mut().for_each(Mode::check_tunings);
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
        find(&self.modes, app, url).map_or_else(|| self.active(), |(mode, _)| mode)
    }

    /// The most exact place of all modes, as it is in their lists. So it says no more than the user has written there.
    pub fn place(&self, app: Option<&str>, url: Option<&str>) -> Option<String> {
        find(&self.modes, app, url).map(|(_, place)| place)
    }
}

/// The most exact place that one of these modes has
fn find<'a>(modes: &'a [Mode], app: Option<&str>, url: Option<&str>) -> Option<(&'a Mode, String)> {
    let host = url.and_then(host);
    let by_site = host.as_deref().and_then(|host| {
        let sites = modes.iter().flat_map(|mode| mode.sites.iter().map(move |site| (mode, site)));
        sites.filter(|(_, site)| belongs_to(host, site)).max_by_key(|(_, site)| site.len()).map(|(mode, site)| (mode, site.clone()))
    });
    let by_app = || app.and_then(|app| Some((modes.iter().find(|mode| mode.apps.iter().any(|own| own == app))?, app.to_string())));
    let by_kind = |kind: Option<Category>| kind.and_then(|kind| Some((modes.iter().find(|mode| mode.categories.contains(&kind))?, kind.id())));
    by_site.or_else(by_app).or_else(|| by_kind(url.and_then(categories::of_site))).or_else(|| by_kind(app.and_then(categories::of_app)))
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

    /// Each place adds its own name
    fn tuned(places: &[&str]) -> BTreeMap<String, Tuning> {
        places.iter().map(|place| (place.to_string(), Tuning { instructions: place.to_string(), ..Default::default() })).collect()
    }

    const SLACK: Option<&str> = Some("com.tinyspeck.slackmacgap");
    const CHROME: Option<&str> = Some("com.google.Chrome");

    fn everywhere() -> Mode {
        let texts = |texts: &[&str]| texts.iter().map(|text| text.to_string()).collect();
        Mode {
            id: "everywhere".into(),
            preset: Preset::Message,
            apps: texts(&["com.google.Chrome", "com.apple.mail"]),
            sites: texts(&["google.com", "mail.google.com", "example.com"]),
            categories: vec![Category::Mail, Category::Messages, Category::Browser],
            tunings: tuned(&["com.google.Chrome", "google.com", "mail.google.com", "mail", "messages", "browser"]),
            ..Default::default()
        }
    }

    #[test]
    fn a_mode_is_tuned_at_its_most_exact_place() {
        let mode = everywhere();
        let modes = Modes { active: "everywhere".into(), modes: vec![mode.clone()] };
        for (app, url, place, is_tuned) in [
            (CHROME, Some("https://mail.google.com/mail/u/0"), Some("mail.google.com"), true),
            (CHROME, Some("https://www.google.com/search"), Some("google.com"), true),
            // The tuning of the browser does not count for a site of the mode
            (CHROME, Some("https://example.com/a"), Some("example.com"), false),
            (CHROME, Some("https://web.telegram.org/a/"), Some("com.google.Chrome"), true),
            (Some("com.apple.Safari"), Some("https://web.telegram.org/a/"), Some("messages"), true),
            (Some("com.apple.Safari"), Some("https://example.org"), Some("browser"), true),
            (SLACK, None, Some("messages"), true),
            (Some("com.apple.mail"), None, Some("com.apple.mail"), false),
            (Some("com.apple.TextEdit"), None, None, false),
            (None, None, None, false),
        ] {
            assert_eq!(modes.place(app, url).as_deref(), place, "{app:?} {url:?}");
            let here = mode.at(app, url).here.map(|here| here.instructions);
            assert_eq!(here.as_deref(), place.filter(|_| is_tuned), "{app:?} {url:?}");
            assert_eq!(modes.choose(app, url).id, "everywhere");
            // The place is all that is known of it later
            assert_eq!(mode.again_at(place, app), mode.at(app, url), "{app:?} {url:?}");
        }
        // Taken by hand in a program of another mode, it is as usual, or as its own kind says
        let by_hand = Mode { apps: Vec::new(), ..mode };
        assert_eq!(by_hand.at(Some("com.apple.mail"), None).here.unwrap().instructions, "mail");
        assert_eq!(by_hand.at(Some("com.apple.Terminal"), None), by_hand);
    }

    #[test]
    fn everything_that_can_differ_does_and_nothing_else() {
        let mode = Mode { categories: vec![Category::Messages], language: Some("de".into()), auto_paste: Some(true), voice_model: Some("deepgram/nova-3".into()), ..everywhere() };
        let at = |mode: &Mode, tuning: Tuning| Mode { tunings: [("messages".to_string(), tuning)].into(), ..mode.clone() }.at(SLACK, None);
        let one = |tuning: Tuning| {
            let tuned = at(&mode, tuning.clone());
            assert_eq!(tuned.here, Some(tuning));
            Mode { tunings: mode.tunings.clone(), here: None, ..tuned }
        };
        let none = Tuning::default();
        assert_eq!(one(Tuning { tone: Some(Tone::Formal), ..none.clone() }), Mode { tone: Tone::Formal, ..mode.clone() });
        assert_eq!(one(Tuning { polish: Some(Polish::Light), ..none.clone() }), Mode { polish: Polish::Light, ..mode.clone() });
        assert_eq!(one(Tuning { language: Some("en-GB".into()), ..none.clone() }), Mode { language: Some("en-GB".into()), ..mode.clone() });
        assert_eq!(one(Tuning { auto_paste: Some(false), ..none.clone() }), Mode { auto_paste: Some(false), ..mode.clone() });
        assert_eq!(one(Tuning { fit_capital: Some(false), ..none.clone() }), Mode { fit_capital: false, ..mode.clone() });
        assert_eq!(one(Tuning { instructions: "Short.".into(), ..none.clone() }), mode);
        assert_eq!(at(&mode, none.clone()).here, None);
        // With light corrections the mode shows the own tone of the speaker, and that is what the place takes over
        let light = Mode { polish: Polish::Light, tone: Tone::Formal, ..mode.clone() };
        let standard = Tuning { polish: Some(Polish::Standard), ..none.clone() };
        assert_eq!(at(&light, standard.clone()).tone, Tone::Neutral);
        assert_eq!(at(&light, Tuning { tone: Some(Tone::Casual), ..standard }).tone, Tone::Casual);

        // What the preset does not have does not count, and alone it is no tuning
        let words = Tuning { tone: Some(Tone::Formal), polish: Some(Polish::Heavy), instructions: "Short.".into(), ..none };
        let kept = |preset, speakers| at(&Mode { preset, speakers, ..mode.clone() }, words.clone()).here.map(|here| (here.tone.is_some(), here.polish.is_some(), !here.instructions.is_empty()));
        assert_eq!(kept(Preset::Message, false), Some((true, true, true)));
        for preset in [Preset::Mail, Preset::Note] {
            assert_eq!(kept(preset, false), Some((true, false, true)));
        }
        for preset in [Preset::Super, Preset::Custom] {
            assert_eq!(kept(preset, false), Some((false, false, true)));
        }
        assert_eq!((kept(Preset::VoiceToText, false), kept(Preset::Message, true)), (None, None));
    }

    #[test]
    fn a_dictation_of_the_history_is_tuned_as_when_it_began() {
        let mode = everywhere();
        let again = |mode: &Mode, place, app| mode.again_at(place, app).here.map(|here| here.instructions);
        // Only the place knows the site
        assert_eq!(again(&mode, Some("mail.google.com"), CHROME).as_deref(), Some("mail.google.com"));
        assert_eq!(again(&mode, Some("messages"), Some("com.apple.Safari")).as_deref(), Some("messages"));
        assert_eq!(again(&mode, Some("example.com"), CHROME), None);
        // It belonged to another mode, or there is none in an older dictation
        assert_eq!(again(&mode, Some("web.telegram.org"), Some("com.apple.Safari")).as_deref(), Some("messages"));
        assert_eq!(again(&mode, None, SLACK).as_deref(), Some("messages"));
        // A file, and an answer to an agent in a program of the mode
        assert_eq!((again(&mode, None, None), again(&mode, Some(NOWHERE), SLACK)), (None, None));
    }

    #[test]
    fn only_a_tuning_that_can_be_used_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let long = "я".repeat(LONGEST_ADDITION);
        let mut mode = everywhere();
        mode.tunings.insert("google.com".into(), Tuning { instructions: long.clone(), tone: Some(Tone::Polite), ..Default::default() });
        let expected = Modes { active: "everywhere".into(), modes: vec![mode.clone()] };
        for place in ["com.apple.Notes", "example.org", "code"] {
            mode.tunings.insert(place.into(), Tuning { fit_capital: Some(false), ..Default::default() });
        }
        mode.tunings.insert("example.com".into(), Tuning::default());
        mode.tunings.get_mut("google.com").unwrap().instructions.push_str("more");
        // What is used at a place is not written
        let mode = Mode { here: Some(Tuning::default()), ..mode };
        Modes { modes: vec![mode], ..expected.clone() }.save(dir.path()).unwrap();
        assert!(!std::fs::read_to_string(dir.path().join(FILE)).unwrap().contains("\"here\""));
        assert_eq!(Modes::load(dir.path()).unwrap(), expected);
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
        assert!(!mode.paid_words && !mode.context.window && mode.live_text.is_none() && mode.tunings.is_empty());
        // An older version leaves out what it does not know, and a tuning can have more in it later
        let newer = r#"{"id":"mail","apps":["a"],"tunings":{"a":{"tone":"formal","more":1}},"more":{}}"#;
        let mode: Mode = serde_json::from_str(newer).unwrap();
        assert_eq!(mode.tunings["a"], Tuning { tone: Some(Tone::Formal), ..Default::default() });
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
