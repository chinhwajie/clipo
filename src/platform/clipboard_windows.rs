#[path = "clipboard_windows_image.rs"]
mod bitmap;

use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use url::Url;
use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{
                AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
                GetClipboardOwner, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
                OpenClipboard, RegisterClipboardFormatW, RemoveClipboardFormatListener,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT},
        },
        UI::{
            Shell::{DROPFILES, DragQueryFileW, HDROP},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, HWND_MESSAGE, MSG, PM_NOREMOVE, PM_REMOVE,
                PeekMessageW, WM_CLIPBOARDUPDATE,
            },
        },
    },
    core::{PCWSTR, w},
};

use crate::application::{
    history::{MAX_FILES, MAX_IMAGE, Payload, file_path},
    settings::{MIB, Settings},
};

const READ_FAILED: &str = "Clipboard data unavailable.";
const TOO_LARGE: &str = "Copy exceeds capture limit.";
const WRITE_FAILED: &str = "Could not write to the clipboard.";
const BUSY: &str = "Clipboard is busy.";
const TEXT: u32 = CF_UNICODETEXT.0 as u32;
const FILES: u32 = CF_HDROP.0 as u32;
const DIB: u32 = CF_DIB.0 as u32;
const DIBV5: u32 = CF_DIBV5.0 as u32;

pub(crate) fn version() -> isize {
    // This queries the sequence for the current window station.
    unsafe { GetClipboardSequenceNumber() as isize }
}

pub(crate) struct Board {
    owner: HWND,
    png: u32,
    exclude: u32,
    include_in_history: u32,
    drop_effect: u32,
}

