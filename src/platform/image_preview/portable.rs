use std::path::Path;

use anyhow::{Result, ensure};
use image::{ImageFormat, ImageReader, Limits, RgbaImage};

use super::{MAX_SOURCE_EDGE, PREVIEW_EDGE};
use crate::core::settings::MIB;

pub(crate) fn load(path: &Path, format: &str) -> Result<RgbaImage> {
    let format = match format {
        "public.png" => ImageFormat::Png,
        "public.tiff" => ImageFormat::Tiff,
        "public.jpeg" => ImageFormat::Jpeg,
        _ => anyhow::bail!("Unknown format"),
    };
    let mut reader = ImageReader::open(path)?;
    reader.set_format(format);
    let mut limits = Limits::default();
    limits.max_alloc = Some(80 * MIB as u64);
    limits.max_image_width = Some(MAX_SOURCE_EDGE);
    limits.max_image_height = Some(MAX_SOURCE_EDGE);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    ensure!(
        image::ImageDecoder::total_bytes(&decoder) <= 64 * MIB as u64,
        "Too many pixels"
    );
    let image = image::DynamicImage::from_decoder(decoder)?;
    let mut pixels = image.thumbnail(PREVIEW_EDGE, PREVIEW_EDGE).into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(pixels)
}
