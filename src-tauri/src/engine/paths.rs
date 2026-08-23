use std::path::{Path, PathBuf};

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

/// Paths safe to pass to external processes (e.g. the NCNN sidecar).
///
/// On Windows, Tauri/Rust often resolve resources as `\\?\C:\...`. Sidecars that
/// join paths with C-style string concat treat the leading `\\` poorly, leaving a
/// relative `?\C:\...` that resolves against the process CWD and fails to open.
pub fn path_for_external(path: &Path) -> String {
    let simplified = dunce::simplified(path).to_string_lossy().into_owned();
    strip_windows_verbatim_prefix(&simplified)
}

fn strip_windows_verbatim_prefix(s: &str) -> String {
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else if let Some(rest) = s.strip_prefix("//?/") {
        rest.to_string()
    } else {
        s.to_string()
    }
}

pub fn ensure_parent(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create output directory: {e}"))?;
    }
    Ok(())
}
