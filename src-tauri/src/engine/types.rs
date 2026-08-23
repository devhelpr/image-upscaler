use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum UpscaleMode {
    Photo,
    Anime,
    Standard,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ResizeFilter {
    Lanczos,
    Bicubic,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpscaleRequest {
    pub input_path: String,
    pub output_dir: String,
    pub scale: u32,
    pub mode: UpscaleMode,
    pub reduce_jpeg_artifacts: bool,
    pub resize_filter: ResizeFilter,
    /// Skip the NCNN/Vulkan sidecar and run ONNX Real-ESRGAN on CPU.
    #[serde(default)]
    pub force_cpu: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpscaleProgress {
    pub input_path: String,
    pub status: String,
    pub message: String,
}

impl UpscaleRequest {
    pub fn validate(&self) -> Result<(), String> {
        if self.scale != 2 && self.scale != 4 {
            return Err("Scale must be 2 or 4".into());
        }
        if self.input_path.trim().is_empty() {
            return Err("Input path is required".into());
        }
        if self.output_dir.trim().is_empty() {
            return Err("Output directory is required".into());
        }
        Ok(())
    }

    pub fn output_path(&self) -> std::path::PathBuf {
        let input = std::path::Path::new(&self.input_path);
        let stem = input
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("image");
        std::path::Path::new(&self.output_dir).join(format!("{stem}_x{}.png", self.scale))
    }

    pub fn ai_model_name(&self) -> &'static str {
        match self.mode {
            UpscaleMode::Anime => "realesrgan-x4plus-anime",
            UpscaleMode::Photo if self.reduce_jpeg_artifacts => "realesrgan-x4plus",
            UpscaleMode::Photo => "realesrnet-x4plus",
            UpscaleMode::Standard => unreachable!("standard mode does not use an AI model"),
        }
    }
}
