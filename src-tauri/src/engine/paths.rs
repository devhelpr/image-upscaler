use std::path::PathBuf;

use tauri::path::BaseDirectory;
use tauri::Manager;

pub fn model_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let path = app
        .path()
        .resolve("resources/models", BaseDirectory::Resource)
        .map_err(|e| format!("Could not resolve model directory: {e}"))?;
    if !path.is_dir() {
        return Err(format!(
            "Model directory missing at {}. Run npm run setup:runtime first.",
            path.display()
        ));
    }
    Ok(path)
}

pub fn ensure_parent(path: &std::path::Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create output directory: {e}"))?;
    }
    Ok(())
}
