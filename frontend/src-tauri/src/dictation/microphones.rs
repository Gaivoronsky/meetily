//! Which microphone listens, and which one helps out while a headset starts.

use super::settings::Settings;
use crate::audio::devices::{Connection, Microphone};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub name: String,
    /// It is the one of the system
    pub is_default: bool,
    pub is_built_in: bool,
    /// Its start takes seconds
    pub is_slow: bool,
    /// What it hears comes late, also when it runs
    pub is_far: bool,
    /// The microphone of the Mac, which can listen until a slow one is ready
    pub helper: Option<String>,
}

/// `wanted` is the microphone of the recording settings. If the Mac `is_closed`, its own microphone is off, and is only
/// chosen if there is no other. `None` if there is no microphone at all.
pub fn choose(there: &[Microphone], wanted: Option<&str>, of_system: Option<&str>, settings: &Settings, is_closed: bool) -> Option<Choice> {
    let find = |name: &str| there.iter().find(|microphone| microphone.name == name);
    let is_off = |microphone: &Microphone| is_closed && microphone.connection == Connection::BuiltIn;
    let names: Vec<String> = there.iter().filter(|microphone| !is_off(microphone)).map(|microphone| microphone.name.clone()).collect();
    // One that is off is replaced below, also if it is crossed out
    let that_hears = of_system.filter(|name| !find(name).is_some_and(is_off));
    let by_user = wanted.filter(|wanted| names.iter().any(|name| name == wanted)).or_else(|| settings.microphone(&names, that_hears).map(String::as_str));
    let instead = || {
        of_system.and_then(find).filter(|microphone| is_off(microphone))?;
        // A program that pretends to be a microphone hears nothing either, and a phone is taken only if the user wants it
        let is_usable = |other: &&Microphone| !is_off(other) && !matches!(other.connection, Connection::Virtual | Connection::Phone) && !settings.hides(&other.name);
        there.iter().find(is_usable).map(|other| other.name.as_str())
    };
    let (name, is_default) = match by_user.or_else(instead).or_else(|| settings.microphone(&names, of_system).map(String::as_str)) {
        Some(name) => (name, false),
        None => (of_system?, true),
    };
    let known = find(name);
    let is_far = known.is_some_and(|microphone| matches!(microphone.connection, Connection::Bluetooth | Connection::Phone));
    let is_slow = is_far && known.is_some_and(|microphone| !microphone.is_running);
    let helper = there.iter().find(|other| is_slow && other.connection == Connection::BuiltIn && !is_closed && !settings.hides(&other.name));
    Some(Choice {
        name: name.to_string(),
        is_default,
        is_built_in: known.is_some_and(|microphone| microphone.connection == Connection::BuiltIn),
        is_slow,
        is_far,
        helper: helper.map(|helper| helper.name.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn microphone(name: &str, connection: Connection) -> Microphone {
        Microphone { name: name.into(), connection, is_running: false }
    }

    fn there() -> Vec<Microphone> {
        vec![
            microphone("Phone", Connection::Phone),
            microphone("Loopback", Connection::Virtual),
            microphone("Mac", Connection::BuiltIn),
            microphone("Headset", Connection::Bluetooth),
            microphone("Camera", Connection::Other),
        ]
    }

    fn without(name: &str) -> Vec<Microphone> {
        there().into_iter().filter(|microphone| microphone.name != name).collect()
    }

    fn hiding(names: &[&str]) -> Settings {
        Settings { hidden_microphones: names.iter().map(|name| name.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn the_mac_listens_until_a_headset_is_ready() {
        let helper = |there: &[Microphone], settings: &Settings, is_closed| choose(there, None, Some("Headset"), settings, is_closed).unwrap().helper;
        let settings = Settings::default();
        let headset = choose(&there(), None, Some("Headset"), &settings, false).unwrap();
        assert_eq!((headset.name.as_str(), headset.is_default, headset.is_slow, headset.helper.as_deref()), ("Headset", true, true, Some("Mac")));
        assert_eq!(choose(&there(), Some("Phone"), None, &settings, false).unwrap().helper.as_deref(), Some("Mac"));
        // Also if it was chosen by hand, but not for a microphone that is ready at once
        assert_eq!(choose(&there(), Some("Headset"), Some("Mac"), &settings, false).unwrap().helper.as_deref(), Some("Mac"));
        assert_eq!(choose(&there(), Some("Camera"), Some("Headset"), &settings, false).unwrap().helper, None);
        // A closed Mac hears nothing, some have no microphone, and a crossed-out one is not used by itself
        assert_eq!(helper(&there(), &settings, true), None);
        assert_eq!(helper(&without("Mac"), &settings, false), None);
        assert_eq!(helper(&there(), &hiding(&["Mac"]), false), None);
        // In a call the headset listens already
        let mut in_call = there();
        in_call.iter_mut().for_each(|microphone| microphone.is_running = microphone.name == "Headset");
        assert_eq!(choose(&in_call, None, Some("Headset"), &settings, false).map(|choice| (choice.is_slow, choice.is_far, choice.helper)), Some((false, true, None)));
        assert!(!choose(&there(), Some("Camera"), None, &settings, false).unwrap().is_far);
    }

    #[test]
    fn a_closed_mac_listens_only_if_nothing_else_does() {
        let name = |there: &[Microphone], wanted, settings: &Settings| {
            let choice = choose(there, wanted, Some("Mac"), settings, true).unwrap();
            (choice.name, choice.is_default, choice.is_built_in)
        };
        let settings = Settings::default();
        assert_eq!(name(&there(), None, &settings), ("Headset".into(), false, false));
        assert_eq!(name(&there(), Some("Mac"), &settings), ("Headset".into(), false, false));
        assert_eq!(name(&there(), Some("Camera"), &settings), ("Camera".into(), false, false));
        assert_eq!(name(&there(), None, &hiding(&["Headset"])), ("Camera".into(), false, false));
        // Also if the one of the Mac is crossed out. Then the phone is better than nothing
        assert_eq!(name(&there(), None, &hiding(&["Mac"])), ("Headset".into(), false, false));
        assert_eq!(name(&there()[..3], None, &hiding(&["Mac"])), ("Phone".into(), false, false));
        let starred = Settings { starred_microphones: vec!["Mac".into(), "Camera".into()], ..Default::default() };
        assert_eq!(name(&there(), None, &starred), ("Camera".into(), false, false));
        // Only a phone and a program are left, and nobody has chosen them
        assert_eq!(name(&there()[..3], None, &settings), ("Mac".into(), true, true));
        assert_eq!(name(&there()[..3], Some("Phone"), &settings), ("Phone".into(), false, false));
        assert_eq!(choose(&there(), Some("Mac"), Some("Headset"), &settings, false).unwrap().name, "Mac");
        assert_eq!(choose(&there(), Some("Mac"), Some("Headset"), &settings, true).map(|choice| (choice.name, choice.is_default)), Some(("Headset".into(), true)));
        assert_eq!(choose(&[], None, None, &settings, false), None);
    }
}
