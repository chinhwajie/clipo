mod gnome;
mod wayland;
mod x11;

pub(crate) use gnome::set_dock_icon_hidden as set_gnome_dock_icon_hidden;
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::Arc,
};

use crate::core::{
    history::{MAX_FILES, MAX_IMAGE, Payload, file_path},
    settings::{MIB, Settings},
};

use super::{
    ClipboardRead,
    payload::{
        FILE_UNAVAILABLE, READ_FAILED, TOO_LARGE, collect_file_urls, existing_file,
        write_staged_image,
    },
};

const OWN_OFFER: &str = "application/x-clipo-replay";
const URI_LIST: &str = "text/uri-list";
const GNOME_FILES: &str = "x-special/gnome-copied-files";
const TEXT: [&str; 4] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
];
const IMAGES: [(&str, &str); 3] = [
    ("image/png", "public.png"),
    ("image/tiff", "public.tiff"),
    ("image/jpeg", "public.jpeg"),
];

type Formats = Vec<(&'static str, Arc<Vec<u8>>)>;

fn recognized_offer(mime: &str) -> bool {
    matches!(
        mime,
        OWN_OFFER
            | URI_LIST
            | GNOME_FILES
            | "x-kde-passwordManagerHint"
            | "application/x-nspasteboard-concealed-type"
    ) || TEXT.contains(&mime)
        || IMAGES.iter().any(|(format, _)| *format == mime)
}

pub(crate) struct Board(Backend);

enum Backend {
    X11(x11::Board),
    Wayland(wayland::Board),
    Gnome(gnome::Board),
}

impl Board {
    pub fn open() -> Result<Self, &'static str> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var_os("WAYLAND_SOCKET").is_some()
        {
            match wayland::Board::open() {
                Ok(board) => Ok(Self(Backend::Wayland(board))),
                Err(wayland::NO_DATA_CONTROL) => match gnome::Board::open() {
                    Ok(board) => Ok(Self(Backend::Gnome(board))),
                    Err(gnome::EXTENSION_REQUIRED) if !gnome_desktop() => {
                        Err(wayland::NO_DATA_CONTROL)
                    }
                    Err(error) => Err(error),
                },
                Err(error) => Err(error),
            }
        } else {
            x11::Board::open().map(|board| Self(Backend::X11(board)))
        }
    }

    fn version(&self) -> Result<isize, &'static str> {
        match &self.0 {
            Backend::X11(board) => board.version(),
            Backend::Wayland(board) => board.version(),
            Backend::Gnome(board) => board.version(),
        }
    }

    pub fn change_since(&self, previous: isize) -> Option<isize> {
        let current = self.version().unwrap_or_else(|_| previous.wrapping_add(1));
        (current != previous).then_some(current)
    }

    pub fn capture(&self, root: &Path, settings: &Settings, version: isize) -> ClipboardRead {
        let value = match &self.0 {
            Backend::X11(board) => board.capture(root, settings),
            Backend::Wayland(board) => board.capture(root, settings),
            Backend::Gnome(board) => board.capture(root, settings),
        };
        if self.version()? != version {
            return Err("Clipboard changed during capture");
        }
        Ok((version, value))
    }

    pub fn write(&self, payload: &Payload) -> Result<isize, &'static str> {
        let formats = replay_formats(payload)?;
        match &self.0 {
            Backend::X11(board) => board.write(formats),
            Backend::Wayland(board) => board.write(formats),
            Backend::Gnome(board) => board.write(formats),
        }
    }
}

pub(crate) fn gnome_desktop() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|value| {
        value
            .split(':')
            .any(|desktop| desktop.eq_ignore_ascii_case("gnome"))
    })
}

fn capture_formats(
    root: &Path,
    settings: &Settings,
    has: impl Fn(&str) -> bool,
    mut read: impl FnMut(&str, usize, &mut dyn Write) -> Result<usize, &'static str>,
) -> Result<Option<Payload>, &'static str> {
    if [
        OWN_OFFER,
        "x-kde-passwordManagerHint",
        "application/x-nspasteboard-concealed-type",
    ]
    .into_iter()
    .any(&has)
    {
        return Ok(None);
    }
    if let Some(mime) = [GNOME_FILES, URI_LIST].into_iter().find(|mime| has(mime)) {
        if !settings.save_files {
            return Ok(None);
        }
        let mut data = Vec::new();
        read(mime, MIB, &mut data)?;
        let text = std::str::from_utf8(&data).map_err(|_| READ_FAILED)?;
        let lines = text.lines().skip(usize::from(mime == GNOME_FILES));
        let urls: Vec<_> = lines
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .take(MAX_FILES + 1)
            .collect();
        if urls.is_empty() {
            return Ok(None);
        }
        let urls = collect_file_urls(urls.len(), |index| {
            let url = urls[index];
            file_path(url).ok_or(FILE_UNAVAILABLE)?;
            Ok(url.to_owned())
        })?;
        return Ok(Some(Payload::Files(urls)));
    }
    if let Some((mime, format)) = IMAGES.into_iter().find(|(mime, _)| has(mime)) {
        if !settings.save_images {
            return Ok(None);
        }
        let limit = MAX_IMAGE.min(settings.storage_mib * MIB);
        let image = write_staged_image(root, format, |file| read(mime, limit, file))?;
        return Ok((!matches!(image, Payload::Image { bytes: 0, .. })).then_some(image));
    }
    if let Some(mime) = TEXT
        .into_iter()
        .find(|mime| settings.save_text && has(mime))
    {
        let mut data = Vec::new();
        read(mime, MIB, &mut data)?;
        let text = if mime == "STRING" {
            data.into_iter().map(char::from).collect::<String>()
        } else {
            String::from_utf8(data).map_err(|_| READ_FAILED)?
        };
        if text.len() > MIB {
            return Err(TOO_LARGE);
        }
        return Ok((!text.is_empty()).then_some(Payload::Text(text)));
    }
    Ok(None)
}

fn replay_formats(payload: &Payload) -> Result<Formats, &'static str> {
    match payload {
        Payload::Text(text) => {
            let data = Arc::new(text.as_bytes().to_vec());
            Ok(TEXT[..3].iter().map(|mime| (*mime, data.clone())).collect())
        }
        Payload::Files(urls) => {
            for url in urls {
                existing_file(url)?;
            }
            Ok(vec![
                (
                    URI_LIST,
                    format!("{}\r\n", urls.join("\r\n")).into_bytes().into(),
                ),
                (
                    GNOME_FILES,
                    format!("copy\n{}", urls.join("\n")).into_bytes().into(),
                ),
            ])
        }
        Payload::Image {
            format,
            source,
            bytes,
        } => {
            let (mime, _) = IMAGES
                .into_iter()
                .find(|(_, kind)| *kind == format)
                .ok_or(READ_FAILED)?;
            if *bytes > MAX_IMAGE {
                return Err(TOO_LARGE);
            }
            let mut contents = Vec::new();
            File::open(source.path())
                .and_then(|file| file.take(*bytes as u64 + 1).read_to_end(&mut contents))
                .map_err(|_| "Image unavailable.")?;
            if contents.len() != *bytes {
                return Err("Image incomplete.");
            }
            Ok(vec![(mime, contents.into())])
        }
    }
}