impl Board {
    pub fn open() -> Result<Self, &'static str> {
        // The built-in STATIC class provides a message-only clipboard owner on this worker.
        unsafe {
            let owner = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                PCWSTR::null(),
                Default::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
            .map_err(|_| "Could not start clipboard capture.")?;
            let board = Self {
                owner,
                png: RegisterClipboardFormatW(w!("PNG")),
                exclude: RegisterClipboardFormatW(w!(
                    "ExcludeClipboardContentFromMonitorProcessing"
                )),
                include_in_history: RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                drop_effect: RegisterClipboardFormatW(w!("Preferred DropEffect")),
            };
            AddClipboardFormatListener(owner).map_err(|_| "Could not monitor the clipboard.")?;
            Ok(board)
        }
    }

    pub fn change_since(&self, previous: isize) -> Option<isize> {
        // Delayed rendering can leave the sequence unchanged until GetClipboardData.
        // PeekMessage also dispatches sent messages, including ownership loss.
        let notified = self.notification(false);
        let current = version();
        (current != previous || notified).then_some(current)
    }

    fn notification(&self, remove: bool) -> bool {
        // Only consume update notifications for this worker's own window.
        unsafe {
            PeekMessageW(
                &mut MSG::default(),
                Some(self.owner),
                WM_CLIPBOARDUPDATE,
                WM_CLIPBOARDUPDATE,
                if remove { PM_REMOVE } else { PM_NOREMOVE },
            )
            .as_bool()
        }
    }

    pub fn capture(&self, root: &Path, settings: &Settings, _: isize) -> super::ClipboardRead {
        let clipboard = Clipboard::open(self.owner)?;
        while self.notification(true) {}
        // The open clipboard pins the owner and the data. Ignore our own replays,
        // including any update message posted when the last write closed.
        let data = if unsafe { GetClipboardOwner() }.is_ok_and(|owner| owner == self.owner) {
            Ok(None)
        } else {
            self.read(&clipboard, settings)
        };
        let observed = version();
        drop(clipboard);
        let payload = data.and_then(|data| match data {
            Some(Captured::Payload(payload)) => Ok(Some(payload)),
            Some(Captured::Image { data, png }) => {
                bitmap::stage(root, settings, data, png).map(Some)
            }
            None => Ok(None),
        });
        Ok((observed, payload))
    }

    fn read(
        &self,
        clipboard: &Clipboard,
        settings: &Settings,
    ) -> Result<Option<Captured>, &'static str> {
        if available(self.exclude)
            || (available(self.include_in_history)
                && clipboard.read(self.include_in_history, |bytes| {
                    Ok(bytes.starts_with(&[0; 4]))
                })?)
        {
            return Ok(None);
        }
        if available(FILES) {
            return if settings.save_files {
                clipboard
                    .files()
                    .map(|files| Some(Captured::Payload(Payload::Files(files))))
            } else {
                Ok(None)
            };
        }
        if let Some(format) = [self.png, DIBV5, DIB].into_iter().find(|&f| available(f)) {
            return if settings.save_images {
                clipboard.read(format, |bytes| {
                    if bytes.len() > MAX_IMAGE {
                        return Err(TOO_LARGE);
                    }
                    Ok(Some(Captured::Image {
                        data: bytes.to_vec(),
                        png: format == self.png,
                    }))
                })
            } else {
                Ok(None)
            };
        }
        if !settings.save_text || !available(TEXT) {
            return Ok(None);
        }
        clipboard.read(TEXT, |bytes| {
            let wide = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .take(MIB + 1)
                .copied()
                .map(u16::from_le_bytes)
                .take_while(|&unit| unit != 0)
                .collect::<Vec<_>>();
            if wide.len() > MIB {
                return Err(TOO_LARGE);
            }
            let text = String::from_utf16_lossy(&wide);
            if text.len() > MIB {
                return Err(TOO_LARGE);
            }
            Ok((!text.is_empty()).then_some(Captured::Payload(Payload::Text(text))))
        })
    }

    pub fn write(&self, payload: &Payload) -> Result<isize, &'static str> {
        let formats = match payload {
            Payload::Text(text) => {
                let bytes = wide_bytes(text.encode_utf16().chain([0]));
                vec![(TEXT, Memory::new(&bytes)?)]
            }
            Payload::Files(urls) => {
                let mut paths = Vec::new();
                for url in urls {
                    let path = file_path(url)
                        .filter(|p| p.exists())
                        .ok_or("File moved or unavailable.")?;
                    paths.extend(path.as_os_str().encode_wide());
                    paths.push(0);
                }
                if paths.is_empty() {
                    return Err(WRITE_FAILED);
                }
                // DROPFILES followed by a double-NUL-terminated UTF-16 list.
                let mut bytes = vec![0; size_of::<DROPFILES>()];
                bytes[..4].copy_from_slice(&(size_of::<DROPFILES>() as u32).to_le_bytes());
                bytes[16..20].copy_from_slice(&1u32.to_le_bytes());
                bytes.extend(wide_bytes(paths.into_iter().chain([0])));
                let mut formats = vec![(FILES, Memory::new(&bytes)?)];
                if self.drop_effect != 0 {
                    formats.push((self.drop_effect, Memory::new(&1u32.to_le_bytes())?));
                }
                formats
            }
            Payload::Image {
                format,
                source,
                bytes,
            } => {
                let (png, dib) = bitmap::replay(format, source.path(), *bytes)?;
                let mut formats = Vec::new();
                if self.png != 0 {
                    formats.push((self.png, Memory::new(&png)?));
                }
                formats.push((DIBV5, Memory::new(&dib)?));
                formats
            }
        };
        let mut opened = Clipboard::open(self.owner);
        for delay in [5, 10, 20, 40] {
            if opened.is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(delay));
            opened = Clipboard::open(self.owner);
        }
        let clipboard = opened?;
        // Validation and allocation are complete before changing the clipboard.
        unsafe { EmptyClipboard() }.map_err(|_| WRITE_FAILED)?;
        for (format, memory) in formats {
            clipboard.set(format, memory)?;
        }
        Ok(version())
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        // The listener and window belong to the current worker.
        unsafe {
            let _ = RemoveClipboardFormatListener(self.owner);
            let _ = DestroyWindow(self.owner);
        }
    }
}

