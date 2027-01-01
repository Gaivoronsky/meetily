use super::defaults;
use super::types::Template;
use serde::Serialize;
use std::path::{Path, PathBuf};
use log::{debug, info, warn};
use once_cell::sync::Lazy;
use std::sync::RwLock;

// Global storage for the bundled templates directory path
static BUNDLED_TEMPLATES_DIR: Lazy<RwLock<Option<PathBuf>>> = Lazy::new(|| RwLock::new(None));

/// Template metadata for UI display
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TemplateInfo {
    /// Template identifier (e.g., "daily_standup", "standard_meeting")
    pub id: String,

    /// Display name for the template
    pub name: String,

    /// Brief description of the template's purpose
    pub description: String,

    /// There is a file in the folder of the user
    pub is_own: bool,

    /// Tandem brings it. If it is an own one too, the file of the user counts
    pub is_built_in: bool,
}

/// Set the bundled templates directory path (called once at app startup)
pub fn set_bundled_templates_dir(path: PathBuf) {
    info!("Bundled templates directory set to: {:?}", path);
    if let Ok(mut dir) = BUNDLED_TEMPLATES_DIR.write() {
        *dir = Some(path);
    }
}

/// Get the user's custom templates directory path
///
/// Returns the platform-specific application data directory for custom templates:
/// - macOS: ~/Library/Application Support/Meetily/templates/
/// - Windows: %APPDATA%\Meetily\templates\
/// - Linux: ~/.local/share/Meetily/templates/, or in $XDG_DATA_HOME
fn get_custom_templates_dir() -> Option<PathBuf> {
    // Tests must not depend on the templates of whoever runs them
    if cfg!(test) {
        return None;
    }
    let mut path = dirs::data_dir()?;
    path.push("Meetily");
    path.push("templates");
    Some(path)
}

/// The file of a template in a folder. Not every ID is one: it must not lead out of the folder.
fn file_of(dir: &Path, template_id: &str) -> Option<PathBuf> {
    // Elsewhere a file that somebody has written can be called "1:1"
    let forbidden: &[char] = if cfg!(windows) { &['/', '\\', ':', '\0'] } else { &['/', '\0'] };
    let is_name = !template_id.is_empty() && !template_id.starts_with('.') && !template_id.contains(forbidden);
    is_name.then(|| dir.join(format!("{}.json", template_id)))
}

/// Load a template from the bundled resources directory
///
/// # Arguments
/// * `template_id` - Template identifier (without .json extension)
///
/// # Returns
/// The template JSON content if found, None otherwise
fn load_bundled_template(template_id: &str) -> Option<String> {
    let bundled_dir = BUNDLED_TEMPLATES_DIR.read().ok()?.clone()?;
    let template_path = file_of(&bundled_dir, template_id)?;

    debug!("Checking for bundled template at: {:?}", template_path);

    match std::fs::read_to_string(&template_path) {
        Ok(content) => {
            info!("Loaded bundled template '{}' from {:?}", template_id, template_path);
            Some(content)
        }
        Err(e) => {
            debug!("No bundled template '{}' found: {}", template_id, e);
            None
        }
    }
}

/// Load a template from the user's custom templates directory
///
/// # Arguments
/// * `custom_dir` - Folder with the templates of the user
/// * `template_id` - Template identifier (without .json extension)
///
/// # Returns
/// The template JSON content if found, None otherwise
fn load_custom_template(custom_dir: &Path, template_id: &str) -> Option<String> {
    let template_path = file_of(custom_dir, template_id)?;

    debug!("Checking for custom template at: {:?}", template_path);

    match std::fs::read_to_string(&template_path) {
        Ok(content) => {
            info!("Loaded custom template '{}' from {:?}", template_id, template_path);
            Some(content)
        }
        Err(e) => {
            debug!("No custom template '{}' found: {}", template_id, e);
            None
        }
    }
}

/// There are Tasks now, so Tandem does not bring this one any more. The user can have a file with this ID.
const GONE: &str = "action_items";

/// The template that is used for this ID: whoever has chosen the one that is gone gets short notes.
pub fn id_now(template_id: &str) -> &str {
    find_id_now(get_custom_templates_dir().as_deref(), template_id)
}

fn find_id_now<'a>(custom_dir: Option<&Path>, template_id: &'a str) -> &'a str {
    let is_own = || custom_dir.and_then(|dir| file_of(dir, template_id)).is_some_and(|file| file.exists());
    if template_id == GONE && !is_own() { "standard_meeting" } else { template_id }
}

