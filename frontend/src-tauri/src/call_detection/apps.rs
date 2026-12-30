//! Which programs that use the microphone may be calls.

/// A program that the user knows, not the helper process that plays its sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallApp {
    /// Bundle identifier
    pub id: String,
    pub name: String,
    /// Records voice messages too: only two-way sound is a call.
    pub messenger: bool,
}

impl CallApp {
    /// Bundle identifier of the app itself, where another program of macOS handles its sound
    pub fn program_id(&self) -> &str {
        match self.id.as_str() {
            "com.apple.WebKit" => "com.apple.Safari",
            "com.apple.avconferenced" => "com.apple.FaceTime",
            id => id,
        }
    }
}

/// Bundle identifier, name, whether it is a messenger
const KNOWN: [(&str, &str, bool); 22] = [
    ("us.zoom.xos", "Zoom", false),
    ("com.microsoft.teams2", "Microsoft Teams", false),
    ("com.microsoft.teams", "Microsoft Teams", false),
    ("com.cisco.webexmeetingsapp", "Webex", false),
    ("com.tinyspeck.slackmacgap", "Slack", true),
    ("com.hnc.Discord", "Discord", true),
    ("com.tdesktop.Telegram", "Telegram", true),
    ("ru.keepcoder.Telegram", "Telegram", true),
    ("net.whatsapp.WhatsApp", "WhatsApp", true),
    ("com.skype.skype", "Skype", true),
    ("com.google.Chrome", "Google Chrome", false),
    ("ru.yandex.desktop.yandex-browser", "Yandex Browser", false),
    ("company.thebrowser.dia", "Dia", false),
    ("company.thebrowser.Browser", "Arc", false),
    ("com.microsoft.edgemac", "Microsoft Edge", false),
    ("com.brave.Browser", "Brave", false),
    ("com.operasoftware.Opera", "Opera", false),
    ("com.vivaldi.Vivaldi", "Vivaldi", false),
    ("org.mozilla.firefox", "Firefox", false),
    // The system processes that handle the sound of these apps
    ("com.apple.WebKit", "Safari", false),
    ("com.apple.avconferenced", "FaceTime", false),
    ("com.apple.FaceTime", "FaceTime", false),
];

/// Dictation, voice assistants, recorders and other note takers, Tandem included.
const NOT_CALLS: [&str; 18] = [
    "com.apple",
    "io.github.gaivoronsky.tandem",
    "com.meetily",
    "com.superduper.superwhisper",
    "com.goodsnooze",
    "com.electron.wispr-flow",
    "com.prakashjoshipax.VoiceInk",
    "com.openai",
    "com.anthropic",
    "com.raycast",
    "notion.id",
    "com.granola",
    "com.obsproject",
    "com.loom",
    "org.audacityteam",
    "com.ableton",
    "com.adobe",
    "com.rogueamoeba",
];

fn belongs_to(bundle: &str, id: &str) -> bool {
    bundle
        .get(..id.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(id) && matches!(bundle.as_bytes().get(id.len()), None | Some(b'.')))
}

/// "com.vendor.App.helper.Renderer" -> "com.vendor.App"
fn without_helper(bundle: &str) -> &str {
    bundle.to_ascii_lowercase().find(".helper").map_or(bundle, |end| &bundle[..end])
}

/// The name by which `identify` knows a process. `owner` is the program that it is a part of, if there is one. Its own name
/// is not enough: the parts of Dia have the same one as those of Arc, and every app that shows web pages records through
/// WebKit.
pub fn known_as(bundle: String, owner: Option<String>) -> String {
    match owner {
        // The list above has the service of Safari, and so has who chose "Never for Safari"
        Some(owner) if owner != "com.apple.Safari" => owner,
        _ => bundle,
    }
}

