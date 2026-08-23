use std::path::PathBuf;

use tauri::path::BaseDirectory;
use tauri::Manager;

pub fn model_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(p) = app
        .path()
        .resolve("resources/models", BaseDirectory::Resource)
    {
        candidates.push(p);
    }
    if let Ok(p) = app.path().resolve("models", BaseDirectory::Resource) {
        candidates.push(p);
    }
    // Dev / cargo-run fallback (resource resolver can point at target/*/resources).
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/models"));

    for path in &candidates {
        if path.is_dir()
            && path.join("realesrgan-x4plus.bin").is_file()
            && path.join("realesrgan-x4plus.param").is_file()
        {
            return Ok(path.clone());
        }
    }

    let tried = candidates
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "Model directory missing (tried: {tried}). Run npm run setup:runtime first."
    ))
}

pub fn ensure_parent(path: &std::path::Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create output directory: {e}"))?;
    }
    Ok(())
}
