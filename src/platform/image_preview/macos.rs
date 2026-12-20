use std::path::Path;

use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use objc2_image_io::{
    CGImageSource, kCGImagePropertyPixelHeight, kCGImagePropertyPixelWidth,
    kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceShouldCache,
    kCGImageSourceThumbnailMaxPixelSize,
};

use super::{MAX_SOURCE_EDGE, PREVIEW_EDGE};

pub(crate) fn load(path: &Path, format: &str) -> Result<RgbaImage> {
    let url = CFURL::from_file_path(path).context("Invalid image path")?;
    // SAFETY: Image I/O accepts a CFBoolean for the decoded-image cache option.
    let source = unsafe {
        let options =
            CFDictionary::from_slices(&[kCGImageSourceShouldCache], &[CFBoolean::new(false)]);
        CGImageSource::with_url(&url, Some(options.as_ref()))
    }
    .context("Cannot open image")?;
    // SAFETY: The source is retained for this call.
    let kind = unsafe { source.r#type() }.context("Unknown image format")?;
    ensure!(
        matches!(format, "public.png" | "public.tiff" | "public.jpeg")
            && *kind == *CFString::from_str(format),
        "Unexpected image format"
    );
    check_dimensions(&source)?;

    let edge = CFNumber::new_i32(PREVIEW_EDGE as i32);
    // SAFETY: These keys accept a CFBoolean and a CFNumber, respectively.
    let thumbnail = unsafe {
        let options = CFDictionary::<CFString, CFType>::from_slices(
            &[
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceThumbnailMaxPixelSize,
            ],
            &[CFBoolean::new(true), &edge],
        );
        source.thumbnail_at_index(0, Some(options.as_ref()))
    }
    .context("Cannot decode thumbnail")?;
    rasterize(&thumbnail)
}

fn check_dimensions(source: &CGImageSource) -> Result<()> {
    // SAFETY: The options are null. Image I/O returns a property dictionary with
    // CFString keys and CFType values.
    let properties: CFRetained<CFDictionary<CFString, CFType>> = unsafe {
        source
            .properties_at_index(0, None)
            .map(|properties| CFRetained::cast_unchecked(properties))
    }
    .context("Missing image properties")?;
    // SAFETY: These constants are valid Image I/O property keys.
    let keys = unsafe { [kCGImagePropertyPixelWidth, kCGImagePropertyPixelHeight] };
    let [width, height] = keys.map(|key| {
        properties
            .get(key)
            .and_then(|value| value.downcast_ref::<CFNumber>()?.as_i64())
            .filter(|value| (1..=i64::from(MAX_SOURCE_EDGE)).contains(value))
    });
    let (width, height) = width.zip(height).context("Invalid image dimensions")?;
    ensure!(width * height <= 64 * 1024 * 1024, "Too many pixels");
    Ok(())
}

fn rasterize(thumbnail: &CGImage) -> Result<RgbaImage> {
    let width = CGImage::width(Some(thumbnail));
    let height = CGImage::height(Some(thumbnail));
    let edges = 1..=PREVIEW_EDGE as usize;
    ensure!(
        edges.contains(&width) && edges.contains(&height),
        "Invalid thumbnail size"
    );

    // SAFETY: The constant names the system sRGB color space.
    let color_space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
        .context("Cannot create color space")?;
    let stride = width * 4;
    let mut pixels = vec![0; stride * height];
    let bitmap_info =
        CGImageByteOrderInfo::Order32Little.0 | CGImageAlphaInfo::PremultipliedFirst.0;
    // SAFETY: The buffer has enough space for height rows of stride bytes and
    // stays live and exclusively writable until the bitmap context is dropped.
    let context = unsafe {
        CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width,
            height,
            8,
            stride,
            Some(&color_space),
            bitmap_info,
        )
    }
    .context("Cannot create thumbnail bitmap")?;
    let bounds = CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64));
    CGContext::draw_image(Some(&context), bounds, Some(thumbnail));
    drop(context);

    // GPUI's atlas expects BGRA with straight alpha. Core Graphics draws BGRA
    // with premultiplied alpha.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if (1..255).contains(&alpha) {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    RgbaImage::from_raw(width as u32, height as u32, pixels).context("Invalid thumbnail pixels")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba};

    #[test]
    fn downsampling_preserves_dimensions_rows_and_straight_bgra() {
        let directory = tempfile::tempdir().unwrap();
        let opaque = RgbImage::from_fn(512, 256, |_, y| {
            if y < 128 {
                Rgb([255, 0, 0])
            } else {
                Rgb([0, 0, 255])
            }
        });
        let translucent = RgbaImage::from_pixel(512, 256, Rgba([255, 0, 0, 128]));
        for (format, identifier, source) in [
            (
                ImageFormat::Png,
                "public.png",
                DynamicImage::ImageRgba8(translucent),
            ),
            (
                ImageFormat::Jpeg,
                "public.jpeg",
                DynamicImage::ImageRgb8(opaque.clone()),
            ),
            (
                ImageFormat::Tiff,
                "public.tiff",
                DynamicImage::ImageRgb8(opaque),
            ),
        ] {
            let path = directory.path().join("clipboard-object");
            source.save_with_format(&path, format).unwrap();
            let image = load(&path, identifier).unwrap();
            assert_eq!(image.dimensions(), (384, 192));
            let top = image.get_pixel(64, 64);
            assert!(top[0] < 8 && top[1] < 8 && top[2] > 247);
            if format == ImageFormat::Png {
                assert_eq!(top[3], 128);
            } else {
                let bottom = image.get_pixel(64, 128);
                assert!(bottom[0] > 247 && bottom[1] < 8 && bottom[2] < 8);
                assert_eq!(bottom[3], 255);
            }
        }
    }
}
