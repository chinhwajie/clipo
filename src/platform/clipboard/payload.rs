use std::{
    io::Write,
    path::{Path, PathBuf},
};

use crate::core::{
    history::{ImageSource, MAX_FILES, Payload, file_path},
    settings::MIB,
};

pub(super) const READ_FAILED: &str = "Clipboard data unavailable.";
pub(super) const WRITE_FAILED: &str = "Could not write to the clipboard.";
pub(super) const TOO_LARGE: &str = "Copy exceeds capture limit.";
pub(super) const FILE_UNAVAILABLE: &str = "File moved or unavailable.";

pub(super) fn collect_file_urls(
    count: usize,
    mut read_url: impl FnMut(usize) -> Result<String, &'static str>,
) -> Result<Vec<String>, &'static str> {
    if count == 0 {
        return Err(READ_FAILED);
    }
    if count > MAX_FILES {
        return Err(TOO_LARGE);
    }
    let mut urls = Vec::with_capacity(count);
    let mut bytes = 0;
    for index in 0..count {
        let url = read_url(index)?;
        bytes += url.len();
        if bytes > MIB {
            return Err(TOO_LARGE);
        }
        urls.push(url);
    }
    Ok(urls)
}

pub(super) fn existing_file(url: &str) -> Result<PathBuf, &'static str> {
    file_path(url)
        .filter(|path| path.exists())
        .ok_or(FILE_UNAVAILABLE)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn stage_image(
    root: &Path,
    settings: &crate::core::settings::Settings,
    format: &str,
    data: &[u8],
) -> Result<Payload, &'static str> {
    let bytes = data.len();
    if bytes > crate::core::history::MAX_IMAGE {
        return Err(TOO_LARGE);
    }
    if bytes > settings.storage_mib * MIB {
        return Err("Image exceeds storage limit.");
    }

    write_staged_image(root, format, |file| {
        file.write_all(data).map_err(|_| "Unable to stage image.")?;
        Ok(bytes)
    })
}

pub(super) fn write_staged_image(
    root: &Path,
    format: &str,
    write: impl FnOnce(&mut dyn Write) -> Result<usize, &'static str>,
) -> Result<Payload, &'static str> {
    let mut file = tempfile::Builder::new()
        .prefix(".stage-")
        .tempfile_in(root.join("objects"))
        .map_err(|_| "Unable to stage image.")?;
    let bytes = write(&mut file)?;
    Ok(Payload::Image {
        format: format.into(),
        source: ImageSource::Staged(file.into_temp_path()),
        bytes,
    })
}
