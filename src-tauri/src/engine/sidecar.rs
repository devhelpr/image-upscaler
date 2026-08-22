use tauri::Emitter;
use tauri_plugin_shell::process::CommandEvent;
use tauri_plugin_shell::ShellExt;

use super::paths::{ensure_parent, model_dir};
use super::types::{UpscaleProgress, UpscaleRequest};

pub async fn run_ai_upscale(
    app: &tauri::AppHandle,
    request: &UpscaleRequest,
) -> Result<String, String> {
    let input = std::path::PathBuf::from(&request.input_path);
    if !input.is_file() {
        return Err(format!("Input file not found: {}", request.input_path));
    }

    let output = request.output_path();
    ensure_parent(&output)?;
    let models = model_dir(app)?;
    let model_name = request.ai_model_name();
    let scale = request.scale.to_string();
    let input_str = input.to_string_lossy().to_string();
    let output_str = output.to_string_lossy().to_string();
    let models_str = models.to_string_lossy().to_string();

    emit(
        app,
        &request.input_path,
        "running",
        format!("AI upscale ({model_name}, {scale}×)…"),
    );

    let sidecar = app
        .shell()
        .sidecar("realesrgan-ncnn-vulkan")
        .map_err(|e| {
            format!(
                "Could not find the upscaler sidecar ({e}). Run npm run setup:runtime first."
            )
        })?;

    let (mut rx, _child) = sidecar
        .args([
            "-i",
            &input_str,
            "-o",
            &output_str,
            "-m",
            &models_str,
            "-n",
            model_name,
            "-z",
            "4",
            "-s",
            &scale,
            "-t",
            "0",
            "-f",
            "png",
            "-v",
        ])
        .spawn()
        .map_err(|e| format!("Failed to start upscaler: {e}"))?;

    let mut stderr = String::new();
    let mut stdout = String::new();
    let mut status_code: Option<i32> = None;

    while let Some(event) = rx.recv().await {
        match event {
            CommandEvent::Stdout(line) => {
                let text = String::from_utf8_lossy(&line).trim().to_string();
                if !text.is_empty() {
                    stdout.push_str(&text);
                    stdout.push('\n');
                    emit(app, &request.input_path, "running", text);
                }
            }
            CommandEvent::Stderr(line) => {
                let text = String::from_utf8_lossy(&line);
                stderr.push_str(&text);
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    emit(app, &request.input_path, "running", trimmed.to_string());
                }
            }
            CommandEvent::Terminated(status) => {
                status_code = status.code;
            }
            CommandEvent::Error(err) => {
                return Err(format!("Upscaler process error: {err}"));
            }
            _ => {}
        }
    }

    if status_code.unwrap_or(1) != 0 || !output.is_file() {
        return Err(map_gpu_error(&stderr, &stdout));
    }

    emit(
        app,
        &request.input_path,
        "done",
        format!("Saved {}", output.display()),
    );
    Ok(output_str)
}

fn emit(app: &tauri::AppHandle, input_path: &str, status: &str, message: impl Into<String>) {
    let _ = app.emit(
        "upscale-progress",
        UpscaleProgress {
            input_path: input_path.to_string(),
            status: status.to_string(),
            message: message.into(),
        },
    );
}

fn map_gpu_error(stderr: &str, stdout: &str) -> String {
    let combined = format!("{stderr}\n{stdout}").to_lowercase();
    if combined.contains("vulkan")
        || combined.contains("vkcreate")
        || combined.contains("failed to create gpu")
        || combined.contains("no vulkan")
        || combined.contains("moltenvk")
    {
        return "No Vulkan/Metal GPU found, or the graphics driver is outdated. Update your GPU drivers and try again.".into();
    }
    let detail = [stderr.trim(), stdout.trim()]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("Upscaler exited without writing an output file.");
    format!("AI upscale failed: {detail}")
}
