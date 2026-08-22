use std::path::Path;

use fast_image_resize::images::Image;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, ImageBuffer, Rgba};

use super::types::ResizeFilter;

const MAX_EDGE: u32 = 16384;

pub fn resize_file(
    input: &Path,
    output: &Path,
    scale: u32,
    filter: ResizeFilter,
) -> Result<(), String> {
    let img = image::open(input).map_err(|e| format!("Could not open image: {e}"))?;
    let (w, h) = (img.width(), img.height());
    let new_w = w.saturating_mul(scale);
    let new_h = h.saturating_mul(scale);
    if new_w == 0 || new_h == 0 || new_w > MAX_EDGE || new_h > MAX_EDGE {
        return Err(format!(
            "Output size {new_w}×{new_h} is invalid or exceeds {MAX_EDGE}px"
        ));
    }

    let resized = resize_rgba(&img, new_w, new_h, filter)?;
    resized
        .save_with_format(output, image::ImageFormat::Png)
        .map_err(|e| format!("Could not save PNG: {e}"))?;
    Ok(())
}

fn resize_rgba(
    img: &DynamicImage,
    new_w: u32,
    new_h: u32,
    filter: ResizeFilter,
) -> Result<DynamicImage, String> {
    let rgba = img.to_rgba8();
    let src = Image::from_vec_u8(rgba.width(), rgba.height(), rgba.into_raw(), PixelType::U8x4)
        .map_err(|e| format!("Resize input error: {e}"))?;
    let mut dst = Image::new(new_w, new_h, PixelType::U8x4);
    let mut resizer = Resizer::new();
    let alg = match filter {
        ResizeFilter::Lanczos => ResizeAlg::Convolution(FilterType::Lanczos3),
        ResizeFilter::Bicubic => ResizeAlg::Convolution(FilterType::CatmullRom),
    };
    resizer
        .resize(&src, &mut dst, &ResizeOptions::new().resize_alg(alg))
        .map_err(|e| format!("Resize failed: {e}"))?;

    let buf = ImageBuffer::<Rgba<u8>, _>::from_raw(new_w, new_h, dst.buffer().to_vec())
        .ok_or_else(|| "Could not wrap resized pixels".to_string())?;
    Ok(DynamicImage::ImageRgba8(buf))
}