enum Captured {
    Payload(Payload),
    Image { data: Vec<u8>, png: bool },
}

fn available(format: u32) -> bool {
    format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

fn wide_bytes(text: impl Iterator<Item = u16>) -> Vec<u8> {
    text.flat_map(u16::to_le_bytes).collect()
}

struct Clipboard;

impl Clipboard {
    fn open(owner: HWND) -> Result<Self, &'static str> {
        // The owner is a live window on this worker. Drop releases the clipboard.
        unsafe { OpenClipboard(Some(owner)) }.map_err(|_| BUSY)?;
        Ok(Self)
    }

    fn read<T>(
        &self,
        format: u32,
        read: impl FnOnce(&[u8]) -> Result<T, &'static str>,
    ) -> Result<T, &'static str> {
        // These formats are HGLOBAL blocks owned by the open clipboard.
        let handle = unsafe { GetClipboardData(format) }.map_err(|_| READ_FAILED)?;
        let handle = HGLOBAL(handle.0);
        let size = unsafe { GlobalSize(handle) };
        if size == 0 || size > isize::MAX as usize {
            return Err(READ_FAILED);
        }
        let memory = LockedMemory::new(handle).ok_or(READ_FAILED)?;
        read(unsafe { std::slice::from_raw_parts(memory.ptr, size) })
    }

    fn files(&self) -> Result<Vec<String>, &'static str> {
        // DragQueryFileW reads the HDROP owned by the open clipboard.
        unsafe {
            let handle = GetClipboardData(FILES).map_err(|_| READ_FAILED)?;
            let drop = HDROP(handle.0);
            let count = DragQueryFileW(drop, u32::MAX, None) as usize;
            if count == 0 {
                return Err(READ_FAILED);
            }
            if count > MAX_FILES {
                return Err(TOO_LARGE);
            }
            let mut urls = Vec::with_capacity(count);
            let mut size = 0;
            for index in 0..count as u32 {
                let length = DragQueryFileW(drop, index, None) as usize;
                if length == 0 || length > 32_767 {
                    return Err(READ_FAILED);
                }
                let mut path = vec![0; length + 1];
                if DragQueryFileW(drop, index, Some(&mut path)) as usize != length {
                    return Err(READ_FAILED);
                }
                let path = PathBuf::from(OsString::from_wide(&path[..length]));
                let url: String = Url::from_file_path(path).map_err(|_| READ_FAILED)?.into();
                size += url.len();
                if size > MIB {
                    return Err(TOO_LARGE);
                }
                urls.push(url);
            }
            Ok(urls)
        }
    }

    fn set(&self, format: u32, memory: Memory) -> Result<(), &'static str> {
        // Windows takes ownership only when SetClipboardData succeeds.
        unsafe { SetClipboardData(format, Some(HANDLE(memory.0.0))) }.map_err(|_| WRITE_FAILED)?;
        std::mem::forget(memory);
        Ok(())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

struct Memory(HGLOBAL);

impl Memory {
    fn new(bytes: &[u8]) -> Result<Self, &'static str> {
        let memory =
            Self(unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }.map_err(|_| WRITE_FAILED)?);
        let lock = LockedMemory::new(memory.0).ok_or(WRITE_FAILED)?;
        // The freshly allocated block has at least bytes.len() writable bytes.
        unsafe {
            lock.ptr
                .copy_from_nonoverlapping(bytes.as_ptr(), bytes.len())
        };
        Ok(memory)
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        let _ = unsafe { GlobalFree(Some(self.0)) };
    }
}

struct LockedMemory {
    handle: HGLOBAL,
    ptr: *mut u8,
}

impl LockedMemory {
    fn new(handle: HGLOBAL) -> Option<Self> {
        let ptr = unsafe { GlobalLock(handle) }.cast::<u8>();
        (!ptr.is_null()).then(|| Self { handle, ptr })
    }
}

impl Drop for LockedMemory {
    fn drop(&mut self) {
        let _ = unsafe { GlobalUnlock(self.handle) };
    }
}
