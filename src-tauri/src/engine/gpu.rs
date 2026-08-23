use std::path::PathBuf;
use std::process::Command;

use serde::Serialize;
use tauri::Manager;

use super::paths::model_dir;
use super::sidecar::is_gpu_error;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuStatus {
    pub available: bool,
    pub device_name: Option<String>,
    pub message: String,
}

/// Probe the NCNN sidecar with a tiny image to see if Vulkan/Metal GPU init works.
pub async fn probe_gpu(app: &tauri::AppHandle) -> GpuStatus {
    let models = match model_dir(app) {
        Ok(p) => p,
        Err(e) => {
            return GpuStatus {
                available: false,
                device_name: None,
                message: e,
            };
        }
    };

    let sidecar = match resolve_sidecar_path(app) {
        Ok(p) => p,
        Err(e) => {
            return GpuStatus {
                available: false,
                device_name: None,
                message: e,
            };
        }
    };

    let tmp_dir = std::env::temp_dir();
    let pid = std::process::id();
    let input = tmp_dir.join(format!("upscaler-gpu-probe-{pid}.png"));
    let output = tmp_dir.join(format!("upscaler-gpu-probe-{pid}-out.png"));

    if let Err(e) = write_probe_png(&input) {
        return GpuStatus {
            available: false,
            device_name: None,
            message: e,
        };
    }

    let models_owned = models;
    let sidecar_owned = sidecar;
    let input_owned = input.clone();
    let output_owned = output.clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        Command::new(&sidecar_owned)
            .args([
                "-i",
                input_owned.to_str().unwrap_or_default(),
                "-o",
                output_owned.to_str().unwrap_or_default(),
                "-m",
                models_owned.to_str().unwrap_or_default(),
                "-n",
                "realesrgan-x4plus",
                "-z",
                "4",
                "-s",
                "2",
                "-t",
                "32",
                "-f",
                "png",
                "-v",
            ])
            .output()
    })
    .await;

    let output_result = match result {
        Ok(Ok(o)) => o,
        Ok(Err(e)) => {
            cleanup(&input, &output);
            return GpuStatus {
                available: false,
                device_name: None,
                message: format!("Could not start GPU probe: {e}"),
            };
        }
        Err(e) => {
            cleanup(&input, &output);
            return GpuStatus {
                available: false,
                device_name: None,
                message: format!("GPU probe task failed: {e}"),
            };
        }
    };

    let stderr = String::from_utf8_lossy(&output_result.stderr);
    let stdout = String::from_utf8_lossy(&output_result.stdout);
    let combined = format!("{stderr}\n{stdout}");
    let device_name = parse_gpu_device_name(&combined);
    let wrote_output = output.is_file();
    let exit_ok = output_result.status.success();
    let gpu_failed = is_gpu_error(&stderr, &stdout);

    cleanup(&input, &output);

    if let Some(name) = device_name.clone() {
        if !gpu_failed {
            return GpuStatus {
                available: true,
                device_name: Some(name.clone()),
                message: format!("GPU ready ({name})"),
            };
        }
    }

    if (exit_ok || wrote_output) && !gpu_failed {
        return GpuStatus {
            available: true,
            device_name: device_name.clone(),
            message: device_name
                .map(|n| format!("GPU ready ({n})"))
                .unwrap_or_else(|| "GPU ready".into()),
        };
    }

    if gpu_failed {
        return GpuStatus {
            available: false,
            device_name: None,
            message: "No Vulkan/Metal GPU detected".into(),
        };
    }

    let detail = combined
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("unknown error");
    GpuStatus {
        available: false,
        device_name: None,
        message: format!("GPU probe failed (status {}): {detail}", output_result.status),
    }
}

fn resolve_sidecar_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("realesrgan-ncnn-vulkan"));
            #[cfg(windows)]
            candidates.push(dir.join("realesrgan-ncnn-vulkan.exe"));
        }
    }

    // Dev: next to the cargo target binary / binaries folder.
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join(sidecar_triple_name()),
    );

    // Resource-adjacent fallback.
    if let Ok(res) = app.path().resource_dir() {
        candidates.push(res.join("realesrgan-ncnn-vulkan"));
        if let Ok(parent) = res.join("..").canonicalize() {
            candidates.push(parent.join("realesrgan-ncnn-vulkan"));
        }
    }

    for path in &candidates {
        if path.is_file() {
            return Ok(path.clone());
        }
    }

    let tried = candidates
        .iter()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "Sidecar missing (tried: {tried}). Run npm run setup:runtime."
    ))
}

fn sidecar_triple_name() -> String {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "realesrgan-ncnn-vulkan-aarch64-apple-darwin".into()
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "realesrgan-ncnn-vulkan-x86_64-apple-darwin".into()
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "realesrgan-ncnn-vulkan-x86_64-pc-windows-msvc.exe".into()
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "realesrgan-ncnn-vulkan-x86_64-unknown-linux-gnu".into()
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
    )))]
    {
        "realesrgan-ncnn-vulkan".into()
    }
}

fn write_probe_png(path: &std::path::Path) -> Result<(), String> {
    let img = image::RgbImage::from_pixel(32, 32, image::Rgb([90, 120, 160]));
    img.save_with_format(path, image::ImageFormat::Png)
        .map_err(|e| format!("Could not write GPU probe image: {e}"))
}

fn cleanup(input: &std::path::Path, output: &std::path::Path) {
    let _ = std::fs::remove_file(input);
    let _ = std::fs::remove_file(output);
}

/// Parse lines like `[0 Apple M2 Pro]  queueC=...`
fn parse_gpu_device_name(log: &str) -> Option<String> {
    for line in log.lines() {
        let lower = line.to_lowercase();
        if !(lower.contains("queuec=") || lower.contains("fp16-p/s")) {
            continue;
        }
        let Some(start) = line.find('[') else {
            continue;
        };
        let Some(end) = line[start..].find(']') else {
            continue;
        };
        let inner = line[start + 1..start + end].trim();
        let name = inner
            .split_once(|c: char| c.is_whitespace())
            .map(|(_, rest)| rest.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(inner);
        if !name.is_empty() && !name.eq_ignore_ascii_case("cpu") {
            return Some(name.to_string());
        }
    }
    None
}
