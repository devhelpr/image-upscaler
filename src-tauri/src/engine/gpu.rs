use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

use serde::Serialize;
use tauri::Manager;

use super::paths::{model_dir, path_for_external};

/// Preferred Vulkan device chosen during the startup probe (dual-GPU laptops).
#[derive(Default)]
pub struct PreferredGpu(pub Mutex<Option<i32>>);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuStatus {
    pub available: bool,
    pub device_name: Option<String>,
    pub device_index: Option<i32>,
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
                device_index: None,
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
                device_index: None,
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
            device_index: None,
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
                &path_for_external(&input_owned),
                "-o",
                &path_for_external(&output_owned),
                "-m",
                &path_for_external(&models_owned),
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
                device_index: None,
                message: format!("Could not start GPU probe: {e}"),
            };
        }
        Err(e) => {
            cleanup(&input, &output);
            return GpuStatus {
                available: false,
                device_name: None,
                device_index: None,
                message: format!("GPU probe task failed: {e}"),
            };
        }
    };

    let stderr = String::from_utf8_lossy(&output_result.stderr);
    let stdout = String::from_utf8_lossy(&output_result.stdout);
    let combined = format!("{stderr}\n{stdout}");
    let selected = select_gpu_device(&combined);
    let wrote_output = output.is_file();
    let exit_ok = output_result.status.success();
    let gpu_failed = is_hard_gpu_init_failure(&combined);

    cleanup(&input, &output);

    let device_index = selected.as_ref().map(|(idx, _)| *idx);
    let device_name = selected.as_ref().map(|(_, name)| name.clone());

    if let Some(state) = app.try_state::<PreferredGpu>() {
        if let Ok(mut slot) = state.0.lock() {
            *slot = device_index;
        }
    }

    if let Some((idx, name)) = &selected {
        if !gpu_failed {
            return GpuStatus {
                available: true,
                device_name: Some(name.clone()),
                device_index: Some(*idx),
                message: format!("GPU ready ({name})"),
            };
        }
    }

    if (exit_ok || wrote_output) && !gpu_failed {
        return GpuStatus {
            available: true,
            device_name: device_name.clone(),
            device_index,
            message: device_name
                .map(|n| format!("GPU ready ({n})"))
                .unwrap_or_else(|| "GPU ready".into()),
        };
    }

    if gpu_failed {
        return GpuStatus {
            available: false,
            device_name: None,
            device_index: None,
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
        device_index: None,
        message: format!("GPU probe failed (status {}): {detail}", output_result.status),
    }
}

fn is_hard_gpu_init_failure(log: &str) -> bool {
    let combined = log.to_lowercase();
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
            return Ok(dunce::simplified(path).to_path_buf());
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

#[derive(Debug, Clone)]
struct GpuDevice {
    index: i32,
    name: String,
}

/// Parse lines like `[0 Apple M2 Pro]  queueC=...` and prefer a discrete GPU
/// over an integrated one on dual-GPU Windows laptops.
pub fn select_gpu_device(log: &str) -> Option<(i32, String)> {
    let mut devices: Vec<GpuDevice> = Vec::new();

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
        let (index_str, name_part) = match inner.split_once(|c: char| c.is_whitespace()) {
            Some((idx, rest)) => (idx, rest.trim()),
            None => continue,
        };
        let Ok(index) = index_str.parse::<i32>() else {
            continue;
        };
        if name_part.is_empty() || name_part.eq_ignore_ascii_case("cpu") {
            continue;
        }
        if devices.iter().any(|d| d.index == index) {
            continue;
        }
        devices.push(GpuDevice {
            index,
            name: name_part.to_string(),
        });
    }

    if devices.is_empty() {
        return None;
    }

    devices.sort_by_key(|d| (gpu_preference_rank(&d.name), d.index));
    let best = devices.into_iter().next()?;
    Some((best.index, best.name))
}

fn gpu_preference_rank(name: &str) -> i32 {
    let lower = name.to_lowercase();
    // Prefer discrete / high-performance adapters over iGPUs.
    if lower.contains("nvidia")
        || lower.contains("geforce")
        || lower.contains("quadro")
        || lower.contains("rtx ")
        || lower.contains("gtx ")
    {
        return 0;
    }
    if lower.contains("radeon") || lower.contains("amd") {
        return 1;
    }
    if lower.contains("arc") {
        return 2;
    }
    if lower.contains("intel") || lower.contains("iris") || lower.contains("uhd") {
        return 10;
    }
    5
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::paths::path_for_external;
    use std::path::PathBuf;

    #[test]
    fn prefers_nvidia_over_intel() {
        let log = r#"
[0 Intel(R) Iris(R) Xe Graphics]  queueC=0[1]  queueG=0[1]  queueT=0[1]
[0 Intel(R) Iris(R) Xe Graphics]  fp16-p/s/a=1/1/1  int8-p/s/a=1/1/1
[1 NVIDIA GeForce GTX 1650 with Max-Q Design]  queueC=2[8]  queueG=0[16]  queueT=1[2]
[1 NVIDIA GeForce GTX 1650 with Max-Q Design]  fp16-p/s/a=1/1/1  int8-p/s/a=1/1/1
"#;
        let (idx, name) = select_gpu_device(log).expect("device");
        assert_eq!(idx, 1);
        assert!(name.contains("NVIDIA"));
    }

    #[test]
    fn strips_windows_verbatim_prefix() {
        let raw = PathBuf::from(r"\\?\C:\Users\test\AppData\Local\Image Upscaler\resources\models");
        let simplified = path_for_external(&raw);
        assert!(
            !simplified.contains(r"\\?\"),
            "expected no verbatim prefix, got {simplified}"
        );
        assert!(
            simplified.contains("resources") && simplified.contains("models"),
            "unexpected path: {simplified}"
        );
    }
}
