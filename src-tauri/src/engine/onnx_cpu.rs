//! Real-ESRGAN CPU inference via ONNX Runtime (fallback when Vulkan/Metal fails).

use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageBuffer, Rgb, Rgba, RgbaImage};
use ndarray::Array4;
use ort::session::Session;
use ort::value::TensorRef;

use super::resize::resize_file;
use super::types::{ResizeFilter, UpscaleMode, UpscaleRequest};

const MODEL_SCALE: u32 = 4;
const TILE: usize = 128;

struct OnnxModel {
    file_name: &'static str,
    input_name: &'static str,
    output_name: &'static str,
}

fn model_for(request: &UpscaleRequest) -> OnnxModel {
    match request.mode {
        UpscaleMode::Anime => OnnxModel {
            file_name: "realesrgan-x4plus-anime.onnx",
            input_name: "input",
            output_name: "output",
        },
        UpscaleMode::Photo | UpscaleMode::Standard => OnnxModel {
            file_name: "realesrgan-x4plus.onnx",
            input_name: "image",
            output_name: "upscaled_image",
        },
    }
}

pub fn run_onnx_cpu(models_dir: &Path, request: &UpscaleRequest) -> Result<String, String> {
    let input = PathBuf::from(&request.input_path);
    if !input.is_file() {
        return Err(format!("Input file not found: {}", request.input_path));
    }
    let output = request.output_path();
    let model = model_for(request);
    let model_path = models_dir.join(model.file_name);
    if !model_path.is_file() {
        return Err(format!(
            "ONNX model missing at {}. Run npm run setup:runtime first.",
            model_path.display()
        ));
    }

    let img = image::open(&input).map_err(|e| format!("Could not open image: {e}"))?;
    let has_alpha = matches!(img, DynamicImage::ImageRgba8(_) | DynamicImage::ImageRgba16(_));
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    if w == 0 || h == 0 {
        return Err("Image has zero dimensions".into());
    }

    let up_rgb = upscale_rgb(&rgb, &model_path, model.input_name, model.output_name)?;

    let out4 = if request.scale == MODEL_SCALE {
        up_rgb
    } else if request.scale == 2 {
        // Model is 4×; downscale to 2× (same approach as NCNN `-z 4 -s 2`).
        let target_w = w.saturating_mul(2);
        let target_h = h.saturating_mul(2);
        DynamicImage::ImageRgb8(up_rgb)
            .resize_exact(target_w, target_h, image::imageops::FilterType::Lanczos3)
            .to_rgb8()
    } else {
        return Err(format!("Unsupported scale {}", request.scale));
    };

    if has_alpha {
        let rgba_in = img.to_rgba8();
        let alpha_up = upscale_alpha_channel(&rgba_in, request.scale)?;
        let mut out = RgbaImage::new(out4.width(), out4.height());
        for (x, y, pixel) in out4.enumerate_pixels() {
            let a = alpha_up.get_pixel(x, y)[3];
            out.put_pixel(x, y, Rgba([pixel[0], pixel[1], pixel[2], a]));
        }
        out.save_with_format(&output, image::ImageFormat::Png)
            .map_err(|e| format!("Could not save PNG: {e}"))?;
    } else {
        out4
            .save_with_format(&output, image::ImageFormat::Png)
            .map_err(|e| format!("Could not save PNG: {e}"))?;
    }

    Ok(output.to_string_lossy().to_string())
}

