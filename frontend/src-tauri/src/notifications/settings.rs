//! Whether the user wants the notifications. The file is older than Tandem, and the original app and every other Tandem on
//! this computer use it too.

use super::Event;
use crate::settings_files;
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    notification_preferences: Preferences,
    /// What Tandem does not use any more, such as a consent. See `complete`
    #[serde(flatten)]
    others: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    show_recording_started: bool,
    show_recording_stopped: bool,
    /// As above: kinds of notifications that nothing sends
    #[serde(flatten)]
    others: Map<String, Value>,
}

fn path() -> Result<PathBuf> {
    let mut path = dirs::config_dir().ok_or_else(|| anyhow!("There is no folder for settings"))?;
    path.push("meetily");
    path.push("notifications.json");
    Ok(path)
}

impl Settings {
    /// Off if nothing is saved.
    pub fn load() -> Result<Self> {
        settings_files::load(&path()?)
    }

    pub(super) fn wants(&self, event: Event) -> bool {
        match event {
            Event::Started => self.notification_preferences.show_recording_started,
            Event::Ended => self.notification_preferences.show_recording_stopped,
        }
    }

    /// The user has one switch for both.
    pub fn is_on(&self) -> bool {
        self.wants(Event::Started) && self.wants(Event::Ended)
    }

    /// The first versions of the original app cannot read a file without all of these fields. They get their former defaults.
    fn complete(&mut self) {
        add_missing(&mut self.others, json!({
            "recording_notifications": true, "time_based_reminders": true, "meeting_reminders": true, "respect_do_not_disturb": true,
            "notification_sound": true, "system_permission_granted": false, "consent_given": false, "manual_dnd_mode": false
        }));
        add_missing(&mut self.notification_preferences.others, json!({
            "show_recording_paused": true, "show_recording_resumed": true, "show_transcription_complete": true,
            "show_meeting_reminders": true, "show_system_errors": true, "meeting_reminder_minutes": [15, 5]
        }));
    }
}

fn add_missing(fields: &mut Map<String, Value>, defaults: Value) {
    let Value::Object(defaults) = defaults else { return };
    for (name, value) in defaults {
        fields.entry(name).or_insert(value);
    }
}

pub fn switch(is_on: bool) -> Result<()> {
    switch_in(&path()?, is_on)
}

fn switch_in(path: &Path, is_on: bool) -> Result<()> {
    let mut settings: Settings = settings_files::load(path)?;
    settings.notification_preferences.show_recording_started = is_on;
    settings.notification_preferences.show_recording_stopped = is_on;
    settings.complete();
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    settings_files::save(path, &settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the versions before have written it
    fn old_file(is_on: bool) -> Value {
        json!({
            "recording_notifications": true, "time_based_reminders": true, "meeting_reminders": true, "respect_do_not_disturb": true,
            "notification_sound": true, "system_permission_granted": true, "consent_given": true, "manual_dnd_mode": false,
            "notification_preferences": {
                "show_recording_started": is_on, "show_recording_stopped": is_on, "show_recording_paused": true, "show_recording_resumed": true,
                "show_transcription_complete": true, "show_meeting_reminders": true, "show_system_errors": true, "meeting_reminder_minutes": [15, 5]
            }
        })
    }

    #[test]
    fn an_old_file_keeps_its_switch_and_everything_else() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notifications.json");
        let read = || serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap();
        for is_on in [true, false] {
            std::fs::write(&path, old_file(is_on).to_string()).unwrap();
            assert_eq!(settings_files::load::<Settings>(&path).unwrap().is_on(), is_on);
            assert_eq!(read(), old_file(is_on), "reading changes nothing");
            switch_in(&path, !is_on).unwrap();
            assert_eq!(settings_files::load::<Settings>(&path).unwrap().is_on(), !is_on);
            assert_eq!(read(), old_file(!is_on));
        }
    }

    #[test]
    fn a_new_file_has_all_the_former_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notifications.json");
        let read = || serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap();
        // As in a file that was never changed: nobody has agreed to anything
        let mut new = old_file(true);
        new["system_permission_granted"] = json!(false);
        new["consent_given"] = json!(false);
        switch_in(&path, true).unwrap();
        assert_eq!(read(), new);
        // A damaged one is put aside
        std::fs::write(&path, "{ damaged").unwrap();
        switch_in(&path, true).unwrap();
        assert_eq!(read(), new);
        // What is there stays
        std::fs::write(&path, r#"{ "manual_dnd_mode": true, "notification_preferences": { "meeting_reminder_minutes": [1] } }"#).unwrap();
        switch_in(&path, true).unwrap();
        new["manual_dnd_mode"] = json!(true);
        new["notification_preferences"]["meeting_reminder_minutes"] = json!([1]);
        assert_eq!(read(), new);
    }

    #[test]
    fn nothing_is_shown_before_the_user_wants_it() {
        let dir = tempfile::tempdir().unwrap();
        // The folder is not there at first
        let path = dir.path().join("meetily/notifications.json");
        let load = || settings_files::load::<Settings>(&path).unwrap();
        assert!(!load().wants(Event::Started) && !load().wants(Event::Ended));
        switch_in(&path, true).unwrap();
        assert!(load().is_on());
        // Written by hand, or cut down by another version
        std::fs::write(&path, r#"{ "notification_preferences": { "show_recording_stopped": true } }"#).unwrap();
        assert!(!load().wants(Event::Started) && load().wants(Event::Ended) && !load().is_on());
        std::fs::write(&path, "{}").unwrap();
        assert!(!load().wants(Event::Ended) && path.exists());
    }
}