/// Load and parse a template by identifier
///
/// This function implements a fallback strategy:
/// 1. Check user's custom templates directory
/// 2. Check bundled resources directory (app templates)
/// 3. Fall back to built-in embedded templates
/// 4. Return error if not found in any location
///
/// # Arguments
/// * `template_id` - Template identifier (e.g., "daily_standup", "standard_meeting")
///
/// # Returns
/// Parsed and validated Template struct
pub fn get_template(template_id: &str) -> Result<Template, String> {
    find_template(get_custom_templates_dir().as_deref(), template_id)
}

fn find_template(custom_dir: Option<&Path>, template_id: &str) -> Result<Template, String> {
    info!("Loading template: {}", template_id);
    let template_id = find_id_now(custom_dir, template_id);

    // Try custom template first, then bundled, then built-in
    let own = custom_dir.and_then(|dir| load_custom_template(dir, template_id));
    let is_own = own.is_some();
    let json_content = if let Some(custom_content) = own {
        debug!("Using custom template for '{}'", template_id);
        custom_content
    } else if let Some(bundled_content) = load_bundled_template(template_id) {
        debug!("Using bundled template for '{}'", template_id);
        bundled_content
    } else if let Some(builtin_content) = defaults::get_builtin_template(template_id) {
        debug!("Using built-in template for '{}'", template_id);
        builtin_content.to_string()
    } else {
        return Err(format!(
            "Template '{}' not found. Available templates: {}",
            template_id,
            find_template_ids(custom_dir).join(", ")
        ));
    };

    // Parse and validate
    Ok(Template { is_own, ..validate_and_parse_template(&json_content)? })
}

/// Validate and parse template JSON
///
/// # Arguments
/// * `json_content` - Raw JSON string
///
/// # Returns
/// Parsed and validated Template struct
pub fn validate_and_parse_template(json_content: &str) -> Result<Template, String> {
    let template: Template = serde_json::from_str(json_content)
        .map_err(|e| format!("Failed to parse template JSON: {}", e))?;

    template.validate()?;

    Ok(template)
}

/// Names of the template files in a folder, without .json
fn ids_in(dir: &Path) -> Vec<String> {
    if !dir.exists() {
        return Vec::new();
    }
    match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .flatten()
            .filter_map(|entry| Some(entry.file_name().to_str()?.strip_suffix(".json")?.to_string()))
            // A file that is being written begins with a point
            .filter(|id| file_of(dir, id).is_some())
            .collect(),
        Err(e) => {
            warn!("Failed to read a templates directory: {}", e);
            Vec::new()
        }
    }
}

/// IDs of the templates that Tandem brings
fn built_in_ids() -> Vec<String> {
    let mut ids: Vec<String> = defaults::list_builtin_template_ids().into_iter().map(str::to_string).collect();
    let bundled_dir = BUNDLED_TEMPLATES_DIR.read().ok().and_then(|dir| dir.clone());
    ids.extend(bundled_dir.map(|dir| ids_in(&dir)).unwrap_or_default());
    ids.sort();
    ids.dedup();
    ids
}

/// List all available template identifiers
///
/// Returns a combined list of:
/// - Built-in template IDs
/// - Bundled template IDs (from app resources)
/// - Custom template IDs (from user's data directory)
pub fn list_template_ids() -> Vec<String> {
    find_template_ids(get_custom_templates_dir().as_deref())
}

fn find_template_ids(custom_dir: Option<&Path>) -> Vec<String> {
    let mut ids = built_in_ids();
    ids.extend(custom_dir.map(ids_in).unwrap_or_default());
    ids.sort();
    ids.dedup();
    ids
}

/// List all available templates with their metadata
pub fn list_templates() -> Vec<TemplateInfo> {
    find_templates(get_custom_templates_dir().as_deref())
}

fn find_templates(custom_dir: Option<&Path>) -> Vec<TemplateInfo> {
    let mut templates = Vec::new();
    let (own, built_in) = (custom_dir.map(ids_in).unwrap_or_default(), built_in_ids());

    for id in find_template_ids(custom_dir) {
        match find_template(custom_dir, &id) {
            Ok(template) => templates.push(TemplateInfo {
                is_own: own.contains(&id),
                is_built_in: built_in.contains(&id),
                id,
                name: template.name,
                description: template.description,
            }),
            Err(e) => {
                warn!("Failed to load template '{}': {}", id, e);
            }
        }
    }

    templates
}

