use std::{
    io::{Read, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::core::{history::Payload, settings::Settings};

use super::{Formats, GNOME_FILES, READ_FAILED, TOO_LARGE, capture_formats};
use crate::platform::clipboard::payload::WRITE_FAILED;

const SOCKET: &str = "clipo-gnome-clipboard-v1.sock";
const MAX_HEADER: usize = 8192;
const CHUNK: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_millis(950);
const DISCONNECTED: &str = "The Clipo GNOME clipboard extension did not respond.";
pub(super) const EXTENSION_REQUIRED: &str =
    "Enable the Clipo Clipboard Bridge extension in GNOME and restart Clipo.";

pub(super) struct Board {
    socket: PathBuf,
    initial: i64,
}

#[derive(Serialize)]
#[serde(tag = "method", rename_all = "lowercase")]
enum Request<'a> {
    Status,
    Read {
        version: i64,
        mime: &'a str,
        limit: usize,
    },
    Write {
        mime: &'a str,
        size: usize,
    },
    #[serde(rename = "dock-visibility")]
    DockVisibility {
        hidden: bool,
    },
}

#[derive(Deserialize)]
struct Status {
    version: i64,
    formats: Vec<String>,
}

#[derive(Default, Deserialize)]
struct Reply {
    error: Option<String>,
    #[serde(default)]
    stream: bool,
    #[serde(default)]
    done: bool,
    bytes: Option<usize>,
}

impl Board {
    pub fn open() -> Result<Self, &'static str> {
        let mut board = Self::connect()?;
        board.initial = board.status()?.version;
        Ok(board)
    }

    fn connect() -> Result<Self, &'static str> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or(EXTENSION_REQUIRED)?;
        let board = Self {
            socket: PathBuf::from(runtime).join(SOCKET),
            initial: 0,
        };
        let metadata = board
            .socket
            .symlink_metadata()
            .map_err(|_| EXTENSION_REQUIRED)?;
        if !metadata.file_type().is_socket() || metadata.mode() & 0o077 != 0 {
            return Err(EXTENSION_REQUIRED);
        }
        Ok(board)
    }

    pub fn version(&self) -> Result<isize, &'static str> {
        Ok(self.version_of(self.status()?.version))
    }

    pub fn capture(
        &self,
        root: &Path,
        settings: &Settings,
    ) -> Result<Option<Payload>, &'static str> {
        let Status { version, formats } = self.status()?;
        capture_formats(
            root,
            settings,
            |mime| formats.iter().any(|format| format == mime),
            |mime, limit, output| {
                let request = Request::Read {
                    version,
                    mime,
                    limit,
                };
                let mut connection = self.request(&request)?;
                let start: Reply = receive(&mut connection)?;
                check_reply(&start)?;
                if !start.stream {
                    return Err(READ_FAILED);
                }

                let mut total = 0;
                let mut buffer = [0; CHUNK];
                loop {
                    let frame: Reply = receive(&mut connection)?;
                    check_reply(&frame)?;
                    if frame.done {
                        return Ok(total);
                    }
                    let count = frame
                        .bytes
                        .filter(|&count| count > 0 && count <= CHUNK)
                        .ok_or(READ_FAILED)?;
                    if count > limit - total {
                        return Err(TOO_LARGE);
                    }
                    connection
                        .read_exact(&mut buffer[..count])
                        .map_err(|_| DISCONNECTED)?;
                    output
                        .write_all(&buffer[..count])
                        .map_err(|_| "Unable to stage clipboard data.")?;
                    total += count;
                }
            },
        )
    }

    pub fn write(&self, formats: Formats) -> Result<isize, &'static str> {
        // Mutter's memory selection source publishes a single MIME type.
        // Prefer the GNOME file format when replaying file references.
        let (mime, data) = formats
            .iter()
            .find(|(mime, _)| *mime == GNOME_FILES)
            .or_else(|| formats.first())
            .ok_or(WRITE_FAILED)?;
        let request = Request::Write {
            mime,
            size: data.len(),
        };
        let mut connection = self.request(&request)?;
        connection.write_all(data).map_err(|_| WRITE_FAILED)?;
        let status: Status = receive(&mut connection).map_err(|_| WRITE_FAILED)?;
        Ok(self.version_of(status.version))
    }

    fn status(&self) -> Result<Status, &'static str> {
        receive(&mut self.request(&Request::Status)?)
    }

    fn version_of(&self, version: i64) -> isize {
        version.wrapping_sub(self.initial) as isize
    }

    fn request(&self, request: &Request<'_>) -> Result<UnixStream, &'static str> {
        let mut connection = UnixStream::connect(&self.socket).map_err(|_| DISCONNECTED)?;
        connection
            .set_read_timeout(Some(TIMEOUT))
            .map_err(|_| DISCONNECTED)?;
        connection
            .set_write_timeout(Some(TIMEOUT))
            .map_err(|_| DISCONNECTED)?;
        let header = serde_json::to_vec(request).map_err(|_| DISCONNECTED)?;
        connection
            .write_all(&(header.len() as u32).to_be_bytes())
            .map_err(|_| DISCONNECTED)?;
        connection.write_all(&header).map_err(|_| DISCONNECTED)?;
        Ok(connection)
    }
}

pub(crate) fn set_dock_icon_hidden(hidden: bool) -> Result<(), &'static str> {
    const UPDATE_REQUIRED: &str =
        "Hiding the Dock icon requires an updated Clipo Clipboard Bridge and GNOME 50 or newer.";
    let board = Board::connect().map_err(|_| UPDATE_REQUIRED)?;
    let mut connection = board.request(&Request::DockVisibility { hidden })?;
    let reply: Reply = receive(&mut connection)?;
    if reply.done {
        Ok(())
    } else {
        Err(UPDATE_REQUIRED)
    }
}

fn receive<T: for<'de> Deserialize<'de>>(connection: &mut UnixStream) -> Result<T, &'static str> {
    let mut header = [0; 4];
    connection
        .read_exact(&mut header)
        .map_err(|_| DISCONNECTED)?;
    let size = u32::from_be_bytes(header) as usize;
    if !(1..=MAX_HEADER).contains(&size) {
        return Err(DISCONNECTED);
    }
    let mut data = vec![0; size];
    connection.read_exact(&mut data).map_err(|_| DISCONNECTED)?;
    serde_json::from_slice(&data).map_err(|_| DISCONNECTED)
}

fn check_reply(reply: &Reply) -> Result<(), &'static str> {
    match reply.error.as_deref() {
        None => Ok(()),
        Some("too-large") => Err(TOO_LARGE),
        Some("changed") => Err("Clipboard changed during capture"),
        Some(_) => Err(READ_FAILED),
    }
}
