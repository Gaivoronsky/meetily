// Built-in AI summary engine module
// Provides local LLM inference via llama-helper sidecar

pub mod client;
pub mod commands;
pub mod model_manager;
pub mod models;
pub mod sidecar;

// Re-export commonly used types
pub use client::{generate_with_builtin, force_shutdown_sidecar};
pub use commands::ModelManagerState;
pub use sidecar::set_idle_timeout;