fn upscale_rgb(
    rgb: &ImageBuffer<Rgb<u8>, Vec<u8>>,
    model_path: &Path,
    input_name: &str,
    output_name: &str,
) -> Result<ImageBuffer<Rgb<u8>, Vec<u8>>, String> {
    let (w, h) = rgb.dimensions();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let mut session = Session::builder()
        .map_err(|e| format!("ONNX session builder failed: {e}"))?
        .with_intra_threads(threads)
        .map_err(|e| format!("ONNX thread config failed: {e}"))?
        .commit_from_file(model_path)
        .map_err(|e| format!("Could not load ONNX model {}: {e}", model_path.display()))?;

    let out_w = w as usize * MODEL_SCALE as usize;
    let out_h = h as usize * MODEL_SCALE as usize;
    let mut out = vec![0u8; out_w * out_h * 3];

    let tiles_x = (w as usize + TILE - 1) / TILE;
    let tiles_y = (h as usize + TILE - 1) / TILE;

    for ty in 0..tiles_y {
        for tx in 0..tiles_x {
            let x0 = tx * TILE;
            let y0 = ty * TILE;
            let x1 = (x0 + TILE).min(w as usize);
            let y1 = (y0 + TILE).min(h as usize);
            let tw = x1 - x0;
            let th = y1 - y0;

            let mut tile = Array4::<f32>::zeros((1, 3, TILE, TILE));
            for y in 0..th {
                for x in 0..tw {
                    let p = rgb.get_pixel((x0 + x) as u32, (y0 + y) as u32).0;
                    for c in 0..3 {
                        tile[[0, c, y, x]] = p[c] as f32 / 255.0;
                    }
                }
            }
            // Edge-pad remaining area so fixed-size models always see 128×128.
            let last_x = tw.saturating_sub(1);
            let last_y = th.saturating_sub(1);
            for y in 0..TILE {
                for x in 0..TILE {
                    if x >= tw || y >= th {
                        let sx = x.min(last_x);
                        let sy = y.min(last_y);
                        for c in 0..3 {
                            tile[[0, c, y, x]] = tile[[0, c, sy, sx]];
                        }
                    }
                }
            }

            let outputs = session
                .run(ort::inputs![
                    input_name => TensorRef::from_array_view(&tile)
                        .map_err(|e| format!("ONNX input tensor: {e}"))?
                ])
                .map_err(|e| format!("ONNX inference failed: {e}"))?;
            let (shape, data) = outputs[output_name]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("ONNX output extract failed: {e}"))?;
            if shape.len() != 4 {
                return Err(format!("Unexpected ONNX output rank: {shape:?}"));
            }
            let oh = shape[2] as usize;
            let ow = shape[3] as usize;
            let need_h = th * MODEL_SCALE as usize;
            let need_w = tw * MODEL_SCALE as usize;
            if oh < need_h || ow < need_w {
                return Err(format!(
                    "ONNX output too small: got {ow}×{oh}, need at least {need_w}×{need_h}"
                ));
            }

            for y in 0..need_h {
                for x in 0..need_w {
                    let dx = (x0 * MODEL_SCALE as usize) + x;
                    let dy = (y0 * MODEL_SCALE as usize) + y;
                    let idx = (dy * out_w + dx) * 3;
                    for c in 0..3 {
                        let v = data[c * oh * ow + y * ow + x].clamp(0.0, 1.0);
                        out[idx + c] = (v * 255.0).round() as u8;
                    }
                }
            }
        }
    }

    ImageBuffer::<Rgb<u8>, _>::from_raw(out_w as u32, out_h as u32, out)
        .ok_or_else(|| "Could not wrap ONNX output pixels".to_string())
}

fn upscale_alpha_channel(rgba: &RgbaImage, scale: u32) -> Result<RgbaImage, String> {
    let tmp_in = std::env::temp_dir().join(format!("upscaler-alpha-in-{}.png", std::process::id()));
    let tmp_out =
        std::env::temp_dir().join(format!("upscaler-alpha-out-{}.png", std::process::id()));
    let (w, h) = rgba.dimensions();
    let mut gray = ImageBuffer::<Rgb<u8>, Vec<u8>>::new(w, h);
    for (x, y, p) in rgba.enumerate_pixels() {
        let a = p[3];
        gray.put_pixel(x, y, Rgb([a, a, a]));
    }
    gray.save_with_format(&tmp_in, image::ImageFormat::Png)
        .map_err(|e| format!("Alpha temp save failed: {e}"))?;
    let result = (|| {
        resize_file(&tmp_in, &tmp_out, scale, ResizeFilter::Lanczos)?;
        let up = image::open(&tmp_out)
            .map_err(|e| format!("Alpha upscale read failed: {e}"))?
            .to_rgb8();
        let mut out = RgbaImage::new(up.width(), up.height());
        for (x, y, p) in up.enumerate_pixels() {
            out.put_pixel(x, y, Rgba([0, 0, 0, p[0]]));
        }
        Ok(out)
    })();
    let _ = std::fs::remove_file(&tmp_in);
    let _ = std::fs::remove_file(&tmp_out);
    result
}
