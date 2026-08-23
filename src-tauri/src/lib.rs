mod engine;

use engine::gpu::{probe_gpu, GpuStatus, PreferredGpu};
use engine::paths::ensure_parent;
use engine::resize::resize_file;
use engine::sidecar::run_ai_upscale;
use engine::types::{UpscaleMode, UpscaleRequest};
use tauri::Emitter;

#[tauri::command]
async fn upscale_image(
    app: tauri::AppHandle,
    request: UpscaleRequest,
) -> Result<String, String> {
    request.validate()?;
    let output = request.output_path();
    ensure_parent(&output)?;

    let result = match request.mode {
        UpscaleMode::Standard => {
            let _ = app.emit(
                "upscale-progress",
                engine::types::UpscaleProgress {
                    input_path: request.input_path.clone(),
                    status: "running".into(),
                    message: format!(
                        "Standard resize ({:?}, {}×)…",
                        request.resize_filter, request.scale
                    ),
                },
            );
            tauri::async_runtime::spawn_blocking({
                let input = request.input_path.clone();
                let output = output.clone();
                let scale = request.scale;
                let filter = request.resize_filter;
                move || resize_file(std::path::Path::new(&input), &output, scale, filter)
            })
            .await
            .map_err(|e| format!("Resize task failed: {e}"))??;
            let _ = app.emit(
                "upscale-progress",
                engine::types::UpscaleProgress {
                    input_path: request.input_path.clone(),
                    status: "done".into(),
                    message: format!("Saved {}", output.display()),
                },
            );
            output.to_string_lossy().to_string()
        }
        UpscaleMode::Photo | UpscaleMode::Anime => run_ai_upscale(&app, &request).await?,
    };

    Ok(result)
}

#[tauri::command]
async fn check_gpu_support(app: tauri::AppHandle) -> Result<GpuStatus, String> {
    Ok(probe_gpu(&app).await)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .manage(PreferredGpu::default())
        .invoke_handler(tauri::generate_handler![upscale_image, check_gpu_support])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