/// Writes a template of the user. Without an ID it is a new one, and its file gets a name like the template.
/// With the ID of a built-in one it is used instead of that. Returns the ID.
pub fn save_template(template_id: Option<&str>, template: &Template) -> Result<String, String> {
    save_in(&get_custom_templates_dir().ok_or(NO_FOLDER)?, template_id, template)
}

/// Deletes the file of the user. A built-in template with the same ID counts again.
pub fn delete_template(template_id: &str) -> Result<(), String> {
    delete_in(&get_custom_templates_dir().ok_or(NO_FOLDER)?, template_id)
}

const NO_FOLDER: &str = "There is no folder for own templates";

fn save_in(dir: &Path, template_id: Option<&str>, template: &Template) -> Result<String, String> {
    template.validate()?;
    let id = template_id.map_or_else(|| free_id(dir, &template.name), str::to_string);
    let file = file_of(dir, &id).ok_or("This is not the name of a template")?;
    let json = serde_json::to_string_pretty(template).map_err(|e| e.to_string())?;
    // A file that is written only in part would hide the template
    let unfinished = dir.join(format!(".{}.tmp", id));
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&unfinished, json))
        .and_then(|()| std::fs::rename(&unfinished, file))
        .map_err(|e| format!("The template was not saved: {}", e))?;
    Ok(id)
}

fn delete_in(dir: &Path, template_id: &str) -> Result<(), String> {
    let file = file_of(dir, template_id).ok_or("This is not the name of a template")?;
    std::fs::remove_file(file).map_err(|e| format!("The template was not deleted: {}", e))
}

