use tauri::Emitter;
use tauri::Manager;
use tauri_plugin_shell::process::CommandEvent;
use tauri_plugin_shell::ShellExt;

use super::gpu::PreferredGpu;
use super::onnx_cpu::run_onnx_cpu;
use super::paths::{ensure_parent, model_dir, path_for_external};
use super::resize::resize_file;
use super::types::{ResizeFilter, UpscaleProgress, UpscaleRequest};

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
    let output_str = path_for_external(&output);

    if request.force_cpu {
        emit(
            app,
            &request.input_path,
            "running",
            format!("AI upscale on CPU ({model_name}, {scale}×)…"),
        );
        return run_cpu_path(app, request, &models, &output, &output_str, true).await;
    }

    emit(
        app,
        &request.input_path,
        "running",
        format!("AI upscale ({model_name}, {scale}×)…"),
    );

    let input_str = path_for_external(&input);
    let models_str = path_for_external(&models);
    let gpu_id_str = preferred_gpu_id(app).map(|id| id.to_string());

    let sidecar = app
        .shell()
        .sidecar("realesrgan-ncnn-vulkan")
        .map_err(|e| {
            format!(
                "Could not find the upscaler sidecar ({e}). Run npm run setup:runtime first."
            )
        })?;

    let mut args = vec![
        "-i".into(),
        input_str.clone(),
        "-o".into(),
        output_str.clone(),
        "-m".into(),
        models_str.clone(),
        "-n".into(),
        model_name.to_string(),
        "-z".into(),
        "4".into(),
        "-s".into(),
        scale.clone(),
        "-t".into(),
        "0".into(),
        "-f".into(),
        "png".into(),
        "-v".into(),
    ];
    if let Some(id) = &gpu_id_str {
        args.push("-g".into());
        args.push(id.clone());
    }

    let (mut rx, _child) = sidecar
        .args(args)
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

    if status_code.unwrap_or(1) == 0 && output.is_file() {
        emit(
            app,
            &request.input_path,
            "done",
            format!("Saved {}", output.display()),
        );
        return Ok(output_str);
    }

    if !should_fallback_to_cpu(&stderr, &stdout) {
        return Err(map_upscale_error(&stderr, &stdout));
    }

    let _ = std::fs::remove_file(&output);
    let fallback_msg = if is_model_open_error(&stderr, &stdout) {
        "Model path issue — falling back to ONNX CPU (Real-ESRGAN)…"
    } else {
        "GPU unavailable — falling back to ONNX CPU (Real-ESRGAN)…"
    };
    emit(app, &request.input_path, "running", fallback_msg);
    run_cpu_path(app, request, &models, &output, &output_str, false).await
}

fn preferred_gpu_id(app: &tauri::AppHandle) -> Option<i32> {
    app.try_state::<PreferredGpu>()
        .and_then(|state| state.0.lock().ok().and_then(|g| *g))
}

async fn run_cpu_path(
    app: &tauri::AppHandle,
    request: &UpscaleRequest,
    models: &std::path::Path,
    output: &std::path::Path,
    output_str: &str,
    forced: bool,
) -> Result<String, String> {
    emit(
        app,
        &request.input_path,
        "running",
        if forced {
            "Forced CPU — ONNX Real-ESRGAN…"
        } else {
            "Running ONNX Real-ESRGAN on CPU…"
        },
    );

    let models_dir = models.to_path_buf();
    let req = request.clone();
    let onnx_result = tauri::async_runtime::spawn_blocking(move || run_onnx_cpu(&models_dir, &req))
        .await
        .map_err(|e| format!("ONNX CPU task failed: {e}"))?;

    match onnx_result {
        Ok(path) => {
            emit(
                app,
                &request.input_path,
                "done",
                format!("Saved {path} (ONNX CPU)"),
            );
            Ok(path)
        }
        Err(onnx_err) => {
            emit(
                app,
                &request.input_path,
                "running",
                format!("ONNX CPU failed ({onnx_err}) — falling back to Lanczos…"),
            );
            let input_path = request.input_path.clone();
            let output_path = output.to_path_buf();
            let scale = request.scale;
            tauri::async_runtime::spawn_blocking(move || {
                resize_file(
                    std::path::Path::new(&input_path),
                    &output_path,
                    scale,
                    ResizeFilter::Lanczos,
                )
            })
            .await
            .map_err(|e| format!("Lanczos fallback task failed: {e}"))??;

            emit(
                app,
                &request.input_path,
                "done",
                format!("Saved {} (Lanczos CPU)", output.display()),
            );
            Ok(output_str.to_string())
        }
    }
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

/// True when the NCNN/Vulkan path failed in a way that CPU AI may still succeed.
pub fn should_fallback_to_cpu(stderr: &str, stdout: &str) -> bool {
    is_gpu_error(stderr, stdout) || is_model_open_error(stderr, stdout)
}

pub fn is_gpu_error(stderr: &str, stdout: &str) -> bool {
    let combined = format!("{stderr}\n{stdout}").to_lowercase();
    // Match concrete init failures only — bare "vulkan"/"moltenvk" can appear in
    // healthy MoltenVK logs and would falsely mark GPU as unavailable.
    combined.contains("failed to create gpu")
        || combined.contains("invalid gpu device")
        || combined.contains("invalid gpu")
        || combined.contains("vkcreateinstance failed")
        || combined.contains("vkcreatedevice failed")
        || combined.contains("no vulkan")
        || combined.contains("cannot find a compatible vulkan")
        || combined.contains("errorkernel")
        || combined.contains("vk_error_incompatible_driver")
        || combined.contains("vk_error_initialization_failed")
}

fn is_model_open_error(stderr: &str, stdout: &str) -> bool {
    let combined = format!("{stderr}\n{stdout}").to_lowercase();
    // Windows `\\?\` path mangling and missing model packs both surface this way.
    combined.contains("failed to open")
        && (combined.contains(".param") || combined.contains(".bin") || combined.contains("models"))
}

fn map_upscale_error(stderr: &str, stdout: &str) -> String {
    let detail = [stderr.trim(), stdout.trim()]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("Upscaler exited without writing an output file.");
    format!("AI upscale failed: {detail}")
}
