use std::{
    fs::File,
    io::{Cursor, Read, Write},
    path::Path,
};

use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits,
    codecs::{bmp::BmpDecoder, png::PngEncoder},
};

use super::{READ_FAILED, TOO_LARGE, WRITE_FAILED};
use crate::application::{
    history::{ImageSource, MAX_IMAGE, Payload},
    settings::{MIB, Settings},
};

pub(super) fn stage(
    root: &Path,
    settings: &Settings,
    mut data: Vec<u8>,
    png: bool,
) -> Result<Payload, &'static str> {
    if !png {
        data = to_png(decode_dib(data)?)?;
    }
    let bytes = data.len();
    if bytes > MAX_IMAGE {
        return Err(TOO_LARGE);
    }
    if bytes > settings.storage_mib * MIB {
        return Err("Image exceeds storage limit.");
    }
    let mut file = tempfile::Builder::new()
        .prefix(".stage-")
        .tempfile_in(root.join("objects"))
        .map_err(|_| "Unable to stage image.")?;
    file.write_all(&data)
        .map_err(|_| "Unable to stage image.")?;
    Ok(Payload::Image {
        format: "public.png".into(),
        source: ImageSource::Staged(file.into_temp_path()),
        bytes,
    })
}

fn decode_dib(data: Vec<u8>) -> Result<DynamicImage, &'static str> {
    let field = |offset| {
        data.get(offset..offset + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes)
    };
    let header = field(0).ok_or(READ_FAILED)?;
    let decoder = if matches!(header, 108 | 124) && field(16) == Some(3) {
        // V4/V5 bitfield masks are inside the header. Supply the pixel offset
        // explicitly because image's headerless decoder also skips three masks after it.
        let colors = field(32).ok_or(READ_FAILED)? as u64;
        let offset = 14 + u64::from(header) + 4 * colors;
        let length = 14 + data.len();
        if offset >= length as u64 {
            return Err(READ_FAILED);
        }
        let mut bmp = Vec::with_capacity(length);
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&(length as u32).to_le_bytes());
        bmp.extend_from_slice(&[0; 4]);
        bmp.extend_from_slice(&(offset as u32).to_le_bytes());
        bmp.extend_from_slice(&data);
        BmpDecoder::new(Cursor::new(bmp))
    } else {
        BmpDecoder::new_without_file_header(Cursor::new(data))
    }
    .map_err(|_| READ_FAILED)?;
    decode(decoder)
}

pub(super) fn replay(
    format: &str,
    path: &Path,
    bytes: usize,
) -> Result<(Vec<u8>, Vec<u8>), &'static str> {
    let kind = match format {
        "public.png" => ImageFormat::Png,
        "public.tiff" => ImageFormat::Tiff,
        "public.jpeg" => ImageFormat::Jpeg,
        _ => return Err(READ_FAILED),
    };
    if bytes > MAX_IMAGE {
        return Err(TOO_LARGE);
    }
    let mut encoded = Vec::new();
    File::open(path)
        .and_then(|file| file.take(bytes as u64 + 1).read_to_end(&mut encoded))
        .map_err(|_| "Image unavailable.")?;
    if encoded.len() != bytes {
        return Err("Image incomplete.");
    }
    let mut reader = ImageReader::with_format(Cursor::new(&encoded), kind);
    reader.limits(limits());
    let image = decode(reader.into_decoder().map_err(|_| READ_FAILED)?)?.into_rgba8();

    // CF_DIBV5 uses a packed BITMAPV5HEADER followed by top-down BGRA pixels.
    let (width, height) = (image.width() as i32, image.height() as i32);
    let mut pixels = image.into_raw();
    let mut dib = vec![0u8; 124];
    for (offset, value) in [
        (0, 124),
        (4, width as u32),
        (8, (-height) as u32),
        (12, (32 << 16) | 1), // 32 bits per pixel, one plane
        (16, 3),              // BI_BITFIELDS
        (20, pixels.len() as u32),
        (40, 0x00ff_0000),
        (44, 0x0000_ff00),
        (48, 0x0000_00ff),
        (52, 0xff00_0000),
        (56, 0x7352_4742), // LCS_sRGB
        (108, 4),          // LCS_GM_IMAGES
    ] {
        dib[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    let png = if kind == ImageFormat::Png {
        encoded
    } else {
        encode_rgba(&pixels, width as u32, height as u32)?
    };
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    dib.extend_from_slice(&pixels);
    Ok((png, dib))
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(80 * MIB as u64);
    limits
}

fn decode(mut decoder: impl ImageDecoder) -> Result<DynamicImage, &'static str> {
    decoder.set_limits(limits()).map_err(|_| TOO_LARGE)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) * 4 > MAX_IMAGE as u64
        || decoder.total_bytes() > MAX_IMAGE as u64
    {
        return Err(TOO_LARGE);
    }
    DynamicImage::from_decoder(decoder).map_err(|_| READ_FAILED)
}

fn to_png(image: DynamicImage) -> Result<Vec<u8>, &'static str> {
    let image = image.into_rgba8();
    encode_rgba(image.as_raw(), image.width(), image.height())
}

fn encode_rgba(pixels: &[u8], width: u32, height: u32) -> Result<Vec<u8>, &'static str> {
    let mut data = Vec::new();
    PngEncoder::new(&mut data)
        .write_image(pixels, width, height, ExtendedColorType::Rgba8)
        .map_err(|_| WRITE_FAILED)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::history::{Capture, EntryId},
        storage::{Database, Reader},
    };
    use std::sync::Arc;

    #[test]
    fn native_bitmap_round_trip_preserves_color_alpha_and_row_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Database::open(dir.path()).unwrap();
        let path = dir.path().join("source.png");
        let pixels = [255, 3, 4, 95, 33, 155, 244, 255];
        let png = encode_rgba(&pixels, 1, 2).unwrap();
        std::fs::write(&path, &png).unwrap();

        let (original, dib) = replay("public.png", &path, png.len()).unwrap();
        assert_eq!(original, png);
        let settings = Settings::default();
        let payload = stage(dir.path(), &settings, dib, false).unwrap();
        let id = EntryId(1);
        db.commit(&[Arc::new(Capture::new(id, payload))], &settings)
            .unwrap();
        let reader = Reader::open(dir.path()).unwrap();
        let Payload::Image { source, .. } = reader.payload(id).unwrap() else {
            panic!("expected a staged PNG");
        };
        let round_trip = std::fs::read(source.path()).unwrap();
        let decoded = image::load_from_memory_with_format(&round_trip, ImageFormat::Png).unwrap();
        assert_eq!(decoded.into_rgba8().as_raw(), &pixels);
    }
}
