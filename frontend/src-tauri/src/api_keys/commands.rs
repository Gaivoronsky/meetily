use super::Status;
use crate::state::AppState;
use tauri::{command, State};

/// Where the keys are, and why they are not known. `again`: the user wants another question of macOS.
#[command]
pub async fn check_api_keys(state: State<'_, AppState>, again: bool) -> Result<Status, String> {
    Ok(super::status(state.db_manager.pool(), again).await)
}
