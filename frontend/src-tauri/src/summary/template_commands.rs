use crate::summary::templates::{self, Template, TemplateInfo};
use tauri::Runtime;
use log::info;

/// Lists all available templates
///
/// Returns templates from both built-in (embedded) and custom (user data directory) sources.
/// Templates are automatically discovered - no code changes needed to add new templates.
///
/// # Returns
/// TemplateInfo with id, name, description and origin for each template
#[tauri::command]
pub async fn api_list_templates<R: Runtime>(
    _app: tauri::AppHandle<R>,
) -> Result<Vec<TemplateInfo>, String> {
    info!("api_list_templates called");

    let templates = templates::list_templates();

    info!("Found {} available templates", templates.len());

    Ok(templates)
}

/// A whole template, for the editor
#[tauri::command]
pub async fn get_summary_template(id: String) -> Result<Template, String> {
    templates::get_template(&id)
}

/// Writes a template of the user, see `templates::save_template`. Returns its ID.
#[tauri::command]
pub async fn save_summary_template(id: Option<String>, template: Template) -> Result<String, String> {
    let id = templates::save_template(id.as_deref(), &template)?;
    crate::recording_window::templates_changed();
    Ok(id)
}

/// Deletes a template of the user. If it was a changed built-in one, that comes back.
#[tauri::command]
pub async fn delete_summary_template(id: String) -> Result<(), String> {
    templates::delete_template(&id)?;
    crate::recording_window::templates_changed();
    Ok(())
}