/// The app behind a process that uses the microphone. `name_of` names other apps by their bundle
/// identifier, and answers `None` for programs without a window, such as services.
pub fn identify(bundle: &str, name_of: impl Fn(&str) -> Option<String>) -> Option<CallApp> {
    if let Some((id, name, messenger)) = KNOWN.iter().find(|(id, ..)| belongs_to(bundle, id)) {
        // Every app that shows web pages records through WebKit; only Safari can hold a call.
        if *name == "Safari" {
            name_of("com.apple.Safari")?;
        }
        return Some(CallApp { id: id.to_string(), name: name.to_string(), messenger: *messenger });
    }
    if NOT_CALLS.iter().any(|id| belongs_to(bundle, id)) {
        return None;
    }
    let id = without_helper(bundle);
    Some(CallApp { id: id.to_string(), name: name_of(id)?, messenger: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(bundle: &str) -> Option<String> {
        identify(bundle, |id| (id == "ru.example.Meet").then(|| "Example Meet".to_string())).map(|app| app.name)
    }

    #[test]
    fn helpers_belong_to_their_app() {
        assert_eq!(name("com.google.Chrome.helper").as_deref(), Some("Google Chrome"));
        assert_eq!(name("company.thebrowser.browser.helper").as_deref(), Some("Arc"));
        assert_eq!(name("us.zoom.xos").as_deref(), Some("Zoom"));
        assert_eq!(name("ru.example.Meet.Helper.Renderer").as_deref(), Some("Example Meet"));
        assert_eq!(name("com.google.ChromeRemoteDesktop"), None);
    }

    #[test]
    fn a_part_of_an_app_is_known_by_the_app_and_not_by_its_own_name() {
        let part = |bundle: &str, owner: Option<&str>| name(&known_as(bundle.into(), owner.map(Into::into)));
        let of_arc = "company.thebrowser.browser.helper";
        assert_eq!(part(of_arc, Some("company.thebrowser.dia")).as_deref(), Some("Dia"));
        assert_eq!(part(of_arc, Some("company.thebrowser.Browser")).as_deref(), Some("Arc"));
        assert_eq!(part(of_arc, None).as_deref(), Some("Arc"));
        assert_eq!(part("com.apple.WebKit.GPU", Some("ru.example.Meet")).as_deref(), Some("Example Meet"));
        assert_eq!(part("com.apple.WebKit.GPU", Some("com.superduper.superwhisper")), None);
        // As before, also for who has chosen "Never for Safari"
        let safari = identify(&known_as("com.apple.WebKit.GPU".into(), Some("com.apple.Safari".into())), |_| Some("Safari".into())).unwrap();
        assert_eq!((safari.id.as_str(), safari.program_id()), ("com.apple.WebKit", "com.apple.Safari"));
        assert_eq!(part("us.zoom.xos", None).as_deref(), Some("Zoom"));
    }

    #[test]
    fn dictation_services_and_unknown_background_programs_are_not_calls() {
        for bundle in ["com.apple.CoreSpeech", "com.superduper.superwhisper", "com.meetily.tinyasr", "notion.id.helper", "org.daemon", ""] {
            assert_eq!(name(bundle), None, "{}", bundle);
        }
        // Also if macOS knows their names
        for bundle in ["io.github.gaivoronsky.tandem", "com.meetily.ai"] {
            assert_eq!(identify(bundle, |_| Some("Tandem".into())), None, "{bundle}");
        }
        // Safari is not running here, so another app records through WebKit.
        assert_eq!(name("com.apple.WebKit.GPU"), None);
        assert!(identify("com.apple.WebKit.GPU", |_| Some("Safari".into())).is_some());
    }

    #[test]
    fn a_meeting_has_the_icon_of_the_app_and_not_of_its_service() {
        let id = |bundle: &str| identify(bundle, |_| Some("Safari".into())).map(|app| app.program_id().to_string());
        assert_eq!(id("com.apple.WebKit.GPU").as_deref(), Some("com.apple.Safari"));
        assert_eq!(id("com.apple.avconferenced").as_deref(), Some("com.apple.FaceTime"));
        assert_eq!(id("com.google.Chrome.helper").as_deref(), Some("com.google.Chrome"));
    }
}