/// A name that one can recognize: the filter of the meetings still shows it after the template is deleted.
fn free_id(dir: &Path, name: &str) -> String {
    const LONGEST: usize = 40;
    let letters: String = name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let words = letters.split_whitespace().collect::<Vec<_>>().join("_");
    let short: String = words.chars().take(LONGEST).collect();
    let wanted = if short.is_empty() { "template".to_string() } else { short };
    // Many file systems do not tell capital letters
    let taken: Vec<String> = find_template_ids(Some(dir)).iter().map(|id| id.to_lowercase()).collect();
    (1..)
        .map(|number| if number == 1 { wanted.clone() } else { format!("{}_{}", wanted, number) })
        .find(|id| !taken.contains(id))
        .unwrap_or(wanted)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The files that come with the app, with their IDs
    pub fn brought() -> Vec<(String, Template)> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("templates");
        let mut ids = ids_in(&dir);
        ids.sort();
        let read = |id: String| {
            let template = validate_and_parse_template(&std::fs::read_to_string(dir.join(format!("{id}.json"))).unwrap()).unwrap_or_else(|e| panic!("{id}: {e}"));
            (id, template)
        };
        ids.into_iter().map(read).collect()
    }

    #[test]
    fn test_get_builtin_template() {
        let template = get_template("daily_standup");
        assert!(template.is_ok());

        let template = template.unwrap();
        assert_eq!(template.name, "Standup");
        assert!(!template.sections.is_empty());
    }

    #[test]
    fn test_get_nonexistent_template() {
        let result = get_template("nonexistent_template");
        assert!(result.is_err());
    }

    #[test]
    fn test_list_template_ids() {
        let ids = list_template_ids();
        assert!(ids.contains(&"daily_standup".to_string()));
        assert!(ids.contains(&"standard_meeting".to_string()));
    }

    #[test]
    fn test_validate_invalid_json() {
        let result = validate_and_parse_template("invalid json");
        assert!(result.is_err());
    }

    fn template(name: &str, instruction: &str) -> Template {
        Template { name: name.into(), description: String::new(), instruction: Some(instruction.into()), sections: Vec::new(), keep_empty_sections: false, is_own: false }
    }

    #[test]
    fn own_templates_are_saved_changed_and_deleted() {
        let data = tempfile::tempdir().unwrap();
        // The folder does not exist until something is in it
        let dir = data.path().join("Meetily/templates");
        let own = || -> Vec<(String, String)> {
            find_templates(Some(&dir)).into_iter().filter(|template| template.is_own).map(|template| (template.id, template.name)).collect()
        };
        assert!(own().is_empty());
        let id = save_in(&dir, None, &template("Письмо клиенту!", "Write an e-mail")).unwrap();
        assert_eq!(id, "письмо_клиенту");
        assert_eq!(save_in(&dir, None, &template("Письмо: клиенту", "Another")).unwrap(), "письмо_клиенту_2");
        assert_eq!(save_in(&dir, None, &template("???", "x")).unwrap(), "template");
        assert_eq!(save_in(&dir, Some(&id), &template("Mail", "Write a letter")).unwrap(), id);
        assert_eq!(find_template(Some(&dir), &id).unwrap().instruction.as_deref(), Some("Write a letter"));
        assert_eq!(own().len(), 3);
        delete_in(&dir, &id).unwrap();
        assert!(delete_in(&dir, &id).is_err());
        assert_eq!(own().len(), 2);
        assert!(save_in(&dir, None, &template("Empty", " ")).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "nothing unfinished stays");
    }

    #[test]
    fn a_built_in_template_can_be_changed_and_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let standup = || find_templates(Some(dir.path())).into_iter().find(|template| template.id == "daily_standup").unwrap();
        assert!(standup().is_built_in && !standup().is_own);
        // A new one does not take its place by accident
        assert_eq!(save_in(dir.path(), None, &template("Daily standup", "x")).unwrap(), "daily_standup_2");
        save_in(dir.path(), Some("daily_standup"), &template("Our standup", "x")).unwrap();
        assert!(standup().is_built_in && standup().is_own && standup().name == "Our standup");
        // The model may put the times elsewhere then
        let is_own = |id: &str| find_template(Some(dir.path()), id).unwrap().is_own;
        assert!(is_own("daily_standup") && !is_own("standard_meeting"));
        delete_in(dir.path(), "daily_standup").unwrap();
        assert_eq!(standup().name, "Standup");
    }

    #[test]
    fn files_written_by_hand_are_used_and_broken_ones_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("Our Sales.json", r#"{"name": "Sales", "description": "By hand", "sections": [{"title": "Budget", "instruction": "How much", "format": "string"}]}"#);
        write("broken.json", "{");
        write(".unfinished.json", "{}");
        write("notes.txt", "");
        let own: Vec<_> = find_templates(Some(dir.path())).into_iter().filter(|template| template.is_own).map(|template| template.id).collect();
        assert_eq!(own, ["Our Sales"]);
        assert_eq!(find_template(Some(dir.path()), "Our Sales").unwrap().sections[0].title, "Budget");
    }

    #[cfg(not(windows))]
    #[test]
    fn a_file_written_by_hand_can_be_called_one_to_one() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("1:1.json"), r#"{"name": "1:1", "instruction": "What we agreed"}"#).unwrap();
        assert!(find_templates(Some(dir.path())).iter().any(|template| template.id == "1:1" && template.is_own));
        assert_eq!(find_template(Some(dir.path()), "1:1").unwrap().name, "1:1");
    }

    #[test]
    fn an_id_does_not_lead_out_of_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let only_on_windows: &[&str] = if cfg!(windows) { &["a\\b", "C:x"] } else { &[] };
        for id in ["", ".", "..", "../x", "a/b", ".hidden"].iter().chain(only_on_windows) {
            assert!(save_in(dir.path(), Some(id), &template("x", "x")).is_err(), "{id}");
            assert!(delete_in(dir.path(), id).is_err(), "{id}");
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn every_template_that_tandem_brings_is_valid_and_has_no_table() {
        let names: Vec<_> = brought().into_iter().map(|(id, template)| {
            assert!(!template.description.is_empty() && !serde_json::to_string(&template).unwrap().contains('|'), "{id}");
            (id, template.name)
        }).collect();
        let expected = [
            ("daily_standup", "Standup"), ("detailed_notes", "Detailed notes"), ("follow_up_email", "Follow-up e-mail"), ("project_sync", "Project status"),
            ("psychatric_session", "Therapy session (SOAP)"), ("retrospective", "Retrospective"), ("sales_marketing_client_call", "Client call"), ("standard_meeting", "Short notes"),
        ];
        assert_eq!(names, expected.map(|(id, name)| (id.to_string(), name.to_string())));
    }

    #[test]
    fn whoever_has_chosen_the_list_of_tasks_gets_short_notes_or_their_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let name = || find_template(Some(dir.path()), "action_items").unwrap().name;
        assert_eq!((name().as_str(), id_now("action_items"), id_now("retrospective")), ("Short notes", "standard_meeting", "retrospective"));
        assert!(!find_template_ids(Some(dir.path())).contains(&"action_items".to_string()));
        save_in(dir.path(), Some("action_items"), &template("Our tasks", "x")).unwrap();
        assert_eq!((name().as_str(), find_id_now(Some(dir.path()), "action_items")), ("Our tasks", "action_items"));
    }
}
